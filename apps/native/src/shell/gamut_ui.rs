//! The colour wheel and its gamut masks on screen (S14-T06; the maths is
//! [`crate::shell::gamut`]):
//!
//! - the Colour tab's **Square / Wheel** switch and its **Mask** menu (none, the
//!   ready-made masks, your own, one from the colour harmony, make your own, import,
//!   export);
//! - the **wheel**: hue round it, saturation out from the middle, its **Light** slider under
//!   it; with a mask on, the colours outside are faded and a pick there lands on the
//!   nearest colour inside; the **Turn** slider turns the mask round the wheel;
//! - the **Gamut mask** window, to make your own: click points for a shape, or drag a
//!   circle; several shapes in one mask.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use super::kit;
use crate::shell::gamut::{self, Mask, Shape};
use crate::shell::tools::{hsv_to_rgb, rgb_to_hsv};
use crate::state::{Action, State};

/// The Mask menu (beside Square / Wheel).
pub const MENU: &str = "panel/gamut-menu";
/// The menu's items that aren't masks.
pub const NO_MASK: &str = "No mask";
pub const FROM_HARMONY: &str = "Mask from the harmony";
pub const MAKE: &str = "Make your own mask…";
pub const EDIT: &str = "Change this mask…";
/// Asked of the engine's files (a file dialog).
pub const IMPORT: &str = "Import a mask…";
pub const EXPORT: &str = "Export this mask…";

/// The menu's choices: (text, hint), "-" a line.
pub fn menu_items(s: &State) -> Vec<(String, String)> {
    let tick = |on: bool| if on { "✓" } else { "" }.to_string();
    let now = s.gamut.as_ref().map(|m| m.name.as_str());
    let mut out = vec![(NO_MASK.to_string(), tick(now.is_none()))];
    out.push(("-".into(), String::new()));
    for (id, name, _) in gamut::PRESETS {
        let _ = id;
        out.push((name.to_string(), tick(now == Some(name))));
    }
    // the content packs' masks (S17-T04)
    let packed = pack_masks();
    if !packed.is_empty() {
        out.push(("-".into(), String::new()));
        for (label, m) in &packed {
            out.push((label.clone(), tick(now == Some(m.name.as_str()))));
        }
    }
    let own: Vec<&Mask> = s.settings.gamut_masks.iter().collect();
    if !own.is_empty() {
        out.push(("-".into(), String::new()));
        for m in own {
            out.push((
                format!("{} (yours)", m.name),
                tick(now == Some(m.name.as_str())),
            ));
        }
    }
    out.push(("-".into(), String::new()));
    let (_, harmony, _) = crate::shell::palettes::HARMONIES
        [s.panel.harmony % crate::shell::palettes::HARMONIES.len()];
    out.push((FROM_HARMONY.to_string(), harmony.to_string()));
    out.push((MAKE.to_string(), String::new()));
    if s.gamut.is_some() {
        out.push((EDIT.to_string(), String::new()));
    }
    out.push((IMPORT.to_string(), String::new()));
    if s.gamut.is_some() {
        out.push((EXPORT.to_string(), String::new()));
    }
    out
}

/// The masks in the content packs this person can use (S17-T04): (the menu's text, the
/// mask). Damaged ones are left out.
pub fn pack_masks() -> Vec<(String, Mask)> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Masks) {
        if let packs::Items::Masks(list) = &p.items {
            for it in list {
                if let Some(m) = gamut::from_json(Some(&it.mask)) {
                    out.push((format!("{} · {}", m.name, p.name), m));
                }
            }
        }
    }
    out
}

