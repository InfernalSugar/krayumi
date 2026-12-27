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

/// How the picture shows: zoom (1: fitted), pan (picture px), mirrored; its values (0 as
/// it is, 1 grey, 2 or 3 flat tones), blurred (squint); the canvas grid on it; whether a
/// click picks its colour; whether a pen on it draws on the canvas, and whether the drawing
/// shows over it; a drag under way (where it was).
#[derive(Debug, Clone, PartialEq)]
pub struct RefView {
    pub zoom: f32,
    pub pan: (f32, f32),
    pub flip: bool,
    pub values: u8,
    pub squint: bool,
    pub grid: bool,
    pub pick: bool,
    pub draw_on: bool,
    pub show_drawing: bool,
    drag: Option<(f32, f32)>,
}

impl Default for RefView {
    fn default() -> Self {
        RefView {
            zoom: 1.0,
            pan: (0.0, 0.0),
            flip: false,
            values: 0,
            squint: false,
            grid: false,
            pick: false,
            draw_on: false,
            show_drawing: false,
            drag: None,
        }
    }
}

/// What the picture showing was made from (the picture, its values, squint, flip).
pub type ShownKey = (String, u8, bool, bool);

/// Where a pen on the picture draws on the canvas ("Draw on it"): the picture on screen
/// (logical px), the picture on the canvas (x, y, w, h, document px), mirrored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenArea {
    pub screen: Rect,
    pub canvas: [f32; 4],
    pub flip: bool,
    /// where a press on it counts: the part of the picture the viewer shows (zoomed in, the
    /// picture runs past it, over the buttons around)
    pub hit: Rect,
    /// in the window of its own (over everything: its own cover doesn't hide it)
    pub floating: bool,
}

impl PenArea {
    /// A screen point on the picture → the canvas point at the same place of it.
    pub fn to_canvas(&self, x: f32, y: f32) -> (f32, f32) {
        let u = (x - self.screen.x) / self.screen.w.max(1e-3);
        let u = if self.flip { 1.0 - u } else { u };
        let v = (y - self.screen.y) / self.screen.h.max(1e-3);
        (
            self.canvas[0] + u * self.canvas[2],
            self.canvas[1] + v * self.canvas[3],
        )
    }
}

/// A press at (x, y) (logical) on the picture with "Draw on it": where it draws (None: not
/// on it, or something else takes it: a menu open, a card drawn over the viewer, a tool
/// that doesn't use the canvas). The reference's own window is over everything.
pub fn press_on(s: &State, ui: &krayumi_ui::ui::Ui, x: f32, y: f32) -> Option<PenArea> {
    let a = s.tooling.refs.pen_area?;
    (!ui.overlay_open()
        && crate::shell::engine::Engine::takes_canvas_input(s)
        && a.hit.contains(x, y)
        && (a.floating || !ui.over_overlay(x, y)))
    .then_some(a)
}

/// The document point the engine gets for a pointer at (x, y) (logical): through the
/// picture while a press on it draws (where it is now; where it was at the press should
/// the viewer have gone), else through the canvas's view of card `cr`.
pub fn doc_point(s: &State, cr: Rect, x: f32, y: f32) -> (f32, f32) {
    // (through the 3D view while a press on the model paints: off the model, where it
    // last was)
    if let Some(a) = s.paint3d.pen_on {
        return crate::shell::engine::paint3d::canvas_point(s, a, x, y)
            .or(s.paint3d.last)
            .unwrap_or((-1e6, -1e6));
    }
    let refs = &s.tooling.refs;
    match refs.pen_on.map(|a| refs.pen_area.unwrap_or(a)) {
        Some(a) => a.to_canvas(x, y),
        None => s.view.to_doc(cr, x, y),
    }
}

