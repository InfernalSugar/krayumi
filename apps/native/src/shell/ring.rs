//! The canvas's quick ring: a right-click (or a pen's side button) on the canvas opens a
//! ring of buttons round the pointer: the colour (its pop-up opens beside the ring), the
//! brush, the eraser, the eyedropper and fill, undo and redo, and "More", the canvas menu
//! with everything else, where the ring was.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::state::{Action, State, Tool};

/// The ring's name (as a menu: one open at a time, Escape or a press elsewhere closes it).
pub const RING: &str = "canvas/ring";
/// The brush pop-up "Brush type" opens beside the ring.
pub const BRUSHES: &str = "canvas/ring-brushes";
/// A button's size.
pub const BUTTON: f32 = 46.0;
/// How many buttons a ring may have.
pub const MAX_SPOTS: usize = 12;

/// A button on the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Colour,
    /// a little pop-up of brushes to pick one from
    BrushType,
    Tool(Tool),
    Undo,
    Redo,
    More,
}

/// The buttons as they come, clockwise from the top (Settings' "Quick ring" changes them).
pub const SPOTS: [Spot; 9] = [
    Spot::Colour,
    Spot::BrushType,
    Spot::Tool(Tool::Brush),
    Spot::Tool(Tool::Eraser),
    Spot::Tool(Tool::Eyedropper),
    Spot::Redo,
    Spot::More,
    Spot::Undo,
    Spot::Tool(Tool::Fill),
];

/// Every button a ring can have, in the order Settings offers them.
pub fn all() -> Vec<Spot> {
    let mut v = vec![
        Spot::Colour,
        Spot::BrushType,
        Spot::Undo,
        Spot::Redo,
        Spot::More,
    ];
    v.extend(
        crate::shell::tools::ALL_TOOLS
            .iter()
            .map(|t| Spot::Tool(*t)),
    );
    v
}

impl Spot {
    /// As Settings keeps it ("colour", "brush-type", "undo", "redo", "more", "tool:Eraser").
    pub fn key(self) -> String {
        match self {
            Spot::Colour => "colour".into(),
            Spot::BrushType => "brush-type".into(),
            Spot::Undo => "undo".into(),
            Spot::Redo => "redo".into(),
            Spot::More => "more".into(),
            Spot::Tool(t) => format!("tool:{t:?}"),
        }
    }
    pub fn from_key(k: &str) -> Option<Spot> {
        all().into_iter().find(|s| s.key() == k)
    }
    pub fn name(self) -> &'static str {
        match self {
            Spot::Colour => "Colour",
            Spot::BrushType => "Brush type",
            Spot::Tool(t) => crate::shell::tools::tool_info(t).0,
            Spot::Undo => "Undo",
            Spot::Redo => "Redo",
            Spot::More => "More…",
        }
    }
    pub fn icon(self) -> &'static str {
        use crate::shell::{header, tools};
        match self {
            Spot::Colour => "",
            // (brushes in a row: a list to pick from)
            Spot::BrushType => "M4 6h16 M4 12h16 M4 18h10",
            Spot::Tool(t) => tools::tool_info(t).2,
            Spot::Undo => header::UNDO,
            Spot::Redo => header::REDO,
            Spot::More => "M5 12h.01 M12 12h.01 M19 12h.01",
        }
    }
}

/// The ring's buttons, as Settings has them (any it doesn't know left out; "More…" always
/// there: everything else is in its menu).
pub fn spots(s: &State) -> Vec<Spot> {
    spots_of(&s.settings.ring)
}

/// [`spots`] from Settings' keys.
pub fn spots_of(keys: &[String]) -> Vec<Spot> {
    let mut v: Vec<Spot> = Vec::new();
    for k in keys {
        if let Some(x) = Spot::from_key(k)
            && !v.contains(&x)
        {
            v.push(x);
        }
    }
    if !v.contains(&Spot::More) {
        v.push(Spot::More);
    }
    v.truncate(MAX_SPOTS);
    if !v.contains(&Spot::More) {
        v.pop();
        v.push(Spot::More);
    }
    v
}