/// A pick in the Mask menu (also the tests' way in). Returns whether it was one.
pub fn picked(s: &mut State, item: &str) -> bool {
    let keep_turn = |s: &State| s.gamut.as_ref().map_or(0.0, |m| m.turn);
    let mask = match item {
        NO_MASK => None,
        FROM_HARMONY => {
            let kind = crate::shell::palettes::HARMONIES
                [s.panel.harmony % crate::shell::palettes::HARMONIES.len()]
            .0;
            let [h, sat, _] = rgb_to_hsv(s.colour);
            let hue = if sat > 0.05 { h } else { s.panel.hue };
            match gamut::from_harmony(kind, hue) {
                Some(m) => Some(m),
                None => {
                    s.project.note = "That harmony has no mask: pick Complementary, Analogous, \
                                      Triadic or Split first."
                        .into();
                    return true;
                }
            }
        }
        MAKE => {
            s.dialogs.gamut.show(None);
            return true;
        }
        EDIT => {
            let m = s.gamut.clone();
            s.dialogs.gamut.show(m);
            return true;
        }
        IMPORT | EXPORT => {
            s.actions.push(Action::Other(item.to_string()));
            return true;
        }
        x => {
            if let Some((id, ..)) = gamut::PRESETS.iter().find(|p| p.1 == x) {
                let Some(mut m) = gamut::preset(id) else {
                    return false;
                };
                m.turn = keep_turn(s);
                Some(m)
            } else if let Some((_, m)) = pack_masks().into_iter().find(|(l, _)| l == x) {
                let mut m = m;
                m.turn = keep_turn(s);
                Some(m)
            } else if let Some(name) = x.strip_suffix(" (yours)") {
                match s.settings.gamut_masks.iter().find(|m| m.name == name) {
                    Some(m) => Some(m.clone()),
                    None => return false,
                }
            } else {
                return false;
            }
        }
    };
    set(s, mask);
    true
}

/// The mask in use (kept with the project); the wheel shows from now on.
pub fn set(s: &mut State, mask: Option<Mask>) {
    if s.gamut != mask {
        s.gamut = mask;
        s.project.unsaved = true;
    }
    if s.gamut.is_some() {
        s.settings.colour_wheel = true;
        s.settings.colour_values = false;
    }
}

/// The mask turned to `deg`.
pub fn turn(s: &mut State, deg: f32) {
    if let Some(m) = &mut s.gamut {
        let d = deg.rem_euclid(360.0);
        if m.turn != d {
            m.turn = d;
            s.project.unsaved = true;
        }
    }
}

/// The Colour tab's first row: Square / Wheel, and the Mask menu. Returns its height.
pub fn mode_row(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let h = 32.0;
    let cw = (w * 0.66).min(240.0);
    let mut k = if s.settings.colour_values {
        2
    } else {
        usize::from(s.settings.colour_wheel)
    };
    if kit::choices(
        f,
        "panel/colour-mode",
        Rect::new(x, y, cw, h),
        &["Square", "Wheel", "Values"],
        &mut k,
    ) {
        s.settings.colour_values = k == 2;
        if k < 2 {
            s.settings.colour_wheel = k == 1;
        }
        if k == 2 {
            crate::shell::tour::did(s, "act:Colour values");
        }
    }
    let label = match &s.gamut {
        Some(m) => format!("{} ▾", m.name),
        None => "Mask ▾".to_string(),
    };
    let b = Rect::new(x + cw + 8.0, y, (w - cw - 8.0).max(60.0), h);
    if kit::pill(f, "panel/gamut", b, &label, Kind::Secondary, true) {
        let sc = s.panel.screen;
        let n = menu_items(s).len() as f32;
        let (mw, mh) = (240.0, (12.0 + 26.0 + 32.0 * n).min(sc.h - 16.0));
        let mx = b.x.min(sc.right() - 8.0 - mw).max(sc.x);
        let my = b.bottom().min(sc.bottom() - 8.0 - mh).max(sc.y);
        f.open(MENU, mx, my);
    }
    if f.is_open(MENU) {
        let items = menu_items(s);
        if let Some(item) = f.menu(MENU, |m| {
            m.head("Gamut mask");
            for (text, hint) in &items {
                if text == "-" {
                    m.separator();
                } else {
                    m.item(text, hint);
                }
            }
        }) {
            picked(s, &item);
        }
    }
    h
}