/// The project's reference pictures, which shows, and how; the picture as it shows now
/// (made once for its view), the drawing laid over it, where a pen on it draws.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Refs {
    pub pics: Vec<RefPic>,
    pub at: usize,
    pub view: RefView,
    pub shown: Option<(ShownKey, Arc<Vec<u8>>)>,
    /// the drawing over the picture showing (its key, a stamp for the atlas, its pixels),
    /// made by the engine ([`mirror_tick`])
    pub mirror: Option<(ShownKey, u64, Arc<Vec<u8>>)>,
    /// what it was made from: the canvas's picture changes, the frame, the picture's look
    pub mirror_from: Option<(u64, u32, ShownKey)>,
    pub mirror_at: Option<std::time::Instant>,
    /// "Draw on it": where the picture is this pass (none: not showing), and a pen on it now
    pub pen_area: Option<PenArea>,
    /// a press on the picture draws now: where the picture was then (the stroke goes on
    /// through it should the viewer go meanwhile)
    pub pen_on: Option<PenArea>,
    /// the pop-out window's title bar held: where in it (logical px)
    pub float_grab: Option<(f32, f32)>,
    /// the viewer showed at the last pass (the drawing over it is made only then)
    pub showing: bool,
    /// the canvas's picture changed this many times (the shell counts): the drawing over
    /// the picture is made again when it has
    pub picture_changes: u64,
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
    // (its size from its header first: one that claims to be enormous isn't decoded)
    let img = crate::shell::engine::paint3d::mesh::picture(&bytes, 20_000)?;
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

// ---- how the picture shows: its values, squinted, mirrored ----

/// The picture in 2 or 3 flat tones of its lightness (the current app's notan: `0 1`, or
/// `0 0.55 1`), or in grey (`values` 1); as it is for 0.
pub fn valued(px: &[u8], values: u8) -> Vec<u8> {
    if values == 0 {
        return px.to_vec();
    }
    px.chunks(4)
        .flat_map(|p| {
            let l = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
            let v = match values {
                2 => {
                    if l >= 0.5 {
                        1.0
                    } else {
                        0.0
                    }
                }
                3 => {
                    if l >= 2.0 / 3.0 {
                        1.0
                    } else if l >= 1.0 / 3.0 {
                        0.55
                    } else {
                        0.0
                    }
                }
                _ => l,
            };
            let b = (v * 255.0).round() as u8;
            [b, b, b, p[3]]
        })
        .collect()
}