/// The ring's rings (design E, "dark studio in a colour halo"), from the middle out: the
/// colour with the size round it, the last brushes, the buttons, the hue halo.
const SIZE_R: f32 = 34.0;
const CENTRE: f32 = 26.0;
const BRUSH_R: f32 = 67.0;
const CHIP: f32 = 19.0;
const TOOLS_IN: f32 = 100.0;
const TOOLS_OUT: f32 = 180.0;
const HALO_IN: f32 = 186.0;
const HALO_OUT: f32 = 208.0;
/// How many of the last brushes the ring shows.
pub const RECENT: usize = 5;

/// From the middle to the buttons' middles (`n` buttons: their wedges share the ring).
pub fn radius(_n: usize) -> f32 {
    (TOOLS_IN + TOOLS_OUT) / 2.0
}

/// The ring's middle for a press at `at` (`n` buttons): moved in so the whole ring is in
/// the window.
pub fn middle(win: Rect, at: (f32, f32), _n: usize) -> (f32, f32) {
    let r = HALO_OUT + 8.0;
    (
        at.0.clamp(win.x + r, (win.right() - r).max(win.x + r)),
        at.1.clamp(win.y + r, (win.bottom() - r).max(win.y + r)),
    )
}

/// Button `i` of `n`'s middle round the middle `c` (clockwise from the top).
pub fn spot_at(c: (f32, f32), i: usize, n: usize) -> (f32, f32) {
    at_angle(
        c,
        i as f32 * std::f32::consts::TAU / n.max(1) as f32,
        radius(n),
    )
}

/// Recent brush `k`'s middle round the middle `c`.
pub fn brush_at(c: (f32, f32), k: usize) -> (f32, f32) {
    at_angle(c, k as f32 * std::f32::consts::TAU / RECENT as f32, BRUSH_R)
}

/// The hue halo's point for hue `h` (0–360, red at the top, clockwise).
pub fn halo_at(c: (f32, f32), h: f32) -> (f32, f32) {
    at_angle(c, h.to_radians(), (HALO_IN + HALO_OUT) / 2.0)
}

/// The size ring's point for slider value `t` (0–1, clockwise from the top).
pub fn size_at(c: (f32, f32), t: f32) -> (f32, f32) {
    at_angle(c, t * std::f32::consts::TAU * 0.92, SIZE_R)
}

fn at_angle(c: (f32, f32), a: f32, r: f32) -> (f32, f32) {
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}

/// Where a point is round the middle: its angle (0 at the top, clockwise, 0–2π) and how
/// far out.
fn polar(c: (f32, f32), p: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (
        dx.atan2(-dy).rem_euclid(std::f32::consts::TAU),
        dx.hypot(dy),
    )
}

/// A band round `c` from angle `a0` to `a1` (radians, clockwise from the top), between
/// radii `r0` and `r1`, in short pieces.
fn band(f: &mut Frame, c: (f32, f32), a0: f32, a1: f32, r0: f32, r1: f32, col: [f32; 4]) {
    let mid = (r0 + r1) / 2.0;
    let w = r1 - r0;
    let steps = (((a1 - a0) * mid / 6.0).ceil() as usize).max(1);
    // (round ends would stick out of a wedge: the pieces stop short of its edges by half
    // the width's angle)
    let inset = (w / 2.0 / mid).min((a1 - a0) / 2.0 - 1e-3).max(0.0);
    let (s0, s1) = (a0 + inset, a1 - inset);
    for k in 0..steps {
        let (u, v) = (
            s0 + (s1 - s0) * k as f32 / steps as f32,
            s0 + (s1 - s0) * (k + 1) as f32 / steps as f32,
        );
        f.put(Quad::segment(
            at_angle(c, u, mid),
            at_angle(c, v, mid),
            w,
            col,
        ));
    }
    // (and the corners filled square: a thin piece along each edge)
    for e in [a0 + 0.004, a1 - 0.004] {
        f.put(Quad::segment(
            at_angle(c, e, r0 + 1.0),
            at_angle(c, e, r1 - 1.0),
            2.0,
            col,
        ));
    }
}