thread_local! {
    /// The wheel's picture last made: what it was made for, and its pixels.
    static WHEEL: RefCell<Option<(String, std::sync::Arc<Vec<u8>>)>> = const { RefCell::new(None) };
    /// The wheel was held last pass.
    static WHEEL_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The wheel's picture (`n` px) at `value` with `mask` over the card's colour, kept while
/// those stay the same.
fn wheel_pixels(n: u32, value: f32, mask: Option<&Mask>, bg: [f32; 3]) -> std::sync::Arc<Vec<u8>> {
    let key = format!(
        "{n}/{:.3}/{}/{:?}",
        value,
        mask.map(|m| gamut::to_json(m).to_string())
            .unwrap_or_default(),
        bg
    );
    WHEEL.with(|w| {
        let mut w = w.borrow_mut();
        if let Some((k, px)) = w.as_ref()
            && *k == key
        {
            return px.clone();
        }
        let px = std::sync::Arc::new(gamut::wheel_picture(n, value, mask, bg));
        *w = Some((key, px.clone()));
        px
    })
}

/// A wheel's place in `r`: its middle and radius.
fn disc(r: Rect) -> ((f32, f32), f32) {
    let d = r.w.min(r.h);
    ((r.x + r.w / 2.0, r.y + r.h / 2.0), d / 2.0)
}

/// The wheel's point (radius 1) under screen point `p`.
fn to_wheel(r: Rect, p: (f32, f32)) -> [f32; 2] {
    let (c, rad) = disc(r);
    [(p.0 - c.0) / rad, (p.1 - c.1) / rad]
}

fn to_screen(r: Rect, p: [f32; 2]) -> (f32, f32) {
    let (c, rad) = disc(r);
    (c.0 + p[0] * rad, c.1 + p[1] * rad)
}

/// Draws a wheel in `r` (square) at `value`, with `mask`.
fn draw_wheel(f: &mut Frame, key: &str, r: Rect, value: f32, mask: Option<&Mask>) {
    let t = f.theme();
    let n = (r.w.min(r.h) * 2.0).round().clamp(64.0, 640.0) as u32;
    let px = wheel_pixels(n, value, mask, [t.card[0], t.card[1], t.card[2]]);
    let (c, rad) = disc(r);
    f.picture(
        key,
        n,
        n,
        &px,
        Rect::new(c.0 - rad, c.1 - rad, rad * 2.0, rad * 2.0),
    );
    f.put(
        Quad::rect(c.0 - rad, c.1 - rad, rad * 2.0, rad * 2.0, [0.0; 4])
            .radius(rad)
            .border(1.0, alpha(t.ink, 0.15)),
    );
}

/// The Colour tab's wheel: the wheel (a click or drag picks; with a mask, only inside it),
/// then Light, and Turn while a mask is on, in at most `room` high (the wheel gets
/// smaller to fit, down to 96 px). Returns its height.
pub fn wheel(f: &mut Frame, x: f32, y: f32, w: f32, room: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let sliders = if s.gamut.is_some() { 70.0 } else { 40.0 };
    let d = w.min(220.0).min(room - sliders).max(96.0);
    let r = Rect::new(x + (w - d) / 2.0, y, d, d);
    let [h0, sat0, val0] = rgb_to_hsv(s.colour);
    if sat0 > 0.05 && val0 > 0.05 {
        s.panel.hue = h0;
    }
    #[cfg(test)]
    s.panel.hits.push(("wheel".into(), r));
    let res = f.interact(id("panel/wheel"), r);
    if res.held {
        let p = f.pointer();
        let q = to_wheel(r, (p.x, p.y));
        let (hue, sat) = gamut::hue_sat(q);
        let (hue, sat) = match &s.gamut {
            Some(m) => m.clamp_hs(hue, sat),
            None => (hue, sat),
        };
        let c = hsv_to_rgb(hue, sat, val0.max(0.02));
        if c != s.colour {
            s.colour = c;
            s.colour_name = crate::shell::panel::hex_name(c);
            s.panel.hue = hue;
        }
    }
    // (a pick through a mask: counted once, when the press ends)
    let was = WHEEL_HELD.with(|h| h.replace(res.held));
    if was && !res.held && s.gamut.is_some() {
        s.gamut_picks += 1;
    }
    draw_wheel(f, "panel/wheel", r, val0.max(0.02), s.gamut.as_ref());
    // where the colour is
    let hue = if sat0 > 0.05 { h0 } else { s.panel.hue };
    let (kx, ky) = to_screen(r, gamut::polar(hue, sat0));
    let k = 14.0;
    f.put(
        Quad::rect(kx - k / 2.0, ky - k / 2.0, k, k, s.colour)
            .radius(k / 2.0)
            .border(3.0, t.card),
    );
    f.put(
        Quad::rect(
            kx - k / 2.0 - 1.0,
            ky - k / 2.0 - 1.0,
            k + 2.0,
            k + 2.0,
            [0.0; 4],
        )
        .radius(k / 2.0 + 1.0)
        .border(1.0, alpha(t.ink, 0.4)),
    );
    let mut cy = r.bottom() + 10.0;
    // Light: the colour's value (the wheel shows every hue and saturation at it)
    let mut light = (val0 * 100.0).round();
    if light_row(f, "panel/wheel-light", x, cy, w, "Light", &mut light, 100.0) {
        let c = hsv_to_rgb(hue, sat0, (light / 100.0).clamp(0.0, 1.0));
        s.colour = c;
        s.colour_name = crate::shell::panel::hex_name(c);
    }
    cy += 30.0;
    if let Some(m) = &s.gamut {
        let mut deg = m.turn.round();
        if light_row(f, "panel/gamut-turn", x, cy, w, "Turn", &mut deg, 359.0) {
            turn(s, deg);
        }
        cy += 30.0;
    }
    cy - y
}

/// A compact slider row: its label, a track, the number. Returns whether it changed.
#[allow(clippy::too_many_arguments)]
fn light_row(
    f: &mut Frame,
    name: &str,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    value: &mut f32,
    max: f32,
) -> bool {
    let t = f.theme();
    let l = f.lay_out(label, &Style::body(12.0, t.ink).weight(600), None);
    f.put_text(&l, x, y + (22.0 - l.height) / 2.0);
    let shown = if label == "Turn" {
        format!("{}°", *value as i32)
    } else {
        format!("{}%", *value as i32)
    };
    let v = f.lay_out(&shown, &Style::body(12.0, kit::subtle()).weight(600), None);
    f.put_text(&v, x + w - v.width, y + (22.0 - v.height) / 2.0);
    let track = Rect::new(x + 52.0, y, (w - 52.0 - 48.0).max(40.0), 22.0);
    let res = f.interact(id(name), track);
    let k = 14.0;
    let mut changed = false;
    if res.held {
        let u = ((f.pointer().x - track.x - k / 2.0) / (track.w - k)).clamp(0.0, 1.0);
        let nv = (u * max).round();
        if nv != *value {
            *value = nv;
            changed = true;
        }
    }
    let u = (*value / max).clamp(0.0, 1.0);
    let cy = track.y + track.h / 2.0;
    let kx = track.x + k / 2.0 + (track.w - k) * u;
    f.put(Quad::rect(track.x, cy - 2.0, track.w, 4.0, t.line).radius(2.0));
    f.put(Quad::rect(track.x, cy - 2.0, kx - track.x, 4.0, t.coral).radius(2.0));
    f.put(Quad::rect(kx - k / 2.0, cy - k / 2.0, k, k, t.coral).radius(k / 2.0));
    changed
}

// ---- the Gamut mask window: make your own ----

/// The window's state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GamutWin {
    pub open: bool,
    was: bool,
    pub name: String,
    /// the shapes made so far (unturned)
    pub shapes: Vec<Shape>,
    /// the shape being made: its points so far
    pub points: Vec<[f32; 2]>,
    /// 0 points (a shape), 1 a circle (a drag: middle, then size)
    pub tool: usize,
    /// a circle being dragged: its middle
    circle_from: Option<[f32; 2]>,
    /// the own mask being changed (its name), if it's one of yours
    pub editing: Option<String>,
    /// the window's tab (#1161): 0 Use, 1 Make your own, 2 Files
    pub tab: usize,
}

