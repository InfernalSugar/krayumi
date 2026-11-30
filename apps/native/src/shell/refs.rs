//! Reference pictures (the current app's `ReferencePanel`, `RefViewer` and
//! `references.svelte.ts`): pictures the user imports to draw from, kept in the project
//! (`references/`), never part of the drawing or its exports. The panel's Reference tab shows
//! one at a time with its own view (zoom, pan, flip), greyscale, a grid, and a colour picker.

use std::sync::Arc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::state::{Action, State};

/// The most pictures a project keeps, and the most bytes each may have (as the file format).
pub const MAX_COUNT: usize = 200;
pub const MAX_BYTES: usize = 64 << 20;
/// The largest side a picture shows at (it's kept small for the interface's atlas).
const SHOWN: u32 = 768;

/// A reference picture: its name and file in the project, its bytes as imported, and a
/// smaller copy to show (straight RGBA8), with its greyscale copy.
#[derive(Debug, Clone, PartialEq)]
pub struct RefPic {
    pub name: String,
    pub file: String,
    pub bytes: Arc<Vec<u8>>,
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
    pub grey: Arc<Vec<u8>>,
    /// both mirrored left to right
    pub rgba_flip: Arc<Vec<u8>>,
    pub grey_flip: Arc<Vec<u8>>,
}

/// A picture's rows mirrored left to right.
fn mirrored(px: &[u8], w: u32) -> Vec<u8> {
    px.chunks(w as usize * 4)
        .flat_map(|row| row.chunks(4).rev().flatten().copied().collect::<Vec<_>>())
        .collect()
}

/// How the picture shows: zoom (1: fitted), pan (picture px), mirrored, in grey, with a
/// grid; whether a click picks its colour; a drag under way (where it was).
#[derive(Debug, Clone, PartialEq)]
pub struct RefView {
    pub zoom: f32,
    pub pan: (f32, f32),
    pub flip: bool,
    pub grey: bool,
    pub grid: bool,
    pub pick: bool,
    drag: Option<(f32, f32)>,
}

impl Default for RefView {
    fn default() -> Self {
        RefView {
            zoom: 1.0,
            pan: (0.0, 0.0),
            flip: false,
            grey: false,
            grid: false,
            pick: false,
            drag: None,
        }
    }
}

/// The project's reference pictures, which shows, and how.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Refs {
    pub pics: Vec<RefPic>,
    pub at: usize,
    pub view: RefView,
}

/// The file a picture's bytes go in (`references/<hash>.<ext>`, as the project format names
/// them).
fn file_of(name: &str, bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h = (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let ext: String = name
        .rsplit('.')
        .next()
        .filter(|e| e.len() < name.len())
        .unwrap_or("img")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(5)
        .collect::<String>()
        .to_ascii_lowercase();
    format!("{h:016x}.{}", if ext.is_empty() { "img" } else { &ext })
}

/// A picture read (None: not one this app reads).
pub fn read(name: &str, file: Option<&str>, bytes: Vec<u8>) -> Option<RefPic> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let (w0, h0) = (img.width(), img.height());
    if w0 == 0 || h0 == 0 {
        return None;
    }
    let k = (SHOWN as f32 / w0.max(h0) as f32).min(1.0);
    let (w, h) = (
        ((w0 as f32 * k).round() as u32).max(1),
        ((h0 as f32 * k).round() as u32).max(1),
    );
    let small = if k < 1.0 {
        img.resize_exact(w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = small.to_rgba8().into_raw();
    let grey: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|p| {
            let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).round() as u8;
            [l, l, l, p[3]]
        })
        .collect();
    Some(RefPic {
        name: name.chars().take(200).collect(),
        file: file.map_or_else(|| file_of(name, &bytes), String::from),
        bytes: Arc::new(bytes),
        w,
        h,
        rgba_flip: Arc::new(mirrored(&rgba, w)),
        grey_flip: Arc::new(mirrored(&grey, w)),
        rgba: Arc::new(rgba),
        grey: Arc::new(grey),
    })
}

impl Refs {
    /// A picture added after the others, and shown. A note says why one wasn't.
    pub fn add(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        if self.pics.len() >= MAX_COUNT {
            return Err(format!(
                "{name}: a project keeps {MAX_COUNT} reference pictures at most"
            ));
        }
        if bytes.len() > MAX_BYTES {
            return Err(format!("{name}: too big for a reference picture"));
        }
        if let Some(i) = self.pics.iter().position(|p| *p.bytes == bytes) {
            self.at = i;
            return Ok(());
        }
        let p = read(name, None, bytes).ok_or_else(|| format!("{name}: not a picture"))?;
        self.pics.push(p);
        self.at = self.pics.len() - 1;
        self.view = RefView::default();
        Ok(())
    }

    pub fn current(&self) -> Option<&RefPic> {
        self.pics.get(self.at)
    }
}