/// What a press on the ring is about.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Halo,
    Size,
    Centre,
    Brush(usize),
    Button(usize),
}

fn part_at(c: (f32, f32), p: (f32, f32), n: usize) -> Option<Part> {
    let (a, d) = polar(c, p);
    let tau = std::f32::consts::TAU;
    if (HALO_IN - 4.0..=HALO_OUT + 6.0).contains(&d) {
        return Some(Part::Halo);
    }
    if (TOOLS_IN..=TOOLS_OUT + 2.0).contains(&d) && n > 0 {
        let step = tau / n as f32;
        return Some(Part::Button(((a + step / 2.0) / step) as usize % n));
    }
    if (BRUSH_R - CHIP - 2.0..=BRUSH_R + CHIP + 2.0).contains(&d) {
        let step = tau / RECENT as f32;
        let k = ((a + step / 2.0) / step) as usize % RECENT;
        let (bx, by) = brush_at(c, k);
        if (p.0 - bx).hypot(p.1 - by) <= CHIP + 2.0 {
            return Some(Part::Brush(k));
        }
    }
    if (SIZE_R - 7.0..=SIZE_R + 7.0).contains(&d) {
        return Some(Part::Size);
    }
    if d < SIZE_R - 7.0 {
        return Some(Part::Centre);
    }
    None
}

/// The brushes the ring offers: the one in use, then the last ones painted with.
pub fn recent_brushes(s: &State) -> Vec<String> {
    use crate::shell::engine::brushes as br;
    let mut v = vec![s.paint_brush().to_string()];
    for b in &s.settings.recent_brushes {
        if v.len() >= RECENT {
            break;
        }
        if br::exists(b) && !v.contains(b) {
            v.push(b.clone());
        }
    }
    v
}