impl GamutWin {
    /// Opens it on `mask` (its shapes as they lie now), or empty.
    pub fn show(&mut self, mask: Option<Mask>) {
        *self = GamutWin {
            open: true,
            tab: 1,
            ..Default::default()
        };
        match mask {
            Some(m) => {
                self.name = m.name.clone();
                self.shapes = m.placed();
                self.editing = Some(m.name);
            }
            None => self.name = "My mask".into(),
        }
    }

    /// The shapes, the one being made too (if it has enough points).
    pub fn mask(&self) -> Mask {
        let mut shapes = self.shapes.clone();
        if self.points.len() >= 3 {
            shapes.push(Shape::Polygon {
                pts: self.points.clone(),
            });
        }
        Mask {
            name: self.name.trim().to_string(),
            shapes,
            turn: 0.0,
        }
    }

    /// A click on the wheel at `p` (radius-1 coordinates).
    pub fn click(&mut self, p: [f32; 2]) {
        let p = clamp_disc(p);
        if self.tool == 0 && self.points.len() < gamut::MAX_POINTS {
            self.points.push(p);
        }
    }

    /// Ends the shape being made (a shape needs 3 points; fewer are dropped).
    pub fn finish(&mut self) {
        let pts = std::mem::take(&mut self.points);
        if pts.len() >= 3 && self.shapes.len() < gamut::MAX_SHAPES {
            self.shapes.push(Shape::Polygon { pts });
        }
    }