/// The picture blurred over `r` pixels (three box blurs each way, near a Gaussian), its
/// colour mixed premultiplied (see-through parts don't darken).
pub fn squinted(px: &[u8], w: u32, h: u32, r: u32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    if r == 0 || w == 0 || h == 0 {
        return px.to_vec();
    }
    // premultiplied, as floats
    let mut a: Vec<[f32; 4]> = px
        .chunks(4)
        .map(|p| {
            let al = p[3] as f32 / 255.0;
            [
                p[0] as f32 * al,
                p[1] as f32 * al,
                p[2] as f32 * al,
                p[3] as f32,
            ]
        })
        .collect();
    let mut b = a.clone();
    let r = r as usize;
    let pass = |src: &[[f32; 4]],
                dst: &mut [[f32; 4]],
                len: usize,
                lines: usize,
                step: usize,
                line: usize| {
        for l in 0..lines {
            let at = |i: usize| l * line + i * step;
            let mut sum = [0f32; 4];
            let n = (2 * r + 1) as f32;
            // (the edge pixel repeated past the edge)
            for i in 0..=(2 * r) {
                let j = i.saturating_sub(r).min(len - 1);
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += src[at(j)][c];
                }
            }
            for i in 0..len {
                for c in 0..4 {
                    dst[at(i)][c] = sum[c] / n;
                }
                let out = i.saturating_sub(r).min(len - 1);
                let inn = (i + r + 1).min(len - 1);
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += src[at(inn)][c] - src[at(out)][c];
                }
            }
        }
    };
    for _ in 0..3 {
        pass(&a, &mut b, w, h, 1, w);
        pass(&b, &mut a, h, w, w, 1);
    }
    a.iter()
        .flat_map(|p| {
            let al = p[3] / 255.0;
            let c = |v: f32| {
                if al > 0.0 {
                    (v / al).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            [
                c(p[0]),
                c(p[1]),
                c(p[2]),
                p[3].round().clamp(0.0, 255.0) as u8,
            ]
        })
        .collect()
}

/// How far a squint blurs a picture (about the current app's 5 px on a picture of a
/// panel's width).
fn squint_radius(p: &RefPic) -> u32 {
    (p.w.max(p.h) / 100).max(2)
}

/// The picture as `v` says it shows (made once a view: cached in `refs.shown`).
pub fn shown(refs: &mut Refs) -> Option<(ShownKey, Arc<Vec<u8>>)> {
    let p = refs.pics.get(refs.at)?;
    let v = &refs.view;
    let key: ShownKey = (p.file.clone(), v.values, v.squint, v.flip);
    if let Some((k, px)) = &refs.shown
        && *k == key
    {
        return Some((key, px.clone()));
    }
    let mut px = if v.values == 1 {
        (*p.grey).clone()
    } else {
        valued(&p.rgba, v.values)
    };
    if v.squint {
        px = squinted(&px, p.w, p.h, squint_radius(p));
    }
    if v.flip {
        px = mirrored(&px, p.w);
    }
    let px = Arc::new(px);
    refs.shown = Some((key.clone(), px.clone()));
    Some((key, px))
}

/// Where a picture sits on the canvas: fitted inside it and centred, as the grid method lays
/// it (the current app's `pictureOnCanvas`): x, y, w, h in document pixels.
pub fn picture_on_canvas(cw: f32, ch: f32, pw: f32, ph: f32) -> [f32; 4] {
    if pw <= 0.0 || ph <= 0.0 {
        return [0.0, 0.0, cw, ch];
    }
    let k = (cw / pw).min(ch / ph);
    let (w, h) = (pw * k, ph * k);
    [(cw - w) / 2.0, (ch - h) / 2.0, w, h]
}

/// The drawing over the reference is made again this often at most.
const MIRROR_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// When [`mirror_tick`] has the drawing over the picture to make again (it changed since,
/// within the four times a second), for the loop to wake then.
pub fn mirror_due(s: &State, stroking: bool) -> Option<std::time::Instant> {
    let refs = &s.tooling.refs;
    if !refs.view.show_drawing || !refs.showing || s.playing || stroking {
        return None;
    }
    let p = refs.current()?;
    let v = &refs.view;
    let key: ShownKey = (p.file.clone(), v.values, v.squint, v.flip);
    let from = (refs.picture_changes, s.frame, key);
    if refs.mirror_from.as_ref() == Some(&from) {
        return None;
    }
    Some(
        refs.mirror_at
            .map_or_else(std::time::Instant::now, |t| t + MIRROR_EVERY),
    )
}

/// "Show drawing": the drawing laid over the picture showing (multiplied: white paper and
/// empty canvas leave the picture be, lines darken it), made again when the drawing, the
/// frame or the picture's look changes, four times a second at most.
pub fn mirror_tick(e: &mut crate::shell::engine::Engine, s: &mut State) {
    let refs = &mut s.tooling.refs;
    if !refs.view.show_drawing || refs.pics.is_empty() {
        refs.mirror = None;
        refs.mirror_from = None;
        return;
    }
    // (only while the viewer shows, and not while playing: each frame would be rendered
    // on the window's thread; it's made when it shows again, or playback stops)
    if !refs.showing || s.playing {
        return;
    }
    let Some((key, base)) = shown(refs) else {
        return;
    };
    let from = (refs.picture_changes, s.frame, key.clone());
    if refs.mirror_from.as_ref() == Some(&from) {
        return;
    }
    if refs.mirror_at.is_some_and(|t| t.elapsed() < MIRROR_EVERY) {
        return;
    }
    let Some(p) = refs.pics.get(refs.at) else {
        return;
    };
    let (pw, ph) = (p.w, p.h);
    let (dw, dh) = (e.painter.width(), e.painter.height());
    // the drawing, smaller (about the picture's size)
    let k = (dw.max(dh) / pw.max(ph).max(1)).max(1);
    crate::shell::engine::frames::catch_up(e, s);
    let refs = &mut s.tooling.refs;
    e.painter.flush();
    let pic = e.painter.render_frame(&[], k, &[]);
    let (rw, rh) = e.painter.frame_size(k);
    let [cx, cy, cw, ch] = picture_on_canvas(dw as f32, dh as f32, pw as f32, ph as f32);
    let flip = key.3;
    let mut out = (*base).clone();
    for y in 0..ph {
        for x in 0..pw {
            // (the picture flipped: the drawing too)
            let ux = if flip { pw - 1 - x } else { x };
            let dx = cx + (ux as f32 + 0.5) / pw as f32 * cw;
            let dy = cy + (y as f32 + 0.5) / ph as f32 * ch;
            let (sx, sy) = ((dx / k as f32) as u32, (dy / k as f32) as u32);
            if sx >= rw || sy >= rh {
                continue;
            }
            let si = ((sy * rw + sx) * 4) as usize;
            let a = pic[si + 3] as f32 / 255.0;
            let o = ((y * pw + x) * 4) as usize;
            for c in 0..3 {
                // (the drawing over white, then multiplied)
                let d = pic[si + c] as f32 * a + 255.0 * (1.0 - a);
                out[o + c] = (out[o + c] as f32 * d / 255.0).round() as u8;
            }
        }
    }
    let stamp = refs.mirror.as_ref().map_or(1, |m| m.1 + 1);
    refs.mirror = Some((key, stamp, Arc::new(out)));
    refs.mirror_from = Some(from);
    refs.mirror_at = Some(std::time::Instant::now());
}

// ---- where it shows: the corner (the panel's tab), beside the canvas, a window ----

/// The places the reference shows (the current app's `REF_PLACES`): its id, name, note.
pub const PLACES: [(&str, &str); 3] =
    [("corner", "Corner"), ("side", "Side"), ("float", "Pop out")];

/// Shows or hides the reference, wherever it shows (the current app's `showReference`); in
/// the corner, the side panel opens with it.
pub fn toggle(s: &mut State) {
    let l = &mut s.settings.reference;
    l.shown = !l.shown;
    if l.shown && l.place == "corner" {
        s.settings.layout.dock = true;
    }
}

/// Alt+R: the reference shown or hidden, in whichever place it shows.
pub fn alt_r(f: &mut Frame, s: &mut State) {
    if !f.typing() && f.take_alt_key("r") {
        toggle(s);
    }
}

/// How much of the canvas's width the reference beside it may take (the current app's
/// `REF_SPLIT_MIN` and `REF_SPLIT_MAX`).
pub const SPLIT: (f32, f32) = (0.15, 0.75);

/// The canvas's area with the reference beside it (Settings' place "side", shown; with no
/// picture yet too, to add one there): the canvas's part and the reference's.
pub fn split_canvas(r: Rect, s: &State) -> (Rect, Option<Rect>) {
    let l = &s.settings.reference;
    if l.place != "side" || !l.shown {
        return (r, None);
    }
    let w = (r.w * l.split.clamp(SPLIT.0, SPLIT.1)).round();
    let gap = 10.0;
    let canvas = Rect::new(r.x, r.y, r.w - w - gap, r.h);
    (canvas, Some(Rect::new(r.right() - w, r.y, w, r.h)))
}

/// The reference beside the canvas: a card of its own, its left edge dragged to resize.
pub fn side(f: &mut Frame, r: Rect, canvas_area: Rect, s: &mut State) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(24.0));
    // the divider: a drag sizes it (a double-click: back to a third)
    let div = Rect::new(r.x - 10.0, r.y, 10.0, r.h);
    let res = f.interact(krayumi_ui::ui::id("refs/divider"), div);
    if res.hovered || res.held {
        f.put(
            Quad::rect(
                div.x + 3.5,
                r.y + r.h / 2.0 - 24.0,
                3.0,
                48.0,
                alpha(t.ink, 0.35),
            )
            .radius(1.5),
        );
    }
    if res.held {
        let ptr = f.pointer();
        let whole = canvas_area.w.max(1.0);
        s.settings.reference.split =
            ((canvas_area.right() - ptr.x) / whole).clamp(SPLIT.0, SPLIT.1);
    }
    viewer(f, r.inset(16.0), s, "side");
}