/// The ring, if it's open (design E): the hue halo (drag round it: the colour's hue), the
/// buttons in wedges, the last brushes (a click paints with one), and in the middle the
/// colour with the brush's size round it (drag round it). `menu`: the canvas menu "More"
/// opens.
pub fn draw(f: &mut Frame, s: &mut State, menu: &str) {
    use crate::shell::engine::brushes as br;
    use crate::shell::tools::{hsv_to_rgb, rgb_to_hsv};
    let Some(at) = f.open_at(RING) else {
        s.ring_flick = None;
        return;
    };
    let t = f.theme();
    let win = f.window();
    let list = spots(s);
    let n = list.len();
    let c = middle(win, at, n);
    let tau = std::f32::consts::TAU;
    let hex = krayumi_ui::theme::hex;
    // the whole ring is one widget: what's under the pointer says which part
    let whole = Rect::new(
        c.0 - HALO_OUT,
        c.1 - HALO_OUT,
        2.0 * HALO_OUT,
        2.0 * HALO_OUT,
    );
    let mut picked: Option<Part> = None;
    let mut over: Option<Part> = None;
    let recent = recent_brushes(s);
    // (a drag that began on the halo or the size ring follows the pen until let go)
    const DRAG: &str = "canvas/ring/drag";
    f.overlay(|f| {
        f.block(whole);
        let res = f.interact(id(&format!("{RING}/all")), whole);
        let p = f.pointer();
        over = res.hovered.then(|| part_at(c, (p.x, p.y), n)).flatten();
        let dragging = f.value(DRAG, 0.0);
        if res.held && p.pressed {
            let d = match over {
                Some(Part::Halo) => 1.0,
                Some(Part::Size) => 2.0,
                _ => 0.0,
            };
            f.set_value(DRAG, d);
        }
        if res.held && (dragging > 0.0 || p.pressed) {
            let (a, _) = polar(c, (p.x, p.y));
            match f.value(DRAG, 0.0) as i32 {
                1 => {
                    let [_, sat, val] = rgb_to_hsv(s.colour);
                    // (a grey has no hue to keep: it gets a strong one)
                    let (sat, val) = if sat < 0.08 {
                        (0.75, val.max(0.6))
                    } else {
                        (sat, val)
                    };
                    let col = hsv_to_rgb(a.to_degrees(), sat, val);
                    s.colour = [col[0], col[1], col[2], s.colour[3]];
                    s.colour_name = crate::shell::panel::hex_name(s.colour);
                }
                2 => {
                    let lo = br::SIZE_MIN.log2();
                    let hi = s.settings.max_brush_size.log2();
                    let tt = (a / (tau * 0.92)).clamp(0.0, 1.0);
                    br::set_from_slider(s, lo + (hi - lo) * tt);
                }
                _ => {}
            }
        }
        if !p.down {
            f.set_value(DRAG, 0.0);
        }
        if res.clicked && dragging == 0.0 {
            picked = part_at(c, (p.x, p.y), n);
        }
        // the pen's side button let go out on a button or a brush: that's picked
        if let Some(q) = s.ring_flick.take()
            && let Some(part @ (Part::Button(_) | Part::Brush(_))) = part_at(c, q, n)
        {
            picked = Some(part);
        }

        // the halo: every hue round, the colour's marked
        let segs = 90;
        for k in 0..segs {
            let a0 = k as f32 * tau / segs as f32;
            let col = hsv_to_rgb(a0.to_degrees() + 2.0, 0.78, 0.92);
            band(
                f,
                c,
                a0,
                a0 + tau / segs as f32 + 0.01,
                HALO_IN,
                HALO_OUT,
                col,
            );
        }
        let [h, _, _] = rgb_to_hsv(s.colour);
        let k = halo_at(c, h);
        f.put(
            Quad::rect(k.0 - 11.0, k.1 - 11.0, 22.0, 22.0, s.colour)
                .radius(11.0)
                .border(4.0, hex(0xFFFFFF)),
        );
        // the dark disc and the buttons' wedges
        let d = 2.0 * (TOOLS_OUT + 3.0);
        f.put(
            Quad::rect(
                c.0 - d / 2.0,
                c.1 - d / 2.0 + 6.0,
                d,
                d,
                [0.0, 0.0, 0.0, 0.25],
            )
            .radius(d / 2.0)
            .shadow(14.0),
        );
        f.put(Quad::rect(c.0 - d / 2.0, c.1 - d / 2.0, d, d, hex(0x1E1E24)).radius(d / 2.0));
        let step = tau / n.max(1) as f32;
        // (one band, thin dark lines between the buttons; the one under the pointer coral)
        band(f, c, 0.0, tau + 0.02, TOOLS_IN, TOOLS_OUT, hex(0x26262D));
        for i in 0..n {
            let e = i as f32 * step - step / 2.0;
            f.put(Quad::segment(
                at_angle(c, e, TOOLS_IN - 1.0),
                at_angle(c, e, TOOLS_OUT + 1.0),
                3.0,
                hex(0x1E1E24),
            ));
        }
        for (i, spot) in list.iter().enumerate() {
            let a0 = i as f32 * step - step / 2.0;
            let on = matches!(spot, Spot::Tool(x) if *x == s.tool);
            let hot = over == Some(Part::Button(i));
            if hot || on {
                let col = if hot { t.coral } else { hex(0x34343C) };
                band(
                    f,
                    c,
                    a0 + 0.02,
                    a0 + step - 0.02,
                    TOOLS_IN + 3.0,
                    TOOLS_OUT - 3.0,
                    col,
                );
            }
            let pc = spot_at(c, i, n);
            if *spot == Spot::Colour {
                f.put(
                    Quad::rect(pc.0 - 11.0, pc.1 - 17.0, 22.0, 22.0, s.colour)
                        .radius(11.0)
                        .border(2.0, t.on_dark),
                );
            } else {
                f.icon(spot.icon(), pc.0 - 10.0, pc.1 - 16.0, 20.0, t.on_dark);
            }
            // (cut to its wedge: never past its edges)
            let room = (step * radius(n) - 14.0).max(30.0);
            let (_, l) = crate::shell::header::fit_text(
                f,
                spot.name(),
                &Style::body(
                    10.5,
                    if hot || on {
                        t.on_dark
                    } else {
                        t.on_dark_muted
                    },
                )
                .weight(600),
                room,
            );
            f.put_text(&l, pc.0 - l.width / 2.0, pc.1 + 8.0);
            if on && !hot {
                // (the tool in use: a coral mark at its foot)
                let m = at_angle(c, a0 + step / 2.0, TOOLS_IN + 5.0);
                f.put(Quad::rect(m.0 - 3.0, m.1 - 3.0, 6.0, 6.0, t.coral).radius(3.0));
            }
        }
        // the inner disc: the last brushes, as their strokes
        let d = 2.0 * (TOOLS_IN - 4.0);
        f.put(
            Quad::rect(c.0 - d / 2.0, c.1 - d / 2.0, d, d, hex(0x16161A))
                .radius(d / 2.0)
                .border(1.5, hex(0x34343C)),
        );
        for (k, bid) in recent.iter().enumerate() {
            let (bx, by) = brush_at(c, k);
            let r = Rect::new(bx - CHIP, by - CHIP, 2.0 * CHIP, 2.0 * CHIP);
            let ring = if k == 0 {
                t.coral
            } else if over == Some(Part::Brush(k)) {
                t.on_dark
            } else {
                hex(0xFFFFFF)
            };
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, hex(0xFFFFFF))
                    .radius(CHIP)
                    .border(2.5, ring),
            );
            // its stroke, drawn here (a picture squeezed into the chip looks pasted on): an
            // S in the colour painted with, as thick and as strong as the brush paints
            let rlog = br::natural_radius(bid).unwrap_or(1.0);
            let width = (rlog.exp() * 0.9).clamp(1.6, 7.0);
            let strength = br::parsed(bid)
                .map_or(1.0, |b| b.get(hokusai::BrushSetting::Opaque).base_value)
                .clamp(0.35, 1.0);
            let ink = if s.colour[0] + s.colour[1] + s.colour[2] > 2.6 {
                hex(0x16161A)
            } else {
                s.colour
            };
            // (its strength as the colour on the white chip: see-through pieces would bead
            // where they overlap)
            let mixc = |k: usize| 1.0 + (ink[k] - 1.0) * strength;
            let col = [mixc(0), mixc(1), mixc(2), 1.0];
            let pt_at = |u: f32| {
                // (a cubic from lower left to upper right, bending down then up)
                let (p0, p1, p2, p3) = ((-12.0, 5.0), (-5.0, -13.0), (4.0, 13.0), (12.0, -5.0));
                let v = 1.0 - u;
                let x = v * v * v * p0.0
                    + 3.0 * v * v * u * p1.0
                    + 3.0 * v * u * u * p2.0
                    + u * u * u * p3.0;
                let y = v * v * v * p0.1
                    + 3.0 * v * v * u * p1.1
                    + 3.0 * v * u * u * p2.1
                    + u * u * u * p3.1;
                (bx + x, by + y)
            };
            let steps = 18;
            for q in 0..steps {
                let (u0, u1) = (q as f32 / steps as f32, (q + 1) as f32 / steps as f32);
                // (thinner at its ends, as a pressed stroke)
                let taper = ((u0 + u1) / 2.0 * std::f32::consts::PI).sin().powf(0.6);
                f.put(Quad::segment(
                    pt_at(u0),
                    pt_at(u1),
                    (width * taper).max(1.0),
                    col,
                ));
            }
        }
        // the middle: the colour, the size round it
        let track = 92;
        let frac = {
            let lo = br::SIZE_MIN.log2();
            let hi = s.settings.max_brush_size.log2();
            ((br::slider_of(s) - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0)
        };
        for k in 0..track {
            let a0 = k as f32 * tau * 0.92 / track as f32;
            let a1 = (k + 1) as f32 * tau * 0.92 / track as f32;
            let lit = a1 <= frac * tau * 0.92 + 1e-3;
            f.put(Quad::segment(
                at_angle(c, a0, SIZE_R),
                at_angle(c, a1, SIZE_R),
                5.0,
                if lit { t.coral } else { hex(0x3A3A42) },
            ));
        }
        let kn = size_at(c, frac);
        f.put(Quad::rect(kn.0 - 5.0, kn.1 - 5.0, 10.0, 10.0, hex(0xFFFFFF)).radius(5.0));
        // (a light rim: a dark colour still shows on the dark)
        f.put(
            Quad::rect(
                c.0 - CENTRE,
                c.1 - CENTRE,
                2.0 * CENTRE,
                2.0 * CENTRE,
                s.colour,
            )
            .radius(CENTRE)
            .border(2.5, hex(0xFFFFFF)),
        );
        // what's under the pointer, or the size, in the middle
        let text = match over {
            Some(Part::Button(i)) => list[i].name().to_string(),
            Some(Part::Brush(k)) => br::name(&recent[k]),
            Some(Part::Halo) => "Colour".into(),
            _ => br::size_text(s.brush_px()),
        };
        let l = f.lay_out(&text, &Style::body(11.0, t.on_dark).weight(700), None);
        // (on the colour, in the middle: clear of the brushes round it)
        let (lx, ly) = (c.0 - l.width / 2.0, c.1 - l.height / 2.0);
        f.put(
            Quad::rect(
                lx - 6.0,
                ly - 2.0,
                l.width + 12.0,
                l.height + 4.0,
                hex(0x16161A),
            )
            .radius(6.0),
        );
        f.put_text(&l, lx, ly);
    });
    let Some(part) = picked else {
        return;
    };
    let rad = HALO_OUT;
    match part {
        Part::Brush(k) => {
            if let Some(b) = recent.get(k) {
                br::pick(s, b);
            }
            f.close();
        }
        Part::Button(i) => match list[i] {
            Spot::Colour => {
                // its pop-up beside the ring, on the side with room
                let w = crate::shell::tools::POPUP_W;
                let right = c.0 + rad + 12.0;
                let x = if right + w <= win.right() - 8.0 {
                    right
                } else {
                    c.0 - rad - 12.0 - w
                };
                f.close();
                crate::shell::tools::open_colours_at(f, s, (x, c.1));
            }
            Spot::BrushType => {
                let w = BRUSHES_W;
                let right = c.0 + rad + 12.0;
                let x = if right + w <= win.right() - 8.0 {
                    right
                } else {
                    c.0 - rad - 12.0 - w
                };
                s.panel.ring_kinds_open = false;
                f.open(BRUSHES, x, c.1 - BRUSHES_H / 2.0);
            }
            Spot::Tool(tool) => {
                crate::shell::tools::follow_tool(s);
                s.tool = tool;
                f.close();
            }
            // (the ring stays, to undo again)
            Spot::Undo => s.actions.push(Action::Undo),
            Spot::Redo => s.actions.push(Action::Redo),
            Spot::More => f.open(menu, at.0, at.1),
        },
        _ => {}
    }
    f.again_at(std::time::Instant::now());
}