    /// The last point, or else the last shape, taken back.
    pub fn undo(&mut self) {
        if self.points.pop().is_none() {
            self.shapes.pop();
        }
    }
}

fn clamp_disc(p: [f32; 2]) -> [f32; 2] {
    let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
    if d > 1.0 { [p[0] / d, p[1] / d] } else { p }
}

/// Saves the window's mask as one of yours (a mask of that name is replaced) and uses it.
/// Returns why not, if it can't.
pub fn save(s: &mut State) -> Result<(), String> {
    let w = &mut s.dialogs.gamut;
    w.finish();
    let mut m = w.mask();
    if m.name.is_empty() {
        m.name = "My mask".into();
    }
    // (a ready-made mask's name is taken: yours get their own)
    if gamut::PRESETS.iter().any(|p| p.1 == m.name) {
        m.name = format!("{} (mine)", m.name);
    }
    let Some(m) = m.sane() else {
        return Err(
            "Add a shape first: click at least 3 points on the wheel, or drag a circle.".into(),
        );
    };
    let own = &mut s.settings.gamut_masks;
    if let Some(old) = &s.dialogs.gamut.editing {
        own.retain(|x| x.name != *old);
    }
    own.retain(|x| x.name != m.name);
    own.push(m.clone());
    set(s, Some(m));
    Ok(())
}