/// The Reference tab: the picture, and its buttons.
pub fn panel(f: &mut Frame, body: Rect, s: &mut State) {
    let t = f.theme();
    let refs = &mut s.tooling.refs;
    // the buttons, at the top
    let row = Rect::new(body.x, body.y, body.w, 40.0);
    let mut x = row.x;
    let mut button = |f: &mut Frame, name: &str, text: &str, on: bool| -> bool {
        let w = kit::pill_width(f, text) - 12.0;
        let r = Rect::new(x, row.y, w, 36.0);
        x += w + 6.0;
        kit::pill(
            f,
            name,
            r,
            text,
            if on { Kind::Primary } else { Kind::Secondary },
            true,
        )
    };
    if button(f, "refs/add", "Add…", false) {
        s.actions
            .push(Action::Other(super::engine::files::REF_ADD.into()));
    }
    let has = !refs.pics.is_empty();
    if has {
        if button(f, "refs/prev", "‹", false) && refs.at > 0 {
            refs.at -= 1;
            refs.view = RefView::default();
        }
        if button(f, "refs/next", "›", false) && refs.at + 1 < refs.pics.len() {
            refs.at += 1;
            refs.view = RefView::default();
        }
        if button(f, "refs/flip", "Flip", refs.view.flip) {
            refs.view.flip = !refs.view.flip;
        }
        if button(f, "refs/grey", "Grey", refs.view.grey) {
            refs.view.grey = !refs.view.grey;
        }
        if button(f, "refs/grid", "Grid", refs.view.grid) {
            refs.view.grid = !refs.view.grid;
        }
        if button(f, "refs/pick", "Pick", refs.view.pick) {
            refs.view.pick = !refs.view.pick;
        }
        if button(f, "refs/remove", "Remove", false) {
            refs.pics.remove(refs.at);
            refs.at = refs.at.min(refs.pics.len().saturating_sub(1));
            refs.view = RefView::default();
            s.project.unsaved = true;
            return;
        }
    }
    let area = Rect::new(
        body.x,
        row.bottom() + 8.0,
        body.w,
        (body.bottom() - row.bottom() - 40.0).max(60.0),
    );
    f.put(Quad::rect(area.x, area.y, area.w, area.h, alpha(t.ink, 0.04)).radius(12.0));
    let refs = &mut s.tooling.refs;
    let Some(p) = refs.pics.get(refs.at).cloned() else {
        let l = f.lay_out(
            "Pictures to draw from: they're kept in the project, never in the drawing or an export",
            &Style::body(13.0, alpha(t.ink, 0.55)),
            Some(area.w - 32.0),
        );
        f.put_text(&l, area.x + 16.0, area.y + 16.0);
        return;
    };
    let v = &mut refs.view;
    // fitted, then zoomed about the middle and panned (picture px)
    let fit = (area.w / p.w as f32).min(area.h / p.h as f32);
    let k = fit * v.zoom;
    let (dw, dh) = (p.w as f32 * k, p.h as f32 * k);
    let x0 = area.x + (area.w - dw) / 2.0 + v.pan.0 * k;
    let y0 = area.y + (area.h - dh) / 2.0 + v.pan.1 * k;
    // the pointer: wheel zooms, drag pans, a click picks (Pick on)
    let ptr = f.pointer();
    let inside =
        ptr.x >= area.x && ptr.x < area.right() && ptr.y >= area.y && ptr.y < area.bottom();
    if inside && ptr.scroll != 0.0 {
        v.zoom = (v.zoom * (-ptr.scroll / 240.0).exp()).clamp(1.0, 16.0);
    }
    if inside && ptr.pressed {
        if v.pick {
            // the picture's pixel under the pointer
            let u = (ptr.x - x0) / dw;
            let u = if v.flip { 1.0 - u } else { u };
            let w = (ptr.y - y0) / dh;
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&w) {
                let (px, py) = ((u * p.w as f32) as usize, (w * p.h as f32) as usize);
                let i = (py * p.w as usize + px) * 4;
                let src = if v.grey { &p.grey } else { &p.rgba };
                if let Some(c) = src.get(i..i + 4) {
                    s.colour = [
                        c[0] as f32 / 255.0,
                        c[1] as f32 / 255.0,
                        c[2] as f32 / 255.0,
                        1.0,
                    ];
                }
            }
            return;
        }
        v.drag = Some((ptr.x, ptr.y));
    }
    if let Some((lx, ly)) = v.drag {
        if ptr.down {
            v.pan.0 += (ptr.x - lx) / k;
            v.pan.1 += (ptr.y - ly) / k;
            v.drag = Some((ptr.x, ptr.y));
        } else {
            v.drag = None;
        }
    }
    if v.zoom <= 1.0 {
        v.pan = (0.0, 0.0);
    }
    let start = f.here();
    let key = format!(
        "ref/{}/{}{}",
        p.file,
        if v.grey { "g" } else { "c" },
        if v.flip { "f" } else { "" }
    );
    let px = match (v.grey, v.flip) {
        (false, false) => &p.rgba,
        (true, false) => &p.grey,
        (false, true) => &p.rgba_flip,
        (true, true) => &p.grey_flip,
    };
    f.picture_kept(&key, p.w, p.h, px, Rect::new(x0, y0, dw, dh));
    if v.grid {
        for k in 1..4 {
            let gx = x0 + dw * k as f32 / 4.0;
            let gy = y0 + dh * k as f32 / 4.0;
            f.put(Quad::rect(gx, y0, 1.0, dh, alpha(t.ink, 0.45)));
            f.put(Quad::rect(x0, gy, dw, 1.0, alpha(t.ink, 0.45)));
        }
    }
    f.clip_from(start, area);
    let note = format!(
        "{} · {} of {}{}",
        p.name,
        refs.at + 1,
        refs.pics.len(),
        if refs.view.pick {
            " · click to pick its colour"
        } else {
            ""
        }
    );
    let l = f.lay_out(
        &note,
        &Style::body(12.0, alpha(t.ink, 0.6)).weight(600),
        Some(body.w),
    );
    f.put_text(&l, body.x, area.bottom() + 10.0);
}