const BRUSHES_W: f32 = 360.0;
const BRUSHES_H: f32 = 560.0;

/// "Brush type"'s pop-up, while it's up: the kind of brushes (‹ ›: the next kind), then
/// their names; a click paints with one and puts it away.
pub fn brushes(f: &mut Frame, s: &mut State) {
    use crate::shell::engine::brushes::{self as br, preview};
    let Some((x, y)) = f.open_at(BRUSHES) else {
        return;
    };
    let t = f.theme();
    let win = f.window();
    let h = BRUSHES_H.min(win.h - 16.0);
    let x = x.min(win.right() - BRUSHES_W - 8.0).max(win.x + 8.0);
    let y = y.min(win.bottom() - h - 8.0).max(win.y + 8.0);
    // the kinds: Favourites, Recent, My brushes, then the library's
    let mut kinds: Vec<(String, String)> = vec![
        ("favourites".into(), "Favourites".into()),
        ("recent".into(), "Recent".into()),
        ("mine".into(), "My brushes".into()),
    ];
    kinds.extend(
        br::CATEGORIES
            .iter()
            .map(|(k, n)| (k.to_string(), n.to_string())),
    );
    let mut picked = None;
    f.popup_at(
        BRUSHES,
        Rect::new(x, y, BRUSHES_W, h),
        22.0,
        14.0,
        1.0,
        |f| {
            let row = f.alloc(0.0, 32.0);
            // (it starts on the Brushes tab's kind)
            if !kinds.iter().any(|k| k.0 == s.panel.ring_kind) {
                s.panel.ring_kind = s.panel.picker.category.clone();
            }
            let at = kinds
                .iter()
                .position(|k| k.0 == s.panel.ring_kind)
                .unwrap_or(0);
            let step = |f: &mut Frame, name: &str, r: Rect, text: &str| {
                let res = f.interact(id(name), r);
                f.put(
                    Quad::rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        if res.hovered { t.line } else { t.tablist },
                    )
                    .radius(8.0),
                );
                let l = f.lay_out(text, &Style::body(15.0, t.ink).weight(700), None);
                f.put_text(
                    &l,
                    r.x + (r.w - l.width) / 2.0,
                    r.y + (r.h - l.height) / 2.0,
                );
                res.clicked
            };
            let prev = Rect::new(row.x, row.y, 32.0, 32.0);
            let next = Rect::new(row.right() - 32.0, row.y, 32.0, 32.0);
            let mut go = None;
            if step(f, &format!("{BRUSHES}/prev"), prev, "‹") {
                go = Some((at + kinds.len() - 1) % kinds.len());
            }
            if step(f, &format!("{BRUSHES}/next"), next, "›") {
                go = Some((at + 1) % kinds.len());
            }
            // the kind's name: a click lists every kind to pick one from (again: back)
            let title = Rect::new(
                prev.right() + 6.0,
                row.y,
                next.x - prev.right() - 12.0,
                32.0,
            );
            let tres = f.interact(id(&format!("{BRUSHES}/kinds")), title);
            let listing = s.panel.ring_kinds_open;
            if tres.hovered || listing {
                f.put(Quad::rect(title.x, title.y, title.w, title.h, t.tablist).radius(8.0));
            }
            let (_, l) = crate::shell::header::fit_text(
                f,
                &format!("{} ▾", kinds[at].1),
                &Style::body(14.0, t.ink).weight(700),
                title.w - 12.0,
            );
            f.put_text(
                &l,
                title.x + (title.w - l.width) / 2.0,
                row.y + (row.h - l.height) / 2.0,
            );
            if tres.hovered {
                f.tooltip(
                    id(&format!("{BRUSHES}/kinds")),
                    "Pick a kind of brushes",
                    title,
                );
            }
            if tres.clicked {
                s.panel.ring_kinds_open = !listing;
            }
            if let Some(k) = go {
                s.panel.ring_kind = kinds[k].0.clone();
                s.panel.ring_kinds_open = false;
            }
            if s.panel.ring_kinds_open {
                // every kind, with how many brushes it has; the one shown ringed
                let rest = f.remaining().h;
                let rh = 32.0;
                let content = kinds.len() as f32 * rh;
                let mut chosen = None;
                f.scroll_area(&format!("{BRUSHES}/kind-list"), rest, content, |f| {
                    let area = f.alloc(0.0, content);
                    for (i, (k, name)) in kinds.iter().enumerate() {
                        let r = Rect::new(area.x, area.y + i as f32 * rh, area.w, rh);
                        let res = f.interact(id(&format!("{BRUSHES}/kind/{k}")), r);
                        let on = i == at;
                        let (bg, fg) = if on {
                            (t.coral, t.on_coral)
                        } else if res.hovered {
                            (t.line, t.ink)
                        } else {
                            ([0.0; 4], t.ink)
                        };
                        f.put(Quad::rect(r.x, r.y + 1.0, r.w, r.h - 2.0, bg).radius(9.0));
                        let n = crate::shell::brushes_ui::in_kind(s, k).len();
                        let nl = f.lay_out(
                            &n.to_string(),
                            &Style::body(12.0, krayumi_ui::theme::alpha(fg, 0.6)).weight(600),
                            None,
                        );
                        let (_, l) = crate::shell::header::fit_text(
                            f,
                            name,
                            &Style::body(13.0, fg).weight(600),
                            r.w - 30.0 - nl.width,
                        );
                        f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                        f.put_text(
                            &nl,
                            r.right() - 10.0 - nl.width,
                            r.y + (r.h - nl.height) / 2.0,
                        );
                        if res.clicked {
                            chosen = Some(k.clone());
                        }
                    }
                });
                if let Some(k) = chosen {
                    s.panel.ring_kind = k;
                    s.panel.ring_kinds_open = false;
                }
                return;
            }
            // the brushes of that kind
            let ids = crate::shell::brushes_ui::in_kind(s, &kinds[go.unwrap_or(at)].0);
            let rest = f.remaining().h;
            if ids.is_empty() {
                let l = f.lay_out(
                    "None here yet.",
                    &Style::body(13.0, krayumi_ui::theme::alpha(t.ink, 0.55)).weight(600),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                return;
            }
            // each brush: its stroke (the library's picture) and its name
            let rh = 60.0;
            let content = ids.len() as f32 * rh;
            let mut waiting = false;
            f.scroll_area(&format!("{BRUSHES}/list"), rest, content, |f| {
                let area = f.alloc(0.0, content);
                for (i, bid) in ids.iter().enumerate() {
                    let r = Rect::new(area.x, area.y + i as f32 * rh, area.w, rh);
                    // (only what's in view asks for its picture)
                    if r.bottom() < area.y - 600.0 {
                        continue;
                    }
                    let res = f.interact(id(&format!("{BRUSHES}/b/{bid}")), r);
                    let on = bid.as_str() == s.paint_brush();
                    let (bg, fg) = if on {
                        (t.coral, t.on_coral)
                    } else if res.hovered {
                        (t.line, t.ink)
                    } else {
                        ([0.0; 4], t.ink)
                    };
                    f.put(Quad::rect(r.x, r.y + 2.0, r.w, r.h - 4.0, bg).radius(12.0));
                    let pr = Rect::new(r.x + 6.0, r.y + 6.0, 48.0, 48.0);
                    f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0, 1.0, 1.0, 1.0]).radius(10.0));
                    match preview::get(bid) {
                        Some(px) => {
                            let key = format!(
                                "brush/{bid}@{}",
                                if br::is_custom(bid) {
                                    br::mine::generation()
                                } else {
                                    0
                                }
                            );
                            f.picture_kept(&key, preview::SIDE, preview::SIDE, &px, pr.inset(2.0));
                        }
                        None => waiting = true,
                    }
                    let l = f.lay_out(
                        &br::name(bid),
                        &Style::body(14.0, fg).weight(600),
                        Some(r.w - 80.0),
                    );
                    f.put_text(&l, pr.right() + 12.0, r.y + (r.h - l.height) / 2.0);
                    if res.clicked {
                        picked = Some(bid.clone());
                    }
                }
            });
            if waiting || preview::pending() {
                // (pictures come off their thread: look again soon)
                f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(40));
            }
        },
    );
    if let Some(b) = picked {
        br::pick(s, &b);
        f.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rings_buttons_come_from_settings_with_more_always_there() {
        let mut s = State::demo();
        assert_eq!(spots(&s), SPOTS.to_vec(), "as it comes: with Brush type");
        assert!(spots(&s).contains(&Spot::BrushType));
        s.settings.ring = vec![
            "tool:Lasso".into(),
            "nonsense".into(),
            "undo".into(),
            "undo".into(),
        ];
        assert_eq!(
            spots(&s),
            [Spot::Tool(Tool::Lasso), Spot::Undo, Spot::More],
            "unknown and repeated ones left out; More… added"
        );
        s.settings.ring = all().iter().map(|x| x.key()).collect();
        let v = spots(&s);
        assert_eq!(v.len(), MAX_SPOTS);
        assert!(v.contains(&Spot::More));
        // every key reads back
        for x in all() {
            assert_eq!(Spot::from_key(&x.key()), Some(x));
        }
        // more buttons: further out, not touching
        let n = MAX_SPOTS;
        let (a, b) = (spot_at((0.0, 0.0), 0, n), spot_at((0.0, 0.0), 1, n));
        assert!(((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() >= BUTTON);
    }
}