/// The design's width; as tall as the tab needs (#1161).
const SIZE: (f32, f32) = (560.0, 0.0);
/// The window's tabs: an icon over each name.
const TABS: [(&str, &str); 3] = [
    ("Use", "M12 3a9 9 0 100 18 9 9 0 000-18z"),
    ("Make your own", "M4 19l8-15 8 15z"),
    ("Files", "M6 3h8l4 4v14H6z"),
];

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.dialogs.gamut.open {
        return;
    }
    let mut open = s.dialogs.gamut.open;
    let mut was = s.dialogs.gamut.was;
    let mut act: Option<&str> = None;
    let mut pick: Option<String> = None;
    let mut turn_to: Option<f32> = None;
    let editing_own = s
        .dialogs
        .gamut
        .editing
        .as_ref()
        .is_some_and(|n| s.settings.gamut_masks.iter().any(|m| m.name == *n));
    let value = rgb_to_hsv(s.colour)[2].max(0.6);
    // the masks to pick from (the menu's, without its separators and windows)
    let masks: Vec<String> = menu_items(s)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| t != "-" && ![MAKE, EDIT, IMPORT, EXPORT].contains(&t.as_str()))
        .collect();
    let in_use = s.gamut.clone();
    let mut show_on = if s.settings.colour_values {
        2
    } else {
        usize::from(s.settings.colour_wheel)
    };
    let show_was = show_on;
    kit::modal(
        f,
        "dialog/gamut",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Gamut mask",
        |f| {
            let t = f.theme();
            let w = &mut s.dialogs.gamut;
            let tr = f.alloc(0.0, 74.0);
            let items: Vec<(&str, &str)> = TABS.iter().map(|(n, i)| (*i, *n)).collect();
            if kit::icon_choices(f, "gamut/tabs", tr, &items, &mut w.tab) {
                w.finish();
            }
            // the wheel, with the mask being made (or the one in use)
            let d = 240.0f32;
            let row = f.alloc(0.0, d);
            let wr = Rect::new(row.x + (row.w - d) / 2.0, row.y, d, d);
            let making = w.tab == 1;
            if making {
                let res = f.interact(id("gamut/wheel"), wr);
                let p = f.pointer();
                let q = clamp_disc(to_wheel(wr, (p.x, p.y)));
                if w.tool == 1 {
                    if res.held && w.circle_from.is_none() {
                        w.circle_from = Some(q);
                    }
                    if !res.held
                        && let Some(c) = w.circle_from.take()
                    {
                        let r = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt();
                        if r > 0.02 && w.shapes.len() < gamut::MAX_SHAPES {
                            w.shapes.push(Shape::Circle { c, r });
                        }
                    }
                } else if res.clicked {
                    w.click(q);
                }
                let shown = w.mask();
                draw_wheel(
                    f,
                    "gamut/wheel",
                    wr,
                    value,
                    (!shown.shapes.is_empty()).then_some(&shown),
                );
                // the shape being made: its points and edges so far
                for (i, pt) in w.points.iter().enumerate() {
                    let a = to_screen(wr, *pt);
                    if i > 0 {
                        f.put(Quad::segment(to_screen(wr, w.points[i - 1]), a, 2.0, t.ink));
                    }
                    f.put(Quad::rect(a.0 - 4.0, a.1 - 4.0, 8.0, 8.0, t.coral).radius(4.0));
                }
                if let (Some(c), true) = (w.circle_from, res.held) {
                    let a = to_screen(wr, c);
                    let (_, rad) = disc(wr);
                    let r = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt() * rad;
                    f.put(
                        Quad::rect(a.0 - r, a.1 - r, r * 2.0, r * 2.0, [0.0; 4])
                            .radius(r)
                            .border(2.0, t.ink),
                    );
                }
            } else {
                draw_wheel(f, "gamut/wheel", wr, value, in_use.as_ref());
            }
            match w.tab {
                0 => {
                    kit::labelled_choices(
                        f,
                        "gamut/show-on",
                        "Show on",
                        &["Square", "Wheel", "Values"],
                        &mut show_on,
                    );
                    let r = f.alloc(0.0, 44.0);
                    kit::put_line(f, "Mask", r.x, r.y + 13.0, 14.0, kit::subtle(), 600, None);
                    let now = in_use.as_ref().map_or(NO_MASK, |m| m.name.as_str());
                    let refs: Vec<&str> = masks.iter().map(String::as_str).collect();
                    let br = Rect::new(r.right() - 280.0, r.y, 280.0, 44.0);
                    if let Some(i) = kit::popup_button(f, "gamut/mask", br, now, &refs) {
                        pick = Some(masks[i].clone());
                    }
                    if let Some(m) = &in_use {
                        let mut deg = m.turn;
                        let label = format!("{:.0}°", deg);
                        if kit::labelled_slider(
                            f,
                            "gamut/turn",
                            "Turn",
                            &label,
                            &mut deg,
                            0.0,
                            359.0,
                        ) {
                            turn_to = Some(deg);
                        }
                    }
                }
                1 => {
                    let fw = f.remaining().w;
                    f.row(44.0, |f| {
                        f.text_field("gamut/name", &mut w.name, "Name", fw);
                    });
                    if kit::labelled_choices(
                        f,
                        "gamut/tool",
                        "Make a shape with",
                        &["Points", "Circle"],
                        &mut w.tool,
                    ) {
                        w.finish();
                    }
                    let hint = if w.tool == 0 {
                        "Click round the colours to keep. Finish shape closes it; start another for a second shape."
                    } else {
                        "Drag from a circle\u{2019}s middle out to its size."
                    };
                    kit::text(f, hint, 13.0, kit::subtle(), 500);
                    let n = w.shapes.len() + usize::from(w.points.len() >= 3);
                    let any = !w.points.is_empty() || !w.shapes.is_empty();
                    let r = f.alloc(0.0, 44.0);
                    let k = if editing_own { 4.0 } else { 3.0 };
                    let bw = (r.w - 10.0 * (k - 1.0)) / k;
                    let at = |i: f32| Rect::new(r.x + i * (bw + 10.0), r.y, bw, 44.0);
                    if kit::pill(
                        f,
                        "gamut/finish",
                        at(0.0),
                        "Finish shape",
                        Kind::Secondary,
                        w.points.len() >= 3,
                    ) {
                        w.finish();
                    }
                    if kit::pill(f, "gamut/undo", at(1.0), "Undo", Kind::Secondary, any) {
                        w.undo();
                    }
                    if kit::pill(f, "gamut/clear", at(2.0), "Clear", Kind::Secondary, any) {
                        w.points.clear();
                        w.shapes.clear();
                    }
                    if editing_own
                        && kit::pill(f, "gamut/delete", at(3.0), "Delete", Kind::Secondary, true)
                    {
                        act = Some("delete");
                    }
                    let count = match n {
                        0 => "No shapes yet".to_string(),
                        1 => "1 shape".to_string(),
                        n => format!("{n} shapes"),
                    };
                    kit::text(f, &count, 13.0, kit::subtle(), 600);
                }
                _ => {
                    let r = f.alloc(0.0, 44.0);
                    let bw = (r.w - 10.0) / 2.0;
                    if kit::pill(
                        f,
                        "gamut/import",
                        Rect::new(r.x, r.y, bw, 44.0),
                        IMPORT,
                        Kind::Secondary,
                        true,
                    ) {
                        pick = Some(IMPORT.into());
                    }
                    if kit::pill(
                        f,
                        "gamut/export",
                        Rect::new(r.x + bw + 10.0, r.y, bw, 44.0),
                        EXPORT,
                        Kind::Secondary,
                        in_use.is_some(),
                    ) {
                        pick = Some(EXPORT.into());
                    }
                    kit::text(
                        f,
                        "A mask is a small file: share it, or bring in one someone made.",
                        13.0,
                        kit::subtle(),
                        500,
                    );
                }
            }
            let last = if w.tab == 1 { "Save and use" } else { "Done" };
            match kit::footer(
                f,
                &[
                    ("gamut/none", NO_MASK, Kind::Secondary),
                    ("gamut/save", last, Kind::Primary),
                ],
            ) {
                Some(0) => act = Some("none"),
                Some(_) if w.tab == 1 => act = Some("save"),
                Some(_) => act = Some("done"),
                None => {}
            }
        },
    );
    if show_on != show_was {
        s.settings.colour_values = show_on == 2;
        if show_on < 2 {
            s.settings.colour_wheel = show_on == 1;
        }
    }
    if let Some(d) = turn_to {
        turn(s, d);
    }
    if let Some(item) = pick {
        picked(s, &item);
    }
    match act {
        Some("save") => match save(s) {
            Ok(()) => {
                open = false;
                f.close();
            }
            Err(e) => s.project.note = e,
        },
        Some("none") => {
            set(s, None);
            open = false;
            f.close();
        }
        Some("delete") => {
            if let Some(n) = s.dialogs.gamut.editing.clone() {
                s.settings.gamut_masks.retain(|m| m.name != n);
                if s.gamut.as_ref().is_some_and(|m| m.name == n) {
                    set(s, None);
                }
            }
            open = false;
            f.close();
        }
        Some(_) => {
            open = false;
            f.close();
        }
        None => {}
    }
    let w = &mut s.dialogs.gamut;
    w.open = open;
    w.was = was && open;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_presets_yours_and_the_harmony() {
        let mut s = State::demo();
        let items: Vec<String> = menu_items(&s).into_iter().map(|x| x.0).collect();
        assert!(items.contains(&"Triad".to_string()));
        assert!(
            !items.contains(&EXPORT.to_string()),
            "nothing to export yet"
        );
        assert!(picked(&mut s, "Triad"));
        assert_eq!(s.gamut.as_ref().unwrap().name, "Triad");
        assert!(s.settings.colour_wheel, "a mask shows the wheel");
        // turning keeps through a change of preset
        turn(&mut s, 400.0);
        assert_eq!(s.gamut.as_ref().unwrap().turn, 40.0);
        assert!(picked(&mut s, "Split complementary"));
        assert_eq!(s.gamut.as_ref().unwrap().turn, 40.0);
        // from the harmony: triadic at the colour's hue
        s.panel.harmony = 2;
        s.colour = hsv_to_rgb(200.0, 0.8, 0.9);
        assert!(picked(&mut s, FROM_HARMONY));
        let m = s.gamut.clone().unwrap();
        assert_eq!(m.name, "Triad");
        assert!((m.turn - 200.0).abs() < 0.5);
        assert!(picked(&mut s, NO_MASK));
        assert!(s.gamut.is_none());
    }

    #[test]
    fn your_own_mask_is_made_saved_and_listed() {
        let mut s = State::demo();
        assert!(picked(&mut s, MAKE));
        assert!(s.dialogs.gamut.open);
        // not enough yet
        s.dialogs.gamut.click([0.0, -0.9]);
        assert!(save(&mut s).is_err());
        s.dialogs.gamut.show(None);
        for p in [[0.0, -0.9], [0.5, 0.0], [-0.5, 0.0]] {
            s.dialogs.gamut.click(p);
        }
        s.dialogs.gamut.finish();
        s.dialogs.gamut.shapes.push(Shape::Circle {
            c: [0.0, 0.6],
            r: 0.2,
        });
        s.dialogs.gamut.name = "Sunset".into();
        save(&mut s).unwrap();
        assert_eq!(s.settings.gamut_masks.len(), 1);
        assert_eq!(s.gamut.as_ref().unwrap().shapes.len(), 2);
        let items: Vec<String> = menu_items(&s).into_iter().map(|x| x.0).collect();
        assert!(items.contains(&"Sunset (yours)".to_string()));
        assert!(items.contains(&EXPORT.to_string()));
        picked(&mut s, NO_MASK);
        assert!(picked(&mut s, "Sunset (yours)"));
        assert_eq!(s.gamut.as_ref().unwrap().name, "Sunset");
        // saving again under the same name replaces it
        s.dialogs.gamut.show(s.gamut.clone());
        s.dialogs.gamut.undo();
        save(&mut s).unwrap();
        assert_eq!(s.settings.gamut_masks.len(), 1);
        assert_eq!(s.settings.gamut_masks[0].shapes.len(), 1);
        // a ready-made name isn't taken over
        s.dialogs.gamut.show(gamut::preset("triad"));
        save(&mut s).unwrap();
        assert!(
            s.settings
                .gamut_masks
                .iter()
                .any(|m| m.name == "Triad (mine)")
        );
    }
}