/// The smallest the reference's own window goes (its buttons, a picture and its tools fit).
const FLOAT_MIN: (f32, f32) = (320.0, 410.0);

/// The reference in a window of its own over everything: its title bar moves it, its corner
/// sizes it.
///
/// Its place the corner too where no side panel shows (`panel`: one does; the canvas-first
/// interface has none): it would show nowhere otherwise, "Pop out" with it.
pub fn float_window(f: &mut Frame, win: Rect, panel: bool, s: &mut State) {
    let l = &s.settings.reference;
    if !l.shown || !(l.place == "float" || (l.place == "corner" && !panel)) {
        return;
    }
    let fl = l.float;
    let r = Rect::new(
        fl.x.clamp(0.0, (win.w - 120.0).max(0.0)),
        fl.y.clamp(0.0, (win.h - 80.0).max(0.0)),
        fl.w.clamp(FLOAT_MIN.0, win.w.max(FLOAT_MIN.0)),
        fl.h.clamp(FLOAT_MIN.1, win.h.max(FLOAT_MIN.1)),
    );
    let mut moved = None;
    let mut sized = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        crate::shell::kit::glass(f, r, crate::shell::kit::WINDOW_RADIUS);
        // the title bar: moves it
        let bar = Rect::new(r.x, r.y, r.w - 72.0, 64.0);
        let l = f.lay_out("Reference", &Style::display(24.0, t.ink).weight(800), None);
        f.put_text(&l, r.x + 28.0, r.y + 24.0 + (36.0 - l.height) / 2.0);
        let res = f.interact(krayumi_ui::ui::id("refs/float-bar"), bar);
        let ptr = f.pointer();
        if res.held {
            moved = Some((ptr.x, ptr.y));
        }
        // the corner: sizes it
        let corner = Rect::new(r.right() - 18.0, r.bottom() - 18.0, 18.0, 18.0);
        f.put(Quad::rect(corner.x, corner.y, 8.0, 8.0, alpha(t.ink, 0.25)).radius(2.0));
        if f.interact(krayumi_ui::ui::id("refs/float-size"), corner)
            .held
        {
            sized = Some((ptr.x, ptr.y));
        }
        viewer(
            f,
            Rect::new(r.x + 28.0, r.y + 72.0, r.w - 56.0, r.h - 96.0),
            s,
            "float",
        );
    });
    let fl = &mut s.settings.reference.float;
    let memo = &mut s.tooling.refs.float_grab;
    match (moved, sized) {
        (Some((x, y)), _) => {
            let (gx, gy) = *memo.get_or_insert((x - r.x, y - r.y));
            (fl.x, fl.y) = (x - gx, y - gy);
        }
        (None, Some((x, y))) => {
            (fl.w, fl.h) = (
                (x - r.x + 9.0).max(FLOAT_MIN.0),
                (y - r.y + 9.0).max(FLOAT_MIN.1),
            );
        }
        _ => *memo = None,
    }
}

/// How tall the reference is at the top of the side panel ("corner"): the picture at most
/// 40 % of the window's height (the current app's), its buttons and tools round it, never
/// more than three fifths of the panel.
pub fn corner_height(win_h: f32, panel_h: f32) -> f32 {
    (win_h * 0.4 + 190.0).min(panel_h * 0.6).max(0.0)
}

/// The reference at the top of the side panel ("corner"), above its tabs.
pub fn corner(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.03)).radius(18.0));
    viewer(f, r.inset(12.0), s, "panel");
}

/// The viewer: its buttons, the picture with its own view (wheel zooms, drag pans, a click
/// picks its colour, a pen draws on the canvas), how its values show.
fn viewer(f: &mut Frame, body: Rect, s: &mut State, at: &str) {
    let t = f.theme();
    let id = |n: &str| format!("refs/{at}/{n}");
    s.tooling.refs.showing = true;
    // where it shows (in the panel, beside the canvas, a window of its own), and hiding it
    let names: Vec<&str> = PLACES.iter().map(|p| p.1).collect();
    let mut pi = PLACES
        .iter()
        .position(|p| p.0 == s.settings.reference.place)
        .unwrap_or(0);
    // (in a window of its own the × is at its top right, as every window's)
    let own = at == "float";
    let hide_w = 36.0;
    let mut hide = false;
    f.row_in(
        Rect::new(
            body.x,
            body.y,
            (body.w - if own { 0.0 } else { hide_w + 8.0 }).max(0.0),
            32.0,
        ),
        0.0,
        |f| {
            if f.tabs(&id("place"), &names, &mut pi).changed {
                s.settings.reference.place = PLACES[pi].0.into();
                if PLACES[pi].0 == "corner" {
                    s.settings.layout.dock = true;
                }
            }
        },
    );
    let hide_r = if own {
        Rect::new(body.right() - hide_w, body.y - 48.0, hide_w, 36.0)
    } else {
        Rect::new(body.right() - hide_w, body.y, hide_w, 32.0)
    };
    #[cfg(test)]
    s.panel.hits.push((id("hide"), hide_r));
    if kit::close_button_only(f, &id("hide"), hide_r) {
        hide = true;
    }
    if hide {
        s.settings.reference.shown = false;
        return;
    }
    let body = Rect::new(body.x, body.y + 40.0, body.w, (body.h - 40.0).max(0.0));
    // the buttons, at the top (on as many rows as the width takes)
    let has = !s.tooling.refs.pics.is_empty();
    let top: &[(&str, &str)] = if has {
        &[
            ("add", "Add…"),
            ("find", "Find…"),
            ("prev", "‹"),
            ("next", "›"),
            ("flip", "Flip"),
            ("grid", "Grid"),
            ("pick", "Pick"),
            ("remove", "Remove"),
        ]
    } else {
        &[("add", "Add…"), ("find", "Find…")]
    };
    let (rects, top_h) = flow(f, top, body.x, body.y, body.w);
    for ((name, text), r) in top.iter().zip(&rects) {
        let refs = &mut s.tooling.refs;
        let on = match *name {
            "flip" => refs.view.flip,
            "grid" => refs.view.grid,
            "pick" => refs.view.pick,
            _ => false,
        };
        #[cfg(test)]
        s.panel.hits.push((id(name), *r));
        if !kit::pill(
            f,
            &id(name),
            *r,
            text,
            if on { Kind::Primary } else { Kind::Secondary },
            true,
        ) {
            continue;
        }
        let refs = &mut s.tooling.refs;
        match *name {
            "add" => s
                .actions
                .push(Action::Other(super::engine::files::REF_ADD.into())),
            "find" => s.ref_find.open = true,
            "prev" if refs.at > 0 => {
                refs.at -= 1;
                refs.view = RefView::default();
            }
            "next" if refs.at + 1 < refs.pics.len() => {
                refs.at += 1;
                refs.view = RefView::default();
            }
            "flip" => refs.view.flip = !refs.view.flip,
            "grid" => refs.view.grid = !refs.view.grid,
            "pick" => refs.view.pick = !refs.view.pick,
            "remove" => {
                refs.pics.remove(refs.at);
                refs.at = refs.at.min(refs.pics.len().saturating_sub(1));
                refs.view = RefView::default();
                refs.shown = None;
                refs.mirror = None;
                s.project.unsaved = true;
                return;
            }
            _ => {}
        }
    }
    // under the picture: its values; squint, draw on it, show the drawing; a note
    const CHIPS: [(&str, &str); 3] = [
        ("squint", "Squint"),
        ("draw", "Draw on it"),
        ("show", "Show drawing"),
    ];
    let (chip_rects, chips_h) = flow(f, &CHIPS, body.x, 0.0, body.w);
    let note_h = f
        .lay_out(
            &note(s),
            &Style::body(12.0, t.ink).weight(600),
            Some(body.w),
        )
        .height;
    let tools_h = if has {
        8.0 + 36.0 + 8.0 + chips_h + 8.0 + note_h
    } else {
        0.0
    };
    let row_bottom = body.y + top_h;
    let area = Rect::new(
        body.x,
        row_bottom + 8.0,
        body.w,
        (body.bottom() - row_bottom - 8.0 - tools_h).max(60.0),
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
    let (doc_w, doc_h) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let v = &mut refs.view;
    // fitted, then zoomed about the middle and panned (picture px)
    let fit = (area.w / p.w as f32).min(area.h / p.h as f32);
    let k = fit * v.zoom;
    let (dw, dh) = (p.w as f32 * k, p.h as f32 * k);
    let x0 = area.x + (area.w - dw) / 2.0 + v.pan.0 * k;
    let y0 = area.y + (area.h - dh) / 2.0 + v.pan.1 * k;
    // the pointer: wheel zooms, drag pans, a click picks (Pick on); drawing on it, a pen or
    // the mouse draws on the canvas instead (the shell sends it to the engine)
    let ptr = f.pointer();
    let inside =
        ptr.x >= area.x && ptr.x < area.right() && ptr.y >= area.y && ptr.y < area.bottom();
    if inside && ptr.scroll != 0.0 {
        v.zoom = (v.zoom * (-ptr.scroll / 240.0).exp()).clamp(1.0, 16.0);
    }
    if inside && ptr.pressed && !v.draw_on {
        if v.pick {
            // the picture's pixel under the pointer, as it shows
            let u = (ptr.x - x0) / dw;
            let w = (ptr.y - y0) / dh;
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&w) {
                let (px, py) = ((u * p.w as f32) as usize, (w * p.h as f32) as usize);
                let i = (py * p.w as usize + px) * 4;
                if let Some((_, src)) = &refs.shown
                    && let Some(c) = src.get(i..i + 4)
                {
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
    let pic_rect = Rect::new(x0, y0, dw, dh);
    let on_canvas = picture_on_canvas(doc_w, doc_h, p.w as f32, p.h as f32);
    if v.draw_on {
        let (hx0, hy0) = (x0.max(area.x), y0.max(area.y));
        let (hx1, hy1) = ((x0 + dw).min(area.right()), (y0 + dh).min(area.bottom()));
        refs.pen_area = Some(PenArea {
            screen: pic_rect,
            canvas: on_canvas,
            flip: v.flip,
            hit: Rect::new(hx0, hy0, (hx1 - hx0).max(0.0), (hy1 - hy0).max(0.0)),
            floating: at == "float",
        });
    }
    let start = f.here();
    let refs = &mut s.tooling.refs;
    let show_drawing = refs.view.show_drawing;
    let now = shown(refs);
    let picture = match (&refs.mirror, now) {
        (Some((mk, stamp, px)), Some((key, _))) if show_drawing && *mk == key => {
            Some((format!("ref/{}/mirror{stamp}", key.0), px.clone()))
        }
        (_, Some((key, px))) => Some((
            format!("ref/{}/{}{}{}", key.0, key.1, key.2 as u8, key.3 as u8),
            px,
        )),
        _ => None,
    };
    if let Some((k, px)) = picture {
        f.picture_kept(&k, p.w, p.h, &px, pic_rect);
    }
    // the canvas grid, on the picture (where its squares fall on the picture laid on the
    // canvas): copy one square at a time
    if refs.view.grid {
        let lines =
            crate::shell::engine::tools::guides::grid_lines(&s.tooling.guides, doc_w, doc_h);
        let [cx, cy, cw, ch] = on_canvas;
        let flip = s.tooling.refs.view.flip;
        let to = |x: f32, y: f32| {
            let u = (x - cx) / cw;
            let u = if flip { 1.0 - u } else { u };
            (x0 + u * dw, y0 + (y - cy) / ch * dh)
        };
        let clip = [
            x0.max(area.x),
            y0.max(area.y),
            (x0 + dw).min(area.right()),
            (y0 + dh).min(area.bottom()),
        ];
        for l in lines {
            let (a, b) = (to(l[0], l[1]), to(l[2], l[3]));
            f.put(Quad::segment(a, b, 1.0, alpha(t.ink, 0.45)).clip(clip));
        }
    }
    f.clip_from(start, area);
    // its values, squint; drawing on it, the drawing over it
    let refs = &mut s.tooling.refs;
    let tools = Rect::new(body.x, area.bottom() + 8.0, body.w, 36.0);
    let names = ["Colour", "Grey", "3 tones", "2 tones"];
    let mut vi = match refs.view.values {
        1 => 1,
        3 => 2,
        2 => 3,
        _ => 0,
    };
    f.row_in(tools, 0.0, |f| {
        if f.tabs(&id("values"), &names, &mut vi).changed {
            refs.view.values = [0, 1, 3, 2][vi];
        }
    });
    let y = tools.bottom() + 8.0;
    for ((name, text), r) in CHIPS.iter().zip(&chip_rects) {
        let r = Rect::new(r.x, r.y + y, r.w, r.h);
        let v = &s.tooling.refs.view;
        let on = match *name {
            "squint" => v.squint,
            "draw" => v.draw_on,
            _ => v.show_drawing,
        };
        #[cfg(test)]
        s.panel.hits.push((id(name), r));
        let refs = &mut s.tooling.refs;
        if !kit::pill(
            f,
            &id(name),
            r,
            text,
            if on { Kind::Primary } else { Kind::Secondary },
            true,
        ) {
            continue;
        }
        match *name {
            "squint" => refs.view.squint = !refs.view.squint,
            "draw" => {
                refs.view.draw_on = !refs.view.draw_on;
                if refs.view.draw_on {
                    refs.view.show_drawing = true;
                    refs.view.pick = false;
                }
            }
            _ => refs.view.show_drawing = !refs.view.show_drawing,
        }
    }
    let l = f.lay_out(
        &note(s),
        &Style::body(12.0, alpha(t.ink, 0.6)).weight(600),
        Some(body.w),
    );
    f.put_text(&l, body.x, y + chips_h + 8.0);
}

/// The line under the viewer: the picture's name, which of how many, what a press does.
fn note(s: &State) -> String {
    let refs = &s.tooling.refs;
    // (a picture found in the app: its credit, as its licence asks)
    let credit = refs
        .current()
        .and_then(|p| crate::shell::engine::ref_find::credit_of(s, &p.file));
    let name = match credit {
        Some(c) => c.line(),
        None => refs.current().map_or(String::new(), |p| p.name.clone()),
    };
    format!(
        "{} · {} of {}{}",
        name,
        refs.at + 1,
        refs.pics.len(),
        if refs.view.draw_on {
            " · a pen on it draws on the canvas"
        } else if refs.view.pick {
            " · click to pick its colour"
        } else {
            ""
        }
    )
}

/// Pills for `items` (name, text) from (x, y) on, a row at a time within `w`: where each
/// goes, and the height of them all.
fn flow(f: &mut Frame, items: &[(&str, &str)], x: f32, y: f32, w: f32) -> (Vec<Rect>, f32) {
    let (mut cx, mut cy) = (x, y);
    let mut out = Vec::with_capacity(items.len());
    for (_, text) in items {
        let pw = (kit::pill_width(f, text) - 12.0).min(w);
        if cx > x && cx + pw > x + w {
            cx = x;
            cy += 36.0 + 6.0;
        }
        out.push(Rect::new(cx, cy, pw, 36.0));
        cx += pw + 6.0;
    }
    (out, if items.is_empty() { 0.0 } else { cy - y + 36.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_grey_and_notan_tones() {
        let px = [0u8, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 128];
        assert_eq!(valued(&px, 0), px.to_vec());
        let g = valued(&px, 1);
        assert_eq!(&g[4..8], &[100, 100, 100, 255]);
        let two = valued(&px, 2);
        assert_eq!((two[0], two[4], two[8], two[11]), (0, 0, 255, 128));
        let three = valued(&px, 3);
        assert_eq!((three[0], three[4], three[8]), (0, 140, 255));
    }

    #[test]
    fn a_squint_softens_an_edge_and_keeps_flat_colour() {
        let (w, h) = (40u32, 10u32);
        let px: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                if i % w < 20 {
                    [0, 0, 0, 255]
                } else {
                    [255, 255, 255, 255]
                }
            })
            .collect();
        let b = squinted(&px, w, h, 3);
        let at = |x: u32| b[((5 * w + x) * 4) as usize];
        assert_eq!(at(0), 0, "far from the edge: as it was");
        assert_eq!(at(39), 255);
        assert!(
            at(19) > 20 && at(20) < 235,
            "the edge softened: {} {}",
            at(19),
            at(20)
        );
        // see-through stays see-through, and doesn't darken
        let clear: Vec<u8> = (0..w * h).flat_map(|_| [255, 0, 0, 0]).collect();
        assert!(squinted(&clear, w, h, 3).chunks(4).all(|p| p[3] == 0));
    }

    #[test]
    fn a_picture_lies_on_the_canvas_fitted_and_centred() {
        assert_eq!(
            picture_on_canvas(1920.0, 1080.0, 500.0, 500.0),
            [420.0, 0.0, 1080.0, 1080.0]
        );
        let a = PenArea {
            screen: Rect::new(100.0, 50.0, 200.0, 100.0),
            canvas: [420.0, 0.0, 1080.0, 1080.0],
            flip: false,
            hit: Rect::new(100.0, 50.0, 200.0, 100.0),
            floating: false,
        };
        assert_eq!(
            a.to_canvas(200.0, 100.0),
            (960.0, 540.0),
            "the middle: the middle"
        );
        let f = PenArea { flip: true, ..a };
        assert_eq!(
            f.to_canvas(100.0, 50.0),
            (1500.0, 0.0),
            "mirrored: the other side"
        );
    }
}
