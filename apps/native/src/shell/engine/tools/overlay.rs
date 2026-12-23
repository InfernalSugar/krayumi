//! What the tools draw over the drawing, in screen space through the view: the
//! selection's dashed edge, a rectangle or lasso being drawn, the transform's box and
//! handles, a shape being dragged out, the text's caret, the grid and the symmetry lines;
//! the selection's right-click menu; the tools' keys; the brush (and fill) settings
//! pop-up the pill's button opens.
//!
//! It only reads and changes [`State`] and pushes [`Action::Other`]s for the engine
//! ([`super::apply`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::super::line_fix::{self, Fix, Width};
use super::{RESELECT, ROTATE_ARM, shape_points, text};
use crate::shell::kit::POPOVER_RADIUS as ROUND;
use crate::state::{Action, State, Tool};

// (the theme's colours: light or dark, as Settings says)
fn label() -> [f32; 4] {
    krayumi_ui::theme::current().label
}
fn paper() -> [f32; 4] {
    krayumi_ui::theme::current().paper
}
fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}

thread_local! {
    /// The symmetry axis's angle as it's being typed.
    static AXIS_TYPED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// An angle as the field shows it: whole degrees bare, else to a tenth ("-26", "12.5").
fn trim_angle(a: f32) -> String {
    let r = (a * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-4 {
        format!("{}", r.round() as i32)
    } else {
        format!("{r:.1}")
    }
}

/// An angle typed ("-26", "12.5°", " 90 "), turned into −180° to 180° (400 is 40); none if it
/// isn't a number.
pub(crate) fn typed_angle(text: &str) -> Option<f32> {
    let a = text
        .trim()
        .trim_end_matches('°')
        .trim()
        .replace('−', "-")
        .parse::<f32>()
        .ok()
        .filter(|a| a.is_finite())?;
    let a = (a + 180.0).rem_euclid(360.0) - 180.0;
    Some((a * 10.0).round() / 10.0)
}

pub const SELECTION_MENU: &str = "canvas/selection";
pub const SETTINGS: &str = "canvas/brush-settings";
/// The Transform pop-up's tab picked, and its tabs.
const XF_TAB: &str = "canvas/settings/xf-tab";
const XF_TABS: [(&str, &str); 2] = [
    ("M4 4h16v16H4z M4 12h8v8", "Size"),
    (
        "M3 7c5-3 13 3 18 0 M3 12c5-3 13 3 18 0 M3 17c5-3 13 3 18 0",
        "Warp",
    ),
];

/// The gradient's shapes as icon tiles (in `Shape::ALL`'s order).
const GRADIENT_TILES: [(&str, &str); 5] = [
    ("M4 12h14 M14 8l4 4-4 4", "Linear"),
    (
        "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16z M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
        "Radial",
    ),
    ("M12 4v16 M4 12h4 M16 12h4", "Reflected"),
    ("M12 3l9 9-9 9-9-9z", "Diamond"),
    ("M12 12l7-7 M12 12h8 M12 4a8 8 0 1 0 8 8", "Angle"),
];

/// Liquify's modes' icons (in `LIQUIFY_MODES`' order).
const LIQUIFY_ICONS: [&str; 8] = [
    "M4 12h12 M12 8l4 4-4 4",
    "M12 4a8 8 0 1 0 8 8 M20 4v4h-4",
    "M12 4a8 8 0 1 1-8 8 M4 4v4h4",
    "M4 4l6 6 M20 4l-6 6 M4 20l6-6 M20 20l-6-6",
    "M10 10L4 4 M14 10l6-6 M10 14l-6 6 M14 14l6 6",
    "M12 3l3 6 6 3-6 3-3 6-3-6-6-3 6-3z",
    "M4 20L20 4 M8 20l12-12",
    "M5 12a7 7 0 1 0 14 0 M5 12V7 M5 12h5",
];

/// The Text settings' tab picked (kept between openings), and the tabs.
const TEXT_TAB: &str = "canvas/settings/text-tab";
const TEXT_TABS: [(&str, &str); 4] = [
    ("M5 5h14 M12 5v14 M9 19h6", "Type"),
    ("M4 5h16 M4 10h11 M4 15h16 M4 20h9", "Layout"),
    ("M3 16c4-9 14-9 18 0", "Shape"),
    ("M6 4h12v16l-6-4-6 4z", "Styles"),
];

/// Clone, Spot heal and Patch's icons.
const CLONE_ICONS: [&str; 3] = [
    "M8 3h13v13H8z M4 8v13h13",
    "M12 4v3 M12 17v3 M4 12h3 M17 12h3 M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
    "M4 4h9v9H4z M11 11h9v9h-9z",
];

/// The Fill settings' tab picked (kept between openings), and the tabs.
const FILL_TAB: &str = "canvas/settings/fill-tab";
const FILL_TABS: [(&str, &str); 2] = [
    (
        "M5 11l6-6 7 7-6 6z M20 16c0 2 1 3 1 4a1 1 0 0 1-2 0c0-1 1-2 1-4z",
        "Fill",
    ),
    (
        "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
        "Flats",
    ),
];

/// A quiet line of words in a pop-up, `w` wide.
fn kit_note(f: &mut Frame, text: &str, w: f32) {
    let l = f.lay_out(text, &Style::body(13.0, subtle()), Some(w));
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
}

/// The Guides pop-up's tab picked (kept between openings).
pub const GUIDES_TAB: &str = "canvas/guides/tab";
/// The Guides pop-up's tabs: an icon (24 × 24) and a name each.
const GUIDE_TABS: [(&str, &str); 6] = [
    ("M3 3h18v18H3z M3 9h18 M3 15h18 M9 3v18 M15 3v18", "Grid"),
    (
        "M2 12h20 M12 12 3 3 M12 12 3 21 M12 12l9-9 M12 12l9 9",
        "Perspective",
    ),
    ("M12 2v20 M8 6l-5 6 5 6 M16 6l5 6-5 6", "Symmetry"),
    (
        "M3 3h18v18H3z M9 3v18 M15 3v18 M3 9h18 M3 15h18",
        "Composition",
    ),
    (
        "M12 6c5 0 9 2.7 9 6s-4 6-9 6-9-2.7-9-6 4-6 9-6z M2 22 22 2",
        "Assist",
    ),
    (
        "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M12 1v3 M12 20v3 M1 12h3 M20 12h3 M4 4l2 2 M18 18l2 2 M4 20l2-2 M18 6l2-2",
        "Light",
    ),
];

const DARK: [f32; 4] = [0.09, 0.09, 0.1, 0.9];
const LIGHT: [f32; 4] = [1.0, 1.0, 1.0, 0.95];
const ACCENT: [f32; 4] = hex(0x3D6BFF);
const GUIDE: [f32; 4] = [0.24, 0.42, 1.0, 0.35];
const SYM_LINE: [f32; 4] = [0.91, 0.29, 0.18, 0.7];
/// A dash's length (screen pixels).
const DASH: f32 = 5.0;

/// The interface's own memory between passes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Memo {
    /// the lasso: when its last click was (ms, a double-click closes it), Alt as it began
    pub lasso_click: u32,
    pub lasso_alt: bool,
    /// the settings pop-up was open in the last pass (a click on the pill then closes it)
    settings_was_open: bool,
    /// the settings pop-up is the Fill's
    fill_settings: bool,
    /// the settings pop-up is the selection tools'
    select_settings: bool,
    /// the settings pop-up is the Transform tool's
    transform_settings: bool,
    /// the settings pop-up is Liquify's
    liquify_settings: bool,
    /// the settings pop-up is the guides'
    guides_settings: bool,
    /// the point-by-point lasso's op (as the press that started it had it)
    pub poly_op: u8,
    /// a transform was asked for since the Transform tool was picked
    pub(crate) transform_asked: bool,
    /// the rest of a press of Ctrl+Shift+V (the toolkit's Ctrl keys don't tell Shift)
    paste_in_place: bool,
    /// the layer picked as of the last pass (another picked: its tone, if it has one, is
    /// painted with; `colour::tone_follow`)
    pub tone_layer: u32,
    /// the settings pop-up asked for after this pass had looked (a menu item run from Quick
    /// find): opened in the next
    pub settings_late: Option<String>,
}

/// The actions the settings pop-up opens for ([`settings`]).
pub fn opens_settings(n: &str) -> bool {
    [
        "Selection settings",
        "Guides settings",
        "Transform settings",
        "Smudge settings",
        "Clone settings",
        "Gradient settings",
        "Pen tool settings",
        "Lasso fill settings",
        "Vector select settings",
        "Text settings",
        "Liquify settings",
        "Brush settings",
        "Fill settings",
    ]
    .contains(&n)
        || n.ends_with(": Tool settings…")
}

/// Lines and dots in screen space, kept inside the card.
struct Pen<'a, 'f> {
    f: &'a mut Frame<'f>,
    clip: [f32; 4],
}

impl Pen<'_, '_> {
    fn inside(&self, x: f32, y: f32, pad: f32) -> bool {
        x >= self.clip[0] - pad
            && y >= self.clip[1] - pad
            && x <= self.clip[2] + pad
            && y <= self.clip[3] + pad
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
        if self.inside(x, y, w.max(h)) {
            self.f.put(Quad::rect(x, y, w, h, c).clip(self.clip));
        }
    }

    /// A line `width` wide; dashed dark and light when `dashed` (the dash pattern carries on
    /// from `phase`, returned).
    fn line(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        width: f32,
        c: [f32; 4],
        dashed: bool,
        mut phase: f32,
    ) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-3 {
            return phase;
        }
        let colour = |phase: f32| {
            if !dashed || (phase / DASH) as i64 % 2 == 0 {
                c
            } else {
                LIGHT
            }
        };
        let hw = width / 2.0;
        // straight across or down: a rectangle per dash
        if dx.abs() < 0.01 || dy.abs() < 0.01 {
            let mut t = 0.0;
            while t < len {
                let run = if dashed {
                    (DASH - phase % DASH).min(len - t)
                } else {
                    len - t
                };
                let (x0, y0) = (a.0 + dx * t / len, a.1 + dy * t / len);
                let (x1, y1) = (a.0 + dx * (t + run) / len, a.1 + dy * (t + run) / len);
                self.rect(
                    x0.min(x1) - hw,
                    y0.min(y1) - hw,
                    (x1 - x0).abs() + width,
                    (y1 - y0).abs() + width,
                    colour(phase),
                );
                t += run;
                phase += run;
            }
            return phase;
        }
        // solid at an angle: one line quad, cut to what shows
        if !dashed {
            if let Some((p, q)) = clip_segment(a, b, self.clip, width) {
                self.f.put(Quad::segment(p, q, width, c).clip(self.clip));
            }
            return phase + len;
        }
        // dashed at an angle: dots, a pixel and a half apart (only along what shows)
        let Some((p, q)) = clip_segment(a, b, self.clip, width) else {
            return phase + len;
        };
        let skipped = (p.0 - a.0).hypot(p.1 - a.1);
        let rest = len - skipped - (b.0 - q.0).hypot(b.1 - q.1);
        let (a, len, phase) = (p, rest.max(0.0), phase + skipped);
        if len < 1e-3 {
            return phase + (b.0 - a.0).hypot(b.1 - a.1);
        }
        let step = 1.5f32.min(width.max(1.0));
        let n = (len / step).ceil() as usize;
        for i in 0..=n {
            let t = (i as f32 * step).min(len);
            let (x, y) = (a.0 + dx * t / len, a.1 + dy * t / len);
            if self.inside(x, y, width) {
                let col = colour(phase + t);
                self.f
                    .put(Quad::rect(x - hw, y - hw, width, width, col).clip(self.clip));
            }
        }
        phase + len
    }

    /// A closed or open path, dashed.
    fn path(&mut self, pts: &[(f32, f32)], closed: bool, width: f32, c: [f32; 4], dashed: bool) {
        self.path_from(pts, closed, width, c, dashed, 0.0);
    }

    /// As [`Pen::path`], its dashes starting `phase` along (marching ants).
    fn path_from(
        &mut self,
        pts: &[(f32, f32)],
        closed: bool,
        width: f32,
        c: [f32; 4],
        dashed: bool,
        phase: f32,
    ) {
        let mut phase = phase;
        for w in pts.windows(2) {
            phase = self.line(w[0], w[1], width, c, dashed, phase);
        }
        if closed && pts.len() > 2 {
            self.line(pts[pts.len() - 1], pts[0], width, c, dashed, phase);
        }
    }

    fn handle(&mut self, p: (f32, f32), round: bool) {
        let s = 10.0;
        let q = Quad::rect(p.0 - s / 2.0, p.1 - s / 2.0, s, s, LIGHT)
            .radius(if round { s / 2.0 } else { 2.0 })
            .border(1.5, ACCENT);
        self.f.put(q.clip(self.clip));
    }
}

/// A light source's handle at `c` (screen px): a sun in its colour, its rays, an ink ring
/// round it (two, picked); faded while it's switched off.
fn sun(pen: &mut Pen, c: (f32, f32), lamp: &super::guides::Lamp, picked: bool) {
    let rgb = crate::shell::engine::light_guide::rgb(&lamp.colour);
    let a = if lamp.off { 0.4 } else { 1.0 };
    let col = [rgb[0], rgb[1], rgb[2], a];
    let ink = [0.09, 0.09, 0.1, a];
    // rays (sunlight: longer)
    let long = if lamp.sun { 15.0 } else { 12.0 };
    for k in 0..8 {
        let t = k as f32 * std::f32::consts::FRAC_PI_4;
        let (dx, dy) = (t.cos(), t.sin());
        let a0 = (c.0 + dx * 9.0, c.1 + dy * 9.0);
        let a1 = (c.0 + dx * long, c.1 + dy * long);
        pen.f.put(Quad::segment(a0, a1, 3.5, ink).clip(pen.clip));
        pen.f.put(Quad::segment(a0, a1, 1.8, col).clip(pen.clip));
    }
    let r = 7.0;
    pen.f.put(
        Quad::rect(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r, col)
            .radius(r)
            .border(1.5, ink)
            .clip(pen.clip),
    );
    if picked {
        let r = long + 5.0;
        pen.f.put(
            Quad::rect(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r, [0.0; 4])
                .radius(r)
                .border(2.0, ACCENT)
                .clip(pen.clip),
        );
    }
}

/// When the marching ants started marching.
fn ants_clock() -> std::time::Instant {
    static AT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *AT.get_or_init(std::time::Instant::now)
}

/// The rows (a screen pixel tall) inside an odd number of `loops` (even-odd: inside the
/// document's outline, outside the selection's), as spans (x0, y, x1), inside `clip`.
fn outside_spans(loops: &[Vec<(f32, f32)>], clip: [f32; 4]) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    let (mut ylo, mut yhi) = (f32::INFINITY, f32::NEG_INFINITY);
    for l in loops {
        for p in l {
            ylo = ylo.min(p.1);
            yhi = yhi.max(p.1);
        }
    }
    let y0 = ylo.max(clip[1]).floor() as i32;
    let y1 = yhi.min(clip[3]).ceil() as i32;
    let mut xs: Vec<f32> = Vec::new();
    for y in y0..y1 {
        let yc = y as f32 + 0.5;
        xs.clear();
        for l in loops {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                if (a.1 <= yc) != (b.1 <= yc) {
                    xs.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks(2) {
            if let [a, b] = pair {
                let (a, b) = (a.max(clip[0]), b.min(clip[2]));
                if b > a {
                    out.push((a, y as f32, b));
                }
            }
        }
    }
    out
}

/// The part of segment ab inside `clip` (x0, y0, x1, y1, grown by `pad`), if any
/// (Liang–Barsky).
fn clip_segment(
    a: (f32, f32),
    b: (f32, f32),
    clip: [f32; 4],
    pad: f32,
) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a.0 - (clip[0] - pad)),
        (dx, clip[2] + pad - a.0),
        (-dy, a.1 - (clip[1] - pad)),
        (dy, clip[3] + pad - a.1),
    ] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            t0 = t0.max(r);
        } else {
            t1 = t1.min(r);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((
        (a.0 + dx * t0, a.1 + dy * t0),
        (a.0 + dx * t1, a.1 + dy * t1),
    ))
}

/// Whether document point `p` is inside the outline's loops (even-odd).
fn in_outline(loops: &[Vec<(f32, f32)>], p: (f32, f32)) -> bool {
    let mut inside = false;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.1 <= p.1) != (b.1 <= p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                inside = !inside;
            }
        }
    }
    inside
}

/// Everything the tools show over the drawing, and their menu, keys and pop-up. `card` is
/// the canvas card (the view's rectangle is inside it, 12 px in).
pub fn draw(f: &mut Frame, card: Rect, s: &mut State) {
    let inner = card.inset(12.0);
    let v = s.view;
    let to = |p: (f32, f32)| v.to_screen(inner, p.0, p.1);
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let z = v.zoom;
    {
        let mut pen = Pen { f, clip };
        // the guides: the grid, perspective's rays, the ruler, symmetry's axes, the
        // composition overlay; their points when they can be moved
        {
            use super::guides as gd;
            let g = &s.tooling.guides;
            let (w, h) = (v.doc_w as f32, v.doc_h as f32);
            // (their colours: Settings')
            let rgb = |c: &str, usual: [f32; 4]| -> [f32; 4] {
                let n = crate::settings::Onion::rgb(c, u32::MAX);
                if n == u32::MAX {
                    return usual;
                }
                let k = |sh: u32| ((n >> sh) & 255) as f32 / 255.0;
                [k(16), k(8), k(0), usual[3]]
            };
            let grid_c = rgb(&s.settings.grid_colour, GUIDE);
            let guide_c = rgb(&s.settings.guide_colour, SYM_LINE);
            let seg = |pen: &mut Pen, l: [f32; 4], width: f32, col: [f32; 4]| {
                pen.line(to((l[0], l[1])), to((l[2], l[3])), width, col, false, 0.0);
            };
            if g.grid.on {
                // (its own colour, strength and thickness, when it has them)
                let c = g
                    .grid
                    .colour
                    .as_deref()
                    .map_or(grid_c, |hex| rgb(hex, grid_c));
                let c = [c[0], c[1], c[2], c[3] * g.grid.opacity];
                for l in gd::grid_lines(g, w, h) {
                    seg(&mut pen, l, g.grid.thickness, c);
                }
            }
            let faint = [guide_c[0], guide_c[1], guide_c[2], 0.22];
            for vp in g.perspective.vps.iter().take(g.perspective.points as usize) {
                for l in gd::perspective_rays(*vp, w, h, 28) {
                    seg(&mut pen, l, 1.0, faint);
                }
            }
            if g.ruler.on {
                seg(
                    &mut pen,
                    [g.ruler.a[0], g.ruler.a[1], g.ruler.b[0], g.ruler.b[1]],
                    2.0,
                    guide_c,
                );
            }
            for l in gd::symmetry_axes(g, w, h) {
                seg(&mut pen, l, 1.5, guide_c);
            }
            // the assistants
            for a in &g.assistants {
                for line in super::assistants::lines(a, w, h) {
                    for pair in line.windows(2) {
                        seg(
                            &mut pen,
                            [pair[0][0], pair[0][1], pair[1][0], pair[1][1]],
                            1.0,
                            faint,
                        );
                    }
                }
            }
            // a guide of one's own: its colour, solid and dashed
            if gd::composition_on(g)
                && let Some((c, solid, dashed)) = gd::custom_lines(&g.composition, w, h)
            {
                for (lines, d) in [(solid, false), (dashed, true)] {
                    for line in lines {
                        let pts: Vec<(f32, f32)> = line.iter().map(|p| to((p[0], p[1]))).collect();
                        pen.path(&pts, false, 1.2, c, d);
                    }
                }
            } else if gd::composition_on(g) {
                for line in gd::composition_lines(&g.composition, w, h) {
                    let pts: Vec<(f32, f32)> = line.iter().map(|p| to((p[0], p[1]))).collect();
                    pen.path(
                        &pts,
                        false,
                        1.2,
                        [guide_c[0], guide_c[1], guide_c[2], 0.5],
                        false,
                    );
                }
            }
            // Move guides: their points, as handles (one off the canvas pinned to its edge)
            // (the ruler's ends always, to drag; the rest with Move guides)
            for (k, p) in super::guide_handles(g, z) {
                // a light: a small sun in its colour (the one picked ringed)
                if let super::GuideHandle::Lamp(i) = k {
                    let Some(lamp) = g.lighting.lamps.get(i) else {
                        continue;
                    };
                    // (the one that lights the drawing ringed while the card's open)
                    let picked = s.light_guide.is_some() && i == 0;
                    let p = super::lamp_pin(p, w, h, z);
                    sun(&mut pen, to((p[0], p[1])), lamp, picked);
                    continue;
                }
                let ruler = matches!(k, super::GuideHandle::RulerA | super::GuideHandle::RulerB);
                if s.tooling.move_guides || ruler {
                    let p = gd::edge_pin(p, w, h, 12.0).map_or(p, |(at, _)| at);
                    pen.handle(to((p[0], p[1])), true);
                }
            }
        }
        // the selection's edge (not while it's being transformed: the box shows then): the
        // area outside it shaded as Settings says, its dashes marching
        if s.tooling.transform.is_none() && !s.tooling.outline.is_empty() {
            let loops: Vec<Vec<(f32, f32)>> = s
                .tooling
                .outline
                .iter()
                .map(|l| l.iter().map(|p| to(*p)).collect())
                .collect();
            let k = s.settings.selection_tint;
            if k > 0.0 {
                let (w, h) = (v.doc_w as f32, v.doc_h as f32);
                let doc = vec![to((0.0, 0.0)), to((w, 0.0)), to((w, h)), to((0.0, h))];
                let mut all = loops.clone();
                all.push(doc);
                for (x0, y, x1) in outside_spans(&all, clip) {
                    pen.f.put(
                        Quad::rect(
                            x0,
                            y,
                            x1 - x0,
                            1.0,
                            [22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0, k],
                        )
                        .clip(clip),
                    );
                }
            }
            let phase = if s.settings.marching_ants {
                // (a pixel along every 140 ms, as the current app's ants)
                let now = std::time::Instant::now();
                pen.f.again_at(now + std::time::Duration::from_millis(140));
                (ants_clock().elapsed().as_millis() / 140 % (2.0 * DASH) as u128) as f32
            } else {
                0.0
            };
            for pts in &loops {
                pen.path_from(pts, true, 1.5, DARK, true, -phase + 2.0 * DASH);
            }
        }
        // a rectangle or a lasso being drawn
        if let Some([x0, y0, x1, y1]) = s.tooling.marquee {
            let pts = [to((x0, y0)), to((x1, y0)), to((x1, y1)), to((x0, y1))];
            pen.path(&pts, true, 1.5, DARK, true);
        }
        if s.tooling.lasso.len() > 1 {
            let pts: Vec<(f32, f32)> = s.tooling.lasso.iter().map(|p| to(*p)).collect();
            pen.path(&pts, false, 1.5, DARK, true);
        }
        // Vector select: the box being dragged out; the picked strokes' paths, their box
        // with its corners and turn handle, the one stroke's points
        if let Some([x0, y0, x1, y1]) = s.tooling.line_marquee {
            let pts = [to((x0, y0)), to((x1, y0)), to((x1, y1)), to((x0, y1))];
            pen.path(&pts, true, 1.5, DARK, true);
        }
        // Edit Shape: the last snapped shape's handles (a curve's: each control joined to its
        // anchor, the controls smaller)
        if let Some(crate::shell::engine::quickshape::EditShape::Curve { .. }) =
            &s.tooling.shape_now
        {
            let h = &s.tooling.shape_handles;
            for (i, q) in h.iter().enumerate() {
                if i % 3 != 0 {
                    let a = if i % 3 == 1 { i - 1 } else { i + 1 };
                    if let Some(anchor) = h.get(a) {
                        pen.line(to(*anchor), to(*q), 1.0, DARK, true, 0.0);
                    }
                }
            }
            for (i, q) in h.iter().enumerate() {
                pen.handle(to(*q), i % 3 == 0);
            }
        } else {
            for q in &s.tooling.shape_handles {
                pen.handle(to(*q), true);
            }
        }
        // speed or focus lines (the active layer's): the empty middle's edge, or the
        // direction's arrow, and their handles
        if let Some(set) = &s.tooling.lines {
            use crate::shell::engine::fill as fl;
            let (w, h) = (v.doc_w as f32, v.doc_h as f32);
            let l = set.lines.checked();
            if set.kind == fl::FOCUS {
                let (ex, ey) = l.axes();
                let pts: Vec<(f32, f32)> = (0..64)
                    .map(|i| {
                        let t = i as f32 / 64.0 * std::f32::consts::TAU;
                        let (a, b) = (t.cos() * l.rx, t.sin() * l.ry);
                        to((
                            l.centre[0] + ex[0] * a + ey[0] * b,
                            l.centre[1] + ex[1] * a + ey[1] * b,
                        ))
                    })
                    .collect();
                pen.path(&pts, true, 1.5, DARK, true);
            }
            let hs = fl::handles(set, w, h, fl::arm(w, h, z));
            for (k, q) in &hs {
                if *k == fl::Handle::Angle {
                    pen.line(
                        to((w / 2.0, h / 2.0)),
                        to((q[0], q[1])),
                        1.5,
                        DARK,
                        true,
                        0.0,
                    );
                }
                pen.handle(to((q[0], q[1])), *k != fl::Handle::Centre);
            }
        }
        // Shift held: the straight line a click draws from the last stroke's end
        if let Some([x0, y0, x1, y1]) = s.tooling.line_hover {
            pen.line(to((x0, y0)), to((x1, y1)), 1.5, DARK, true, 0.0);
        }
        // Snap to ink: where the stroke joins the ink
        if let Some(p) = s.tooling.ink_mark {
            let (x, y) = to(p);
            let r = 5.0;
            if pen.inside(x, y, r) {
                pen.f.put(
                    Quad::rect(x - r, y - r, 2.0 * r, 2.0 * r, [0.0; 4])
                        .radius(r)
                        .border(2.0, ACCENT)
                        .clip(clip),
                );
            }
        }
        // a stamp being dragged out: its box (sized and turned by the drag), the way it faces
        for &[x, y, r, a] in &s.tooling.stamp_view {
            let (c, sn) = (a.to_radians().cos(), a.to_radians().sin());
            let corner = |u: f32, v: f32| to((x + (u * c - v * sn) * r, y + (u * sn + v * c) * r));
            let pts = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            pen.path(&pts, true, 1.5, ACCENT, true);
            pen.line(to((x, y)), corner(0.0, -1.0), 1.0, ACCENT, false, 0.0);
        }
        if let Some(v) = &s.tooling.line_view {
            for p in &v.paths {
                let pts: Vec<(f32, f32)> = p.iter().map(|q| to(*q)).collect();
                pen.path(&pts, false, 1.5, ACCENT, false);
            }
            if let Some(b) = v.b {
                let h = super::lines_tool::transform_handles(b, z);
                let corners: Vec<(f32, f32)> = h[..4].iter().map(|q| to(*q)).collect();
                pen.path(&corners, true, 1.0, ACCENT, true);
                let top = to(((h[0].0 + h[1].0) / 2.0, h[0].1));
                pen.line(top, to(h[4]), 1.0, ACCENT, false, 0.0);
                for q in &corners {
                    pen.handle(*q, false);
                }
                pen.handle(to(h[4]), true);
            }
            for q in &v.points {
                pen.handle(to(*q), true);
            }
        }
        // the transform's box, its handles and the turning handle
        // a distort: its quad and its four corners; a warp: its grid's lines (as the current
        // app's `meshLines`) and its 16 points
        if let Some(b) = s.tooling.transform
            && b.shape != crate::shell::view::MoveShape::Plain
        {
            use crate::shell::view::MoveShape;
            match b.shape {
                MoveShape::Distort(q) => {
                    let c: Vec<(f32, f32)> = q.iter().map(|p| to(*p)).collect();
                    pen.path(&c, true, 1.5, ACCENT, false);
                    for p in c {
                        pen.handle(p, false);
                    }
                }
                MoveShape::Warp(g) => {
                    use super::geom::patch_point;
                    for k in [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0] {
                        let row: Vec<(f32, f32)> = (0..=24)
                            .map(|i| to(patch_point(&g, i as f32 / 24.0, k)))
                            .collect();
                        let col: Vec<(f32, f32)> = (0..=24)
                            .map(|i| to(patch_point(&g, k, i as f32 / 24.0)))
                            .collect();
                        pen.path(&row, false, 1.2, ACCENT, false);
                        pen.path(&col, false, 1.2, ACCENT, false);
                    }
                    for p in g {
                        pen.handle(to(p), false);
                    }
                }
                // a mesh, puppet or perspective warp: its own points (`warp_marks`)
                MoveShape::Grid(_) => {
                    if let Some(w) = &s.tooling.warp {
                        warp_marks(&mut pen, &to, w, z);
                    }
                }
                MoveShape::Plain => {}
            }
        } else if let Some(b) = s.tooling.transform {
            let c: Vec<(f32, f32)> = b.corners().iter().map(|p| to(*p)).collect();
            pen.path(&c, true, 1.5, ACCENT, false);
            let top = to(b.point(0, -1));
            let knob = to(b.rotate_handle(ROTATE_ARM / z.max(1e-3)));
            pen.line(top, knob, 1.5, ACCENT, false, 0.0);
            for (u, vv) in [
                (-1, -1),
                (1, -1),
                (1, 1),
                (-1, 1),
                (0, -1),
                (1, 0),
                (0, 1),
                (-1, 0),
            ] {
                pen.handle(to(b.point(u, vv)), false);
            }
            pen.handle(knob, true);
        }
        // a measured line and what it reads
        if s.tool == Tool::Measure
            && let Some(m) = s.tooling.measure
        {
            let (a, b) = (to(m[0]), to(m[1]));
            pen.line(a, b, 2.0, ACCENT, false, 0.0);
            pen.handle(a, false);
            pen.handle(b, false);
            let text = super::measure_text(m);
            let l = pen
                .f
                .lay_out(&text, &Style::body(13.0, paper()).weight(700), None);
            let (x, y) = (b.0 + 12.0, b.1 + 10.0);
            pen.f.put(
                Quad::rect(x - 6.0, y - 4.0, l.width + 12.0, l.height + 8.0, label()).radius(8.0),
            );
            pen.f.put_text(&l, x, y);
        }
        // the Pen's path: the curve, its points, and the handles pulled out of them
        if !s.tooling.pen.anchors.is_empty() {
            let path = &s.tooling.pen;
            let pts: Vec<(f32, f32)> = super::pen::sample_path(path, 3.0 / z.max(1e-3))
                .iter()
                .map(|p| to(*p))
                .collect();
            pen.path(&pts, false, 1.5, ACCENT, false);
            for a in &path.anchors {
                for h in [a.hin, a.hout] {
                    if h != a.p {
                        pen.line(to(a.p), to(h), 1.0, ACCENT, false, 0.0);
                        pen.handle(to(h), true);
                    }
                }
                pen.handle(to(a.p), false);
            }
        }
        // the clone's source: a ring with a cross
        if s.tool == Tool::Clone
            && let Some(src) = s.tooling.clone_from
        {
            let c = to(src);
            let ring: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    let a = i as f32 / 32.0 * std::f32::consts::TAU;
                    (c.0 + 9.0 * a.cos(), c.1 + 9.0 * a.sin())
                })
                .collect();
            pen.path(&ring, true, 1.5, ACCENT, false);
            pen.line(
                (c.0 - 13.0, c.1),
                (c.0 + 13.0, c.1),
                1.5,
                ACCENT,
                false,
                0.0,
            );
            pen.line(
                (c.0, c.1 - 13.0),
                (c.0, c.1 + 13.0),
                1.5,
                ACCENT,
                false,
                0.0,
            );
        }
        // Spot heal: what the stroke covers, see-through; Patch: the selection's edge where
        // it's been dragged to (what will fill it)
        match &s.tooling.heal_drag {
            Some(crate::shell::engine::heal::Drag::Spot(pts, size)) => {
                let line: Vec<(f32, f32)> = pts.iter().map(|p| to((p[0], p[1]))).collect();
                let wide = (size * v.zoom).max(2.0);
                let tint = [ACCENT[0], ACCENT[1], ACCENT[2], 0.35];
                if line.len() == 1 {
                    // (a dab: a ring as wide as its radius is a disc)
                    let c = line[0];
                    let ring: Vec<(f32, f32)> = (0..24)
                        .map(|i| {
                            let a = i as f32 / 24.0 * std::f32::consts::TAU;
                            (c.0 + wide / 4.0 * a.cos(), c.1 + wide / 4.0 * a.sin())
                        })
                        .collect();
                    pen.path(&ring, true, wide / 2.0, tint, false);
                } else {
                    pen.path(&line, false, wide, tint, false);
                }
            }
            Some(crate::shell::engine::heal::Drag::Patch(from, now)) => {
                let (dx, dy) = (now[0] - from[0], now[1] - from[1]);
                for l in &s.tooling.outline {
                    let moved: Vec<(f32, f32)> =
                        l.iter().map(|p| to((p.0 + dx, p.1 + dy))).collect();
                    pen.path(&moved, true, 1.5, ACCENT, false);
                }
                pen.line(
                    to((from[0], from[1])),
                    to((now[0], now[1])),
                    1.5,
                    ACCENT,
                    true,
                    0.0,
                );
            }
            None => {}
        }
        // Liquify's reach round the pointer
        if s.tool == Tool::Liquify {
            // (dragging: where the drag is; else the pointer)
            let p = match s.tooling.liquify_at {
                Some(d) => {
                    let (x, y) = to(d);
                    krayumi_ui::ui::Pointer {
                        x,
                        y,
                        ..pen.f.pointer()
                    }
                }
                None => pen.f.pointer(),
            };
            if card.contains(p.x, p.y) {
                let r = s.tooling.liquify_size * z;
                let ring: Vec<(f32, f32)> = (0..64)
                    .map(|i| {
                        let a = i as f32 / 64.0 * std::f32::consts::TAU;
                        (p.x + r * a.cos(), p.y + r * a.sin())
                    })
                    .collect();
                pen.path(&ring, true, 1.5, ACCENT, false);
            }
        }
        // a shape being dragged out: its line, as wide as the brush
        if let Some([a, b]) = s.tooling.shape {
            let pts: Vec<(f32, f32)> =
                shape_points(s.tooling.shape_kind, a, b, s.tooling.shape_sides)
                    .iter()
                    .step_by(4)
                    .map(|p| to(*p))
                    .collect();
            let width = (s.brush_px() * z).clamp(1.5, 200.0);
            let mut col = s.colour;
            col[3] = 0.6;
            pen.path(&pts, false, width, col, false);
        }
        // the text: its box (turned) and the caret
        if let Some(t) = &s.tooling.text {
            let sp = &t.spec;
            let (cx, cy) = (sp.x + t.size.0 / 2.0, sp.y + t.size.1 / 2.0);
            let a = sp.rotate.to_radians();
            // a point of the upright box on the canvas
            let place = |x: f32, y: f32| {
                let (dx, dy) = (sp.x + x - cx, sp.y + y - cy);
                to((
                    cx + dx * a.cos() - dy * a.sin(),
                    cy + dx * a.sin() + dy * a.cos(),
                ))
            };
            let (x, top, h) = t.caret;
            pen.line(
                place(x, top),
                place(x, top + h),
                2.0,
                hex(0xE8492F),
                false,
                0.0,
            );
            let pts: Vec<(f32, f32)> = t.corners.iter().map(|p| to(*p)).collect();
            pen.path(&pts, true, 1.0, ACCENT, true);
        }
    }

    // the Shape tool's kind, in a chip at the card's foot
    if s.tool == Tool::Shape {
        let text = format!("Shape: {} · click to change", s.tooling.shape_kind.name());
        let l = f.lay_out(&text, &Style::body(13.0, label()).weight(600), None);
        let (w, h) = (l.width + 28.0, l.height + 16.0);
        let ui = crate::shell::canvas::labels_room(card);
        let (x, y) = (ui.x + 16.0, ui.bottom() - 14.0 - h);
        // (a click: the next kind)
        // (the chip and its pills are the interface's, not the canvas's: s.canvas_ui)
        s.canvas_ui.push(Rect::new(x, y, w, h));
        let res = f.interact(
            krayumi_ui::ui::id("canvas/shape-kind"),
            Rect::new(x, y, w, h),
        );
        crate::shell::kit::glass(f, Rect::new(x, y, w, h), h / 2.0);
        if res.hovered {
            f.put(Quad::rect(x, y, w, h, alpha(label(), 0.12)).radius(h / 2.0));
        }
        f.put_text(&l, x + 14.0, y + 8.0);
        if res.clicked {
            s.actions.push(Action::Other("Shape: next".into()));
        }
        // whether it makes shape layers (kept editable) or paints
        let text = if s.tooling.shape_layer {
            "Shape layer: on"
        } else {
            "Shape layer: off"
        };
        let pw = crate::shell::kit::pill_width(f, text);
        s.canvas_ui
            .push(Rect::new(x + w + 8.0, y - 4.0, pw, h + 8.0));
        if crate::shell::kit::pill(
            f,
            "canvas/shape-layer",
            Rect::new(x + w + 8.0, y - 4.0, pw, h + 8.0),
            text,
            if s.tooling.shape_layer {
                Kind::Primary
            } else {
                Kind::Secondary
            },
            true,
        ) {
            s.actions.push(Action::Other("Shape: layer".into()));
        }
        // a polygon's sides: fewer, how many, more
        if s.tooling.shape_kind == super::ShapeKind::Polygon {
            let mut x = x + w + 8.0 + pw + 8.0;
            let ry = y - 4.0;
            let rh = h + 8.0;
            for (id, sym, act) in [
                ("canvas/shape-fewer", "−", "Shape: fewer sides"),
                ("", "", ""),
                ("canvas/shape-more", "+", "Shape: more sides"),
            ] {
                if id.is_empty() {
                    let text = format!("{} sides", s.tooling.shape_sides);
                    let l = f.lay_out(&text, &Style::body(13.0, label()).weight(600), None);
                    let lw = l.width + 24.0;
                    crate::shell::kit::glass(f, Rect::new(x, y, lw, h), h / 2.0);
                    f.put_text(&l, x + 12.0, y + 8.0);
                    x += lw + 8.0;
                    continue;
                }
                let bw = crate::shell::kit::pill_width(f, sym).max(rh);
                s.canvas_ui.push(Rect::new(x, ry, bw, rh));
                if crate::shell::kit::pill(
                    f,
                    id,
                    Rect::new(x, ry, bw, rh),
                    sym,
                    Kind::Secondary,
                    true,
                ) {
                    s.actions.push(Action::Other(act.into()));
                }
                x += bw + 8.0;
            }
        }
    }

    shape_bar(f, card, s);
    crop_frame(f, card, s);
    panels_frame(f, card, s);
    trim_marks(f, card, s);
    motion_path(f, card, s);
    selection_menu(f, card, s);
    keys(f, s);
    transform_follows_the_tool(s);
    settings(f, card, s);
}

/// The Transform tool lifts what's selected as it's picked, and keeps it when another
/// tool is.
fn transform_follows_the_tool(s: &mut State) {
    if s.tool == Tool::Transform {
        if s.tooling.transform.is_none() && !s.tooling.memo.transform_asked {
            s.actions.push(Action::Other("Transform".into()));
            s.tooling.memo.transform_asked = true;
        }
    } else {
        s.tooling.memo.transform_asked = false;
        if s.tooling.transform.is_some()
            && !s
                .actions
                .contains(&Action::Other("Transform: commit".into()))
        {
            s.actions.push(Action::Other("Transform: commit".into()));
        }
    }
}

/// A right-click inside the selection opens its menu (instead of the canvas's).
fn selection_menu(f: &mut Frame, card: Rect, s: &mut State) {
    let inner = card.inset(12.0);
    let p = f.pointer();
    if p.context
        && card.contains(p.x, p.y)
        && !s.tooling.outline.is_empty()
        && in_outline(&s.tooling.outline, s.view.to_doc(inner, p.x, p.y))
    {
        f.open(SELECTION_MENU, p.x, p.y);
    }
    let clip = s.tooling.has_clip;
    let kept: Vec<String> = s.selections.iter().map(|k| k.name.clone()).collect();
    let picked = f.menu(SELECTION_MENU, |m| {
        m.head("Selection");
        m.item("Cut", "Ctrl+X");
        m.item("Copy", "Ctrl+C");
        if clip {
            m.item("Paste in place", "Ctrl+Shift+V");
        }
        m.separator();
        m.item("Transform", "V");
        m.item("Flip horizontally", "");
        m.item("Flip vertically", "");
        m.separator();
        m.item("Invert selection", "Ctrl+Shift+I");
        m.item("Feather selection", "");
        m.item("Grow selection", "");
        m.item("Shrink selection", "");
        m.item(REFINE, "");
        m.item(STROKE, "");
        m.item("Select layer contents", "");
        m.item(crate::shell::engine::saved_sel::SAVE, "");
        m.item(QUICK_MASK, "Q");
        load_menu(m, &kept);
        m.separator();
        m.item("Fill selection", "G");
        m.item(crate::shell::engine::heal::CONTENT_FILL, "");
        m.danger("Clear", "Del");
    });
    if let Some(item) = picked {
        let item = loaded_item(item);
        if item == REFINE {
            s.dialogs.refine.show();
            return;
        }
        if item == STROKE {
            s.dialogs.stroke.show();
            return;
        }
        if item == "Transform" {
            s.tool = Tool::Transform;
            s.tooling.memo.transform_asked = true;
        }
        s.actions.push(Action::Other(item));
    }
}

/// Load selection › (each kept one, and Forget them all), when some are kept.
pub fn load_menu(m: &mut krayumi_ui::ui::Menu, kept: &[String]) {
    if kept.is_empty() {
        return;
    }
    let mut choices: Vec<(&str, &str)> = kept.iter().map(|n| (n.as_str(), "")).collect();
    choices.push((FORGET_ALL, ""));
    m.sub("Load selection", "", &choices);
}

const FORGET_ALL: &str = "Forget them all";

/// A Load selection › choice as its action; other items as they are.
pub fn loaded_item(item: String) -> String {
    use crate::shell::engine::saved_sel::{FORGET, LOAD};
    match item.strip_prefix("Load selection › ") {
        Some(FORGET_ALL) => FORGET.into(),
        Some(n) => format!("{LOAD}{n}"),
        None => item,
    }
}

/// Quick mask's action (Q, and the selection and canvas menus).
pub const QUICK_MASK: &str = "Quick mask";

/// The selection menu's Refine edge… item (opens its window).
pub const REFINE: &str = "Refine edge…";

/// The selection menu's Stroke… item (opens its window).
pub const STROKE: &str = "Stroke…";

/// The tools' keys (not while a text field has the keyboard); while text is typed on the
/// canvas, every key types.
fn keys(f: &mut Frame, s: &mut State) {
    if f.typing() {
        return;
    }
    let push = |s: &mut State, a: &str| s.actions.push(Action::Other(a.into()));
    if let Some(t) = &mut s.tooling.text {
        let keys: Vec<_> = f.keys().to_vec();
        let mut changed = false;
        let mut end = None;
        for k in &keys {
            match k.name.as_str() {
                "Return" | "KP_Enter" if k.shift => {
                    t.text.push('\n');
                    changed = true;
                }
                "Return" | "KP_Enter" => end = Some("Text: commit"),
                "Escape" => end = Some("Text: cancel"),
                "BackSpace" => changed |= t.text.pop().is_some(),
                _ => {
                    if let Some(txt) = &k.text
                        && !k.ctrl
                        && !txt.chars().any(char::is_control)
                    {
                        t.text.push_str(txt);
                        changed = true;
                    }
                }
            }
        }
        // the keys are the text's (Ctrl+Z still undoes: the shell takes it first)
        for k in &keys {
            f.take_key(&k.name, k.ctrl);
        }
        if changed {
            push(s, "Text: changed");
        }
        if let Some(a) = end {
            push(s, a);
        }
        return;
    }
    // Ctrl+Shift+V: paste in place (the toolkit's take_key doesn't tell Shift)
    let shift_v = f
        .keys()
        .iter()
        .any(|k| k.ctrl && k.shift && k.name.eq_ignore_ascii_case("v"));
    // Ctrl+Shift+C: the whole picture onto the system's clipboard (before Ctrl+C takes it)
    if f.take_ctrl_shift_key("c") {
        push(s, super::COPY_CANVAS);
    }
    // the crop frame: Enter crops, Escape puts it away; Shift+C puts one up
    if s.tooling.crop.is_some() {
        if f.take_key("Return", false) || f.take_key("KP_Enter", false) {
            push(s, crate::shell::engine::crop::APPLY);
        }
        if f.take_key("Escape", false) {
            push(s, crate::shell::engine::crop::CANCEL);
        }
    } else if f.take_shift_key("c") {
        push(s, crate::shell::engine::crop::START);
    }
    // Ctrl+Shift+D: the last selection back (before Ctrl+D takes it as Deselect)
    if f.take_ctrl_shift_key("d") {
        push(s, RESELECT);
    }
    for (key, ctrl, action) in [
        ("c", true, "Copy"),
        ("x", true, "Cut"),
        ("v", true, if shift_v { "Paste in place" } else { "Paste" }),
        ("a", true, "Select all"),
        ("d", true, "Deselect"),
        ("j", true, "Copy to a new layer"),
        ("q", false, QUICK_MASK),
    ] {
        if f.take_key(key, ctrl) {
            push(s, action);
        }
    }
    // Escape: out of the shape's Edit, back to drawing
    if s.tooling.shape_moving && f.take_key("Escape", false) {
        push(s, EDIT_ACTION);
    }
    // Shift+Q: the last stroke snapped to its shape (QuickShape after the fact)
    if f.take_shift_key("q") {
        push(s, crate::shell::engine::quickshape::SNAP_LAST);
    }
    // Ctrl+Shift+I: the selection inverted (as the current app's)
    if f.take_ctrl_shift_key("i") {
        push(s, "Invert selection");
    }
    // X: back to the colour before this one (again: forth)
    if f.take_plain_key("x") {
        crate::shell::colour_values::swap_previous(s);
    }
    // Shift+I: a colour picked from anywhere on the screen
    if f.take_shift_key("i") {
        crate::shell::engine::pick_from_screen(s);
    }
    // the Pen: Backspace takes back a point (as the current app's), Enter strokes the path,
    // Escape lets it go
    if s.tool == Tool::Pen && !s.tooling.pen.anchors.is_empty() {
        if f.take_key("BackSpace", false) {
            push(s, "Pen: back");
        }
        if f.take_key("Return", false) || f.take_key("KP_Enter", false) {
            push(s, "Pen: stroke");
        }
        if f.take_key("Escape", false) {
            push(s, "Pen: clear");
        }
    }
    // Enter: a lasso clicked point by point closes; Backspace takes back its last corner
    // (or the freehand run that led to it)
    if s.tooling.poly && (f.take_key("Return", false) || f.take_key("KP_Enter", false)) {
        push(s, "Lasso: close");
    }
    if s.tooling.poly && f.take_key("BackSpace", false) {
        push(s, "Lasso: back");
    }
    // strokes picked: Delete, the arrows (Shift: 10 px), Escape lets them go
    if s.tooling.line_sel.is_some() {
        if f.take_key("Delete", false) || f.take_key("BackSpace", false) {
            push(s, "Lines: delete");
        }
        let step = if f.keys().iter().any(|k| k.shift) {
            10.0
        } else {
            1.0
        };
        for (k, dx, dy) in [
            ("Left", -1.0, 0.0),
            ("Right", 1.0, 0.0),
            ("Up", 0.0, -1.0),
            ("Down", 0.0, 1.0),
        ] {
            if f.take_key(k, false) {
                push(s, &format!("Lines: nudge {} {}", dx * step, dy * step));
            }
        }
        if f.take_key("Escape", false) {
            push(s, "Lines: deselect");
        }
    }
    let selected = s.tooling.selection.is_some();
    if (f.take_key("Delete", false) || (selected && f.take_key("BackSpace", false))) && selected {
        push(s, "Clear");
    }
    if f.take_key("Escape", false) {
        push(s, "Escape");
    }
    if s.tooling.transform.is_some()
        && (f.take_key("Return", false) || f.take_key("KP_Enter", false))
    {
        push(s, "Transform: commit");
    }
    // (a tool's key pressed again: back to the tool before it)
    if f.take_plain_key("l") {
        crate::shell::tools::key_tool(s, Tool::Lasso);
    }
    if f.take_plain_key("u") {
        crate::shell::tools::key_tool(s, Tool::Shape);
    }
}

/// The fill's gaps: don't close them, or close small, medium or large ones, or your own
/// size (a percentage, with a circle as big as the gap shows at this zoom). Kept in
/// Settings for next time.
/// Set up colour layers' Shadow or (`light`) Highlight tone: its name and swatch, a click
/// the next (after the presets, the colour painted with); for the Highlight, Screen or Add.
fn tone_choice(f: &mut Frame, s: &mut State, light: bool) {
    use super::colour::{HIGHLIGHT_TONES, SHADOW_TONES, next_tone, tone_name, tone_of};
    let (list, now, what, key) = if light {
        (
            HIGHLIGHT_TONES,
            s.tooling.light_tone,
            "Highlight tone",
            "canvas/settings/light-tone",
        )
    } else {
        (
            SHADOW_TONES,
            s.tooling.shade_tone,
            "Shadow tone",
            "canvas/settings/shade-tone",
        )
    };
    let t = f.theme();
    let l = f.lay_out(what, &Style::body(13.0, t.ink).weight(600), None);
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
    // (its swatch at the row's end)
    let d = l.height;
    let c = now.map(|v| v as f32 / 255.0);
    f.put(
        Quad::rect(r.right() - d, r.y, d, d, [c[0], c[1], c[2], 1.0])
            .radius(d / 2.0)
            .border(1.0, alpha(t.ink, 0.25)),
    );
    let name = tone_name(list, now);
    if f.button(key, &format!("{name} ›"), Kind::Secondary).clicked {
        let next = next_tone(list, now, tone_of(s.colour));
        if light {
            s.tooling.light_tone = next;
        } else {
            s.tooling.shade_tone = next;
        }
    }
    if light {
        let mut add = s.tooling.light_add;
        if f.toggle(
            "canvas/settings/light-add",
            "Highlight adds light (Add)",
            &mut add,
        )
        .changed
        {
            s.tooling.light_add = add;
        }
    }
}

fn gap_choice(f: &mut Frame, s: &mut State, w: f32) {
    use crate::settings::FILL_GAPS;
    // (a click: the next choice)
    let at = if s.panel.close_gaps {
        s.settings.fill_gap.min(3) as usize + 1
    } else {
        0
    };
    let name = match at {
        0 => "Don't close gaps".to_string(),
        1..=3 => {
            let (n, px) = FILL_GAPS[at - 1];
            format!("Close {} gaps (about {px} px)", n.to_lowercase())
        }
        _ => format!("Custom ({} px)", s.settings.fill_gap_px()),
    };
    let t = f.theme();
    let l = f.lay_out("Gaps", &Style::body(13.0, t.ink).weight(600), None);
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
    if f.button(
        "canvas/settings/gaps",
        &format!("{name} ›"),
        if at == 0 {
            Kind::Secondary
        } else {
            Kind::Primary
        },
    )
    .clicked
    {
        let next = (at + 1) % 5;
        s.panel.close_gaps = next != 0;
        if next != 0 {
            s.settings.fill_gap = next as u8 - 1;
        }
    }
    if at == 4 {
        let px = s.settings.fill_gap_px();
        let l = f.lay_out(
            &format!("Gap {}% · {px} px", s.settings.fill_gap_custom),
            &Style::body(13.0, subtle()).weight(600),
            None,
        );
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
        // the slider, and beside it a circle the gap's width across, as on the canvas now
        let box_w = 40.0;
        let mut v = s.settings.fill_gap_custom as f32;
        f.row(box_w_h(), |f| {
            if f.slider(
                "canvas/settings/gap-size",
                &mut v,
                1.0,
                100.0,
                w - box_w - 6.0,
            )
            .changed
            {
                s.settings.fill_gap_custom = v.round().clamp(1.0, 100.0) as u8;
            }
            let b = f.alloc(box_w, box_w);
            f.put(Quad::rect(b.x, b.y, b.w, b.h, t.line).radius(10.0));
            let d = (px as f32 * s.view.zoom).clamp(2.0, box_w - 4.0);
            let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            f.put(
                Quad::rect(cx - d / 2.0, cy - d / 2.0, d, d, alpha(t.coral, 0.35))
                    .radius(d / 2.0)
                    .border(1.5, t.coral),
            );
        });
    }
}

/// The custom gap's row: as tall as its circle's box.
const fn box_w_h() -> f32 {
    40.0
}

/// The pill's "Brush settings" / "Fill settings" button (and a tool menu's "Tool
/// settings…") open the settings pop-up under the pill.
fn settings(f: &mut Frame, card: Rect, s: &mut State) {
    let was_open = s.tooling.memo.settings_was_open;
    let mut asked = None;
    if let Some(n) = s.tooling.memo.settings_late.take() {
        s.actions.push(Action::Other(n));
    }
    s.actions.retain(|a| match a {
        Action::Other(n) if n == "Selection settings" => {
            asked = Some(false);
            s.tooling.memo.select_settings = true;
            s.tooling.memo.transform_settings = false;
            s.tooling.memo.liquify_settings = false;
            false
        }
        Action::Other(n) if n == "Guides settings" => {
            asked = Some(false);
            s.tooling.memo.select_settings = false;
            s.tooling.memo.transform_settings = false;
            s.tooling.memo.liquify_settings = false;
            s.tooling.memo.guides_settings = true;
            false
        }
        Action::Other(n) if n == "Transform settings" => {
            asked = Some(false);
            s.tooling.memo.select_settings = false;
            s.tooling.memo.transform_settings = true;
            false
        }
        Action::Other(n)
            if n == "Smudge settings"
                || n == "Clone settings"
                || n == "Gradient settings"
                || n == "Pen tool settings"
                || n == "Lasso fill settings"
                || n == "Vector select settings"
                || n == "Text settings" =>
        {
            asked = Some(false);
            s.tooling.memo.select_settings = false;
            s.tooling.memo.transform_settings = false;
            s.tooling.memo.liquify_settings = true;
            false
        }
        Action::Other(n) if n == "Liquify settings" => {
            asked = Some(false);
            s.tooling.memo.select_settings = false;
            s.tooling.memo.transform_settings = false;
            s.tooling.memo.liquify_settings = true;
            false
        }
        Action::Other(n) if n == "Brush settings" || n == "Fill settings" => {
            asked = Some(n == "Fill settings");
            s.tooling.memo.select_settings = false;
            s.tooling.memo.transform_settings = false;
            false
        }
        Action::Other(n) if n.ends_with(": Tool settings…") => {
            asked = Some(n.starts_with("Fill"));
            false
        }
        _ => true,
    });
    let ui = crate::shell::canvas::labels_room(card);
    let (x, y) = (ui.x + 16.0, ui.y + 66.0);
    if let Some(fill) = asked {
        // a click on the pill's button while it's open closes it
        if !was_open || fill != s.tooling.memo.fill_settings {
            s.tooling.memo.fill_settings = fill;
            f.open(SETTINGS, x, y);
        }
    }
    let fill = s.tooling.memo.fill_settings;
    if s.tooling.memo.liquify_settings
        && matches!(
            s.tool,
            Tool::Smudge
                | Tool::Clone
                | Tool::Gradient
                | Tool::Pen
                | Tool::Lasso
                | Tool::Lines
                | Tool::Text
        )
    {
        paint_tool_settings(f, x, y, s);
        s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
        return;
    }
    if s.tooling.memo.liquify_settings && s.tool == Tool::Liquify {
        liquify_settings(f, x, y, s);
        s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
        return;
    }
    if s.tooling.memo.guides_settings && asked.is_none() && !was_open {
        s.tooling.memo.guides_settings = false;
    }
    if s.tooling.memo.guides_settings {
        guides_settings(f, x, y, s);
        s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
        return;
    }
    if s.tooling.memo.transform_settings {
        transform_settings(f, x, y, s);
        s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
        return;
    }
    if s.tooling.memo.select_settings {
        selection_settings(f, x, y, s);
        s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
        return;
    }
    let pressure_tool = if matches!(s.tool, Tool::Eraser) {
        Tool::Eraser
    } else {
        Tool::Brush
    };
    // (the eraser on a vector layer: whole lines or not)
    let on_lines = s.tool == Tool::Eraser && s.layers.get(s.active_layer).is_some_and(|l| l.lines);
    let h = if fill {
        228.0 + 170.0 + 40.0 + 200.0 + 90.0 + if s.tooling.fill_ref != 0 { 40.0 } else { 0.0 }
    } else {
        330.0
            + if on_lines { 40.0 } else { 0.0 }
            + if s.tool == Tool::Brush {
                80.0 + 200.0
            } else {
                0.0
            }
    };
    // (as tall as what it holds, as the last pass measured it: nothing peeks out at its
    // foot; kept inside the window)
    const CONTENT: &str = "canvas/settings/content";
    let key = format!("{CONTENT}/{}", fill as u8);
    let win = f.window();
    let h = (f.value(&key, h - 32.0) + 32.0).min(win.bottom() - y - 8.0);
    let w = 420.0f32.min(win.w - 16.0);
    // (taller than the room the window leaves, as on a small screen: it scrolls)
    let content = f.value(&key, h - 32.0);
    f.popup_at(SETTINGS, Rect::new(x, y, w, h), ROUND, 16.0, 1.0, |f| {
        let room = f.remaining().h;
        f.scroll_area("canvas/settings", room, content, |f| {
            let top = f.alloc(0.0, 0.0).y;
            let measure = |f: &mut Frame| {
                let used = (f.alloc(0.0, 0.0).y - top).max(60.0);
                if (f.value(&key, used) - used).abs() > 0.5 {
                    // (its height follows in the next frame, without waiting for input)
                    f.again_at(std::time::Instant::now());
                }
                f.set_value(&key, used);
            };
            let t = f.theme();
            let label = |f: &mut Frame, text: &str, value: &str| {
                let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
                let vl = f.lay_out(value, &Style::body(13.0, subtle()).weight(600), None);
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                f.put_text(&vl, r.right() - vl.width, r.y);
            };
            let iw = w - 32.0;
            f.heading(if fill {
                "Fill settings"
            } else {
                "Brush settings"
            });
            use super::super::brushes as br;
            if !fill {
                label(f, "Size", &br::size_text(s.brush_px()));
                let mut v = br::slider_of(s);
                let top = s.settings.max_brush_size.log2();
                if f.slider("canvas/settings/size", &mut v, br::SIZE_MIN.log2(), top, iw)
                    .changed
                {
                    br::set_from_slider(s, v);
                }
            }
            label(f, "Opacity", &format!("{}%", s.panel.opacity.round()));
            let mut op = s.panel.opacity;
            if f.slider(
                "canvas/settings/opacity",
                &mut op,
                br::OPACITY_MIN * 100.0,
                100.0,
                iw,
            )
            .changed
            {
                s.panel.opacity = op.round();
            }
            if fill {
                // two tabs: the fill itself, and colouring the flats at once
                let mut ftab = f.value(FILL_TAB, 0.0) as usize;
                if f.icon_tabs("canvas/settings/fill-tabs", &FILL_TABS, &mut ftab, &[])
                    .changed
                {
                    f.set_value(FILL_TAB, ftab as f32);
                }
                if ftab == 0 {
                    gap_choice(f, s, iw);
                    let mut under = s.panel.fill_under;
                    f.toggle_hint(
                        "canvas/settings/under",
                        "Fill under the lines",
                        "The colour slips under the line edges, no gaps.",
                        &mut under,
                    );
                    s.panel.fill_under = under;
                    let tl = &mut s.tooling;
                    label(
                        f,
                        "Tolerance",
                        &format!("{}%", (tl.fill_tolerance * 100.0).round()),
                    );
                    let mut v = tl.fill_tolerance;
                    if f.slider("canvas/settings/fill-tolerance", &mut v, 0.0, 0.6, iw)
                        .changed
                    {
                        tl.fill_tolerance = (v / 0.02).round() * 0.02;
                    }
                    let mut all = tl.fill_all_layers;
                    if f.toggle("canvas/settings/fill-all", "Sample all layers", &mut all)
                        .changed
                    {
                        tl.fill_all_layers = all;
                    }
                    // lines from: what you see (this layer), or a line-art layer's lines (a click:
                    // the next one, top layer first)
                    let first = if tl.fill_all_layers {
                        "What you see"
                    } else {
                        "This layer"
                    };
                    let choices: Vec<(u32, String)> = std::iter::once((0, first.to_string()))
                        .chain(
                            s.layers
                                .iter()
                                .zip(&s.sheet.tracks)
                                .map(|(l, t)| (t.layer, format!("Reference: {}", l.name))),
                        )
                        .collect();
                    let at = choices.iter().position(|c| c.0 == tl.fill_ref).unwrap_or(0);
                    label(f, "Lines from", "");
                    if f.button(
                        "canvas/settings/fill-ref",
                        &format!("{} ›", choices[at].1),
                        if at == 0 {
                            Kind::Secondary
                        } else {
                            Kind::Primary
                        },
                    )
                    .clicked
                    {
                        tl.fill_ref = choices[(at + 1) % choices.len()].0;
                        if tl.fill_ref == 0 {
                            tl.fill_across = false;
                        }
                    }
                    if tl.fill_ref != 0 {
                        let mut across = tl.fill_across;
                        if f.toggle(
                            "canvas/settings/fill-across",
                            "Carry to next frames",
                            &mut across,
                        )
                        .changed
                        {
                            tl.fill_across = across;
                        }
                        // (fill once, colour the cut: every shape coloured here, carried on, S9-T01)
                        if f.button(
                            "canvas/settings/colour-cut",
                            crate::shell::engine::tools::colour::COLOUR_CUT,
                            Kind::Secondary,
                        )
                        .clicked
                        {
                            s.actions.push(Action::Other(
                                crate::shell::engine::tools::colour::COLOUR_CUT.into(),
                            ));
                        }
                    }
                }
                if ftab == 1 {
                    kit_note(
                        f,
                        "Colour every closed area at once, then tidy the lines to match.",
                        iw,
                    );
                    if f.button(
                        "canvas/settings/fill-all-regions",
                        "Fill all regions",
                        Kind::Primary,
                    )
                    .clicked
                    {
                        s.actions.push(Action::Other("Fill all regions".into()));
                    }
                    // the lines take a darker version of the flat colour they border
                    let k = s.tooling.line_colour_strength;
                    label(
                        f,
                        "Line colour strength",
                        &format!("{}%", (k * 100.0).round()),
                    );
                    let mut v = k * 100.0;
                    if f.slider("canvas/settings/line-colour", &mut v, 0.0, 100.0, iw)
                        .changed
                    {
                        s.tooling.line_colour_strength = (v.round() / 100.0).clamp(0.0, 1.0);
                    }
                    if f.button(
                        "canvas/settings/line-colour-go",
                        "Colour lines from flats",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        s.actions
                            .push(Action::Other(crate::shell::engine::line_colour::OP.into()));
                    }
                    // the tones Set up colour layers gives Shadow and Highlight
                    tone_choice(f, s, false);
                    tone_choice(f, s, true);
                    if f.button(
                        "canvas/settings/setup-colour",
                        "Set up colour layers",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        s.actions.push(Action::Other("Set up colour layers".into()));
                    }
                    if f.button(
                        "canvas/settings/colorize",
                        "Colorize mask (flats from hints)",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        s.actions
                            .push(Action::Other(crate::shell::engine::colorize::MAKE.into()));
                    }
                }
                measure(f);
                return;
            }
            if on_lines {
                // on a vector layer: an erase mark over the strokes, a cut through them, or
                // whole lines taken out
                use super::lines_tool::LineErase;
                let names: Vec<&str> = LineErase::ALL.iter().map(|m| m.name()).collect();
                let mut k = LineErase::ALL
                    .iter()
                    .position(|m| *m == s.tooling.line_erase)
                    .unwrap_or(0);
                if f.tabs("canvas/settings/line-eraser", &names, &mut k)
                    .changed
                {
                    s.tooling.line_erase = LineErase::ALL[k];
                }
            }
            // (then the steady lines, in their own section)
            f.rule();
            f.caption("Smoothing", "");
            // the Brush's steady-lines presets: one click sets Smoothing, the motion
            // filter, Snap to ink and the taper; the brush keeps the one picked
            if s.tool == Tool::Brush {
                use crate::shell::engine::brushes::steady;
                let now = steady::matching(s);
                label(
                    f,
                    "Steady preset",
                    now.as_deref().unwrap_or("Your own settings"),
                );
                let own = steady::built_in();
                let names: Vec<&str> = own.iter().map(|p| p.name.as_str()).collect();
                let mut k = names
                    .iter()
                    .position(|n| Some(*n) == now.as_deref())
                    .unwrap_or(usize::MAX);
                if f.tabs("canvas/settings/steady-preset", &names, &mut k)
                    .changed
                    && let Some(n) = names.get(k)
                {
                    s.actions
                        .push(Action::Other(format!("{}{n}", steady::PICK_OP)));
                }
                let mine: Vec<String> = s
                    .settings
                    .steady_presets
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                if !mine.is_empty() {
                    // yours: a click, the next one
                    let at = mine.iter().position(|n| Some(n) == now.as_ref());
                    let next = at.map_or(0, |i| (i + 1) % mine.len());
                    let shown =
                        at.map_or("Yours ›".to_string(), |i| format!("Yours: {} ›", mine[i]));
                    if f.button(
                        "canvas/settings/steady-mine",
                        &shown,
                        if at.is_some() {
                            Kind::Primary
                        } else {
                            Kind::Secondary
                        },
                    )
                    .clicked
                    {
                        s.actions
                            .push(Action::Other(format!("{}{}", steady::PICK_OP, mine[next])));
                    }
                    if let Some(i) = at
                        && f.button(
                            "canvas/settings/steady-forget",
                            &format!("Forget {}", mine[i]),
                            Kind::Ghost,
                        )
                        .clicked
                    {
                        s.actions
                            .push(Action::Other(format!("{}{}", steady::FORGET_OP, mine[i])));
                    }
                }
                if now.is_none()
                    && f.button(
                        "canvas/settings/steady-save",
                        "Save as a steady preset",
                        Kind::Secondary,
                    )
                    .clicked
                {
                    s.actions.push(Action::Other(steady::SAVE_OP.into()));
                }
            }
            let st = br::smoothing_of(s);
            label(f, "Smoothing", &format!("{}%", (st * 100.0).round()));
            let mut st = st * 100.0;
            if f.slider("canvas/settings/steady", &mut st, 0.0, 100.0, iw)
                .changed
            {
                br::set_smoothing(s, st / 100.0);
            }
            // (then the pen and ink, in their own section)
            f.rule();
            f.caption("Pen and ink", "");
            let flip = |list: &mut Vec<Tool>, on: bool| {
                list.retain(|t| *t != pressure_tool);
                if on {
                    list.push(pressure_tool);
                }
            };
            let mut ps = s.tools.pressure_size.contains(&pressure_tool);
            if f.toggle_hint(
                "canvas/settings/psize",
                "Pressure changes size",
                "Press harder for thicker lines.",
                &mut ps,
            )
            .changed
            {
                flip(&mut s.tools.pressure_size, ps);
            }
            let mut po = s.tools.pressure_opacity.contains(&pressure_tool);
            if f.toggle_hint(
                "canvas/settings/popacity",
                "Pressure changes opacity",
                "Press harder for stronger colour.",
                &mut po,
            )
            .changed
            {
                flip(&mut s.tools.pressure_opacity, po);
            }
            // the Brush's: a stroke that ends where it began fills inside; strokes start and
            // end on lines close by
            if s.tool == Tool::Brush {
                let mut close = s.settings.close_fill;
                if f.toggle_hint(
                    "canvas/settings/close-fill",
                    "Close & fill",
                    "A loop you draw is filled in.",
                    &mut close,
                )
                .changed
                {
                    s.settings.close_fill = close;
                }
                let mut ink = s.settings.ink_snap;
                if f.toggle_hint(
                    "canvas/settings/ink-snap",
                    "Snap to ink",
                    "Lines join up with the ink near them.",
                    &mut ink,
                )
                .changed
                {
                    s.settings.ink_snap = ink;
                }
            }
            measure(f);
        });
    });
    s.tooling.memo.settings_was_open = f.is_open(SETTINGS);
}

/// Smudge's strength, or Clone's source and how it copies (the current app's options).
fn paint_tool_settings(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    let w = 300.0;
    let smudge = s.tool == Tool::Smudge;
    // (on a vector layer, Smudge can bend the strokes: a switch more)
    let lines_here = s.layers.get(s.active_layer).is_some_and(|l| l.lines);
    let h = match s.tool {
        Tool::Smudge if lines_here => 175.0,
        Tool::Smudge => 130.0,
        Tool::Pen => 362.0,
        Tool::Gradient => 210.0,
        Tool::Lasso => 290.0,
        Tool::Lines => 300.0,
        Tool::Text => 740.0,
        _ => 300.0,
    };
    f.popup_fit(SETTINGS, x, y, w, h, ROUND, 16.0, 1.0, |f| {
        let t = f.theme();
        let iw = w - 32.0;
        let tl = &mut s.tooling;
        // Text: how the text being typed looks (or the next one), as the current app's
        // TextOptions
        if s.tool == Tool::Text {
            f.heading("Text settings");
            let fonts = tl.fonts.clone();
            let editing = tl.text.is_some();
            let mut st = tl.text.as_ref().map_or(tl.text_style.clone(), |x| x.spec.clone());
            let was = st.clone();
            let label = |f: &mut Frame, text: &str, value: &str| {
                let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
                let vl = f.lay_out(value, &Style::body(13.0, subtle()).weight(600), None);
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                f.put_text(&vl, r.right() - vl.width, r.y);
            };
            // one part at a time: Type, Layout, Shape, Styles
            let mut ttab = f.value(TEXT_TAB, 0.0) as usize;
            if f.icon_tabs("canvas/settings/text-tabs", &TEXT_TABS, &mut ttab, &[]).changed {
                f.set_value(TEXT_TAB, ttab as f32);
            }
            if ttab == 0 {
            // the font: a click, the next one offered
            let at = fonts.iter().position(|x| *x == st.font).unwrap_or(0);
            if f.button("canvas/settings/text-font", &format!("Font: {} ›", st.font), Kind::Secondary)
                .clicked
                && !fonts.is_empty()
            {
                st.font = fonts[(at + 1) % fonts.len()].clone();
            }
            label(f, "Size", &format!("{} px", st.size.round()));
            let mut v = st.size.log2();
            if f.slider("canvas/settings/text-size", &mut v, text::SIZE_MIN.log2(), text::SIZE_MAX.log2(), iw)
                .changed
            {
                st.size = v.exp2().round();
            }
            f.row(8.0, |f| {
                f.toggle("canvas/settings/text-bold", "Bold", &mut st.bold);
                f.toggle("canvas/settings/text-italic", "Italic", &mut st.italic);
            });
            }
            if ttab == 1 {
            // manga's vertical text: top to bottom, columns right to left (S19-T17)
            f.toggle(
                "canvas/settings/text-vertical",
                "Vertical (manga): top to bottom",
                &mut st.vertical,
            );
            let mut al = ["left", "center", "right", "justify"]
                .iter()
                .position(|a| *a == st.align)
                .unwrap_or(0);
            if f.tabs(
                "canvas/settings/text-align",
                &["Left", "Centre", "Right", "Justify"],
                &mut al,
            )
            .changed
            {
                st.align = ["left", "center", "right", "justify"][al].into();
            }
            for (name, lab, key, lo, hi, unit) in [
                ("text-lh", "Line height", 0usize, 0.5f32, 4.0f32, "×"),
                ("text-ls", "Letter spacing", 1, -50.0, 200.0, " px"),
                (
                    "text-wrap",
                    if st.vertical {
                        "Column height (0: none)"
                    } else {
                        "Wrap width (0: none)"
                    },
                    2,
                    0.0,
                    4000.0,
                    " px",
                ),
                ("text-turn", "Turn", 3, -180.0, 180.0, "°"),
            ] {
                let val = [st.line_height, st.letter_spacing, st.width, st.rotate][key];
                let shown = if key == 0 { format!("{val:.2}{unit}") } else { format!("{}{unit}", val.round()) };
                label(f, lab, &shown);
                let mut v = val;
                if f.slider(&format!("canvas/settings/{name}"), &mut v, lo, hi, iw).changed {
                    let v = if key == 0 { (v * 20.0).round() / 20.0 } else { v.round() };
                    match key {
                        0 => st.line_height = v,
                        1 => st.letter_spacing = v,
                        2 => st.width = v,
                        _ => st.rotate = v,
                    }
                }
            }
            }
            if ttab == 2 {
            // warped into an arc, or along a shape's outline (#403)
            if !st.vertical {
                label(f, "Arc", &format!("{}°", st.arc.round()));
                let mut av = st.arc;
                if f.slider("canvas/settings/text-arc", &mut av, -180.0, 180.0, iw).changed {
                    st.arc = av.round();
                }
                // the flag's wave and the bulge (#403), for text in its box
                if st.path.is_empty() && st.arc == 0.0 {
                    label(f, "Flag", &format!("{}", st.flag.round()));
                    let mut fv = st.flag;
                    if f.slider("canvas/settings/text-flag", &mut fv, -text::WARP_MAX, text::WARP_MAX, iw)
                        .changed
                    {
                        st.flag = fv.round();
                    }
                    label(f, "Bulge", &format!("{}", st.bulge.round()));
                    let mut bv = st.bulge;
                    if f.slider("canvas/settings/text-bulge", &mut bv, -text::WARP_MAX, text::WARP_MAX, iw)
                        .changed
                    {
                        st.bulge = bv.round();
                    }
                }
                f.row(8.0, |f| {
                    if f.button(
                        "canvas/settings/text-along",
                        "Along a shape",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        s.actions.push(Action::Other(text::ALONG.into()));
                    }
                    if (!st.path.is_empty() || st.arc != 0.0 || st.flag != 0.0 || st.bulge != 0.0)
                        && f.button("canvas/settings/text-straight", "Straight", Kind::Ghost)
                            .clicked
                    {
                        st.path.clear();
                        st.arc = 0.0;
                        st.flag = 0.0;
                        st.bulge = 0.0;
                    }
                });
            }
            }
            if ttab == 0 {
            // underlined, outlined (in the colour picked)
            f.toggle("canvas/settings/text-underline", "Underline", &mut st.underline);
            label(f, "Outline", &format!("{} px", st.outline.round()));
            let mut ow = st.outline;
            if f.slider("canvas/settings/text-outline", &mut ow, 0.0, 16.0, iw).changed {
                st.outline = ow.round();
                if st.outline_color.is_none() {
                    st.outline_color = Some("#ffffff".into());
                }
            }
            if st.outline > 0.0
                && f.button(
                    "canvas/settings/text-outline-colour",
                    "Outline in the colour picked",
                    Kind::Secondary,
                )
                .clicked
            {
                st.outline_color = Some(crate::shell::engine::lines::hex(s.colour.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)[..3].try_into().unwrap_or([0; 3])));
            }
            // a change for all of the text, or from what's typed next on (a styled run)
            let mut here = usize::from(s.tooling.text_from_here);
            if editing
                && f.tabs(
                    "canvas/settings/text-runs",
                    &["Whole text", "From here on"],
                    &mut here,
                )
                .changed
            {
                s.tooling.text_from_here = here == 1;
            }
            if f.button("canvas/settings/text-font-import", "Import a font…", Kind::Secondary)
                .clicked
            {
                s.actions.push(Action::Other("Text: import font".into()));
            }
            }
            if ttab == 3 {
            // text styles (#403): saved looks, one click each (× forgets one)
            f.heading("Styles");
            let styles: Vec<String> = s.settings.text_styles.iter().map(|x| x.name.clone()).collect();
            for (i, name) in styles.iter().enumerate() {
                f.row(6.0, |f| {
                    if f.button(&format!("canvas/settings/text-style-{i}"), name, Kind::Secondary)
                        .clicked
                    {
                        s.actions.push(Action::Other(format!("{}{i}", text::USE_STYLE)));
                    }
                    if f.button(&format!("canvas/settings/text-style-forget-{i}"), "×", Kind::Ghost)
                        .clicked
                    {
                        s.actions.push(Action::Other(format!("{}{i}", text::FORGET_STYLE)));
                    }
                });
            }
            f.row(8.0, |f| {
                if f.button("canvas/settings/text-save-character", "Save character style", Kind::Ghost)
                    .clicked
                {
                    s.actions.push(Action::Other(text::SAVE_CHARACTER.into()));
                }
                if f.button("canvas/settings/text-save-paragraph", "Save paragraph style", Kind::Ghost)
                    .clicked
                {
                    s.actions.push(Action::Other(text::SAVE_PARAGRAPH.into()));
                }
            });
            }
            let mut ran = false;
            if st != was {
                if st.flag != was.flag || st.bulge != was.bulge {
                    crate::shell::tour::did(s, "text:warp");
                }
                let from_here = s.tooling.text_from_here;
                match &mut s.tooling.text {
                    Some(x) if from_here && !x.text.is_empty() => {
                        // (the letter looks changed go to what's typed next; the rest as said)
                        let mut next = st.clone();
                        next.size = was.size;
                        next.font = was.font.clone();
                        next.bold = was.bold;
                        next.italic = was.italic;
                        next.underline = was.underline;
                        next.runs = x.spec.runs.clone();
                        next.text = x.text.clone();
                        let (size, font, bold, italic, under) = (
                            (st.size != was.size).then_some(st.size),
                            (st.font != was.font).then(|| st.font.clone()),
                            (st.bold != was.bold).then_some(st.bold),
                            (st.italic != was.italic).then_some(st.italic),
                            (st.underline != was.underline).then_some(st.underline),
                        );
                        next.style_from_end(|r| {
                            r.size = size.or(r.size);
                            r.font = font.or(r.font.take());
                            r.bold = bold.or(r.bold);
                            r.italic = italic.or(r.italic);
                            r.underline = under.or(r.underline);
                        });
                        ran = size.is_some()
                            || x.spec.runs.len() != next.runs.len()
                            || next.runs.last() != x.spec.runs.last();
                        x.spec = next;
                        s.actions.push(Action::Other("Text: changed".into()));
                    }
                    Some(x) => {
                        x.spec = st;
                        s.actions.push(Action::Other("Text: changed".into()));
                    }
                    None => s.tooling.text_style = st,
                }
            }
            if ran {
                crate::shell::tour::did(s, "text:run");
            }
            let _ = editing;
            return;
        }
        // Vector select: the picked strokes deleted, copied, pasted, let go
        if s.tool == Tool::Lines {
            f.heading("Vector select");
            for (name, label, act) in [
                ("lines-delete", "Delete", "Lines: delete"),
                ("lines-copy", "Copy", "Lines: copy"),
                ("lines-paste", "Paste", "Lines: paste"),
                ("lines-deselect", "Deselect", "Lines: deselect"),
            ] {
                if f.button(&format!("canvas/settings/{name}"), label, Kind::Secondary)
                    .clicked
                {
                    s.actions.push(Action::Other(act.into()));
                }
            }
            crate::shell::kit::text(
                f,
                "Colour, size, opacity and brush go to the picked lines.",
                12.0,
                subtle(),
                500,
            );
            // line correction: the picked lines smoothed, simplified, their ends tapered
            // (live while a slider is held, one undo step when it's let go)
            f.heading("Correct lines");
            let picked = s.tooling.line_sel.is_some();
            let mut fix = s.tooling.line_fix;
            let mut held = false;
            let mut moved = false;
            for (name, label, v) in [
                ("lines-smooth", "Smooth", &mut fix.smooth),
                ("lines-simplify", "Simplify", &mut fix.simplify),
                ("lines-taper", "Taper ends", &mut fix.taper),
            ] {
                let l = f.lay_out(
                    &format!("{label}  {}%", (*v * 100.0).round()),
                    &Style::body(13.0, t.ink).weight(600),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                let res = f.slider(&format!("canvas/settings/{name}"), v, 0.0, 1.0, iw);
                if res.changed && picked {
                    *v = (*v / 0.05).round() * 0.05;
                    moved = true;
                }
                held |= res.held;
            }
            if moved {
                s.tooling.line_fix = Fix { live: fix.live, ..fix };
                s.actions.push(Action::Other(line_fix::FIX.into()));
            } else if s.tooling.line_fix.live && !held {
                s.actions.push(Action::Other(line_fix::FIX_KEEP.into()));
            }
            // the width brush: drag over lines to thicken or thin them there
            let names: Vec<&str> = Width::ALL.iter().map(|m| m.name()).collect();
            let mut k = Width::ALL
                .iter()
                .position(|m| *m == s.tooling.line_width)
                .unwrap_or(0);
            if f.tabs("canvas/settings/lines-width", &names, &mut k).changed {
                s.tooling.line_width = Width::ALL[k];
            }
            crate::shell::kit::text(
                f,
                "Thicker or Thinner: drag over lines to change their width just there.",
                12.0,
                subtle(),
                500,
            );
            return;
        }
        // the lasso fill: fill or cut out, smoothing, hard edges (the current app's)
        if s.tool == Tool::Lasso {
            f.heading("Lasso fill");
            let mut mode = tl.lasso_erase as usize;
            if f.tabs("canvas/settings/lasso-mode", &["Fill", "Erase"], &mut mode)
                .changed
            {
                tl.lasso_erase = mode == 1;
            }
            let l = f.lay_out("Smoothing", &Style::body(13.0, t.ink).weight(600), None);
            let pct = format!("{}%", (tl.lasso_smoothing * 100.0).round());
            let vl = f.lay_out(&pct, &Style::body(13.0, subtle()).weight(600), None);
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.put_text(&vl, r.right() - vl.width, r.y);
            let mut v = tl.lasso_smoothing;
            if f.slider("canvas/settings/lasso-smooth", &mut v, 0.0, 1.0, iw)
                .changed
            {
                tl.lasso_smoothing = (v / 0.05).round() * 0.05;
            }
            let mut hard = tl.lasso_hard;
            if f.toggle_hint(
"canvas/settings/lasso-hard",
"Hard edges",
"No soft edge round the shape.",
&mut hard,
)
                .changed
            {
                tl.lasso_hard = hard;
            }
            let mut magnet = tl.lasso_magnet;
            if f.toggle(
                "canvas/settings/lasso-magnet",
                "Magnetic: snap to edges",
                &mut magnet,
            )
            .changed
            {
                tl.lasso_magnet = magnet;
            }
            crate::shell::kit::text(
                f,
                "Drag to draw, click for straight edges (click the first point, double-click or press Enter to close). Hold Alt to cut instead.",
                12.0,
                subtle(),
                500,
            );
            return;
        }
        // the Pen's path: stroked with the brush (tapered or even), filled, a point taken
        // back, or let go (the current app's buttons)
        if s.tool == Tool::Pen {
            f.heading("Pen tool");
            let mut taper = tl.pen_taper;
            if f.toggle_hint(
"canvas/settings/pen-taper",
"Taper the ends",
"The stroke thins out at both ends.",
&mut taper,
)
                .changed
            {
                tl.pen_taper = taper;
            }
            for (name, label, act) in [
                ("pen-stroke", "Stroke with the brush", "Pen: stroke"),
                ("pen-fill", "Fill", "Pen: fill"),
                ("pen-select", "Make a selection", "Pen: select"),
                ("pen-shape", "Make a shape layer", "Pen: shape"),
                ("pen-back", "Take back a point", "Pen: back"),
                ("pen-clear", "Clear", "Pen: clear"),
            ] {
                if f.button(&format!("canvas/settings/{name}"), label, Kind::Secondary)
                    .clicked
                {
                    s.actions.push(Action::Other(act.into()));
                }
            }
            return;
        }
        // Gradient: its shape; ending see-through or in a colour (the current app's), or its
        // own colours from the gradient editor; dithered
        if s.tool == Tool::Gradient {
            use brush::gradient::Shape;
            f.heading("Gradient settings");
            let at = Shape::ALL
                .iter()
                .position(|x| *x == tl.gradient_shape)
                .unwrap_or(0);
            // the five shapes as icon tiles
            let mut k = at;
            if f.icon_tabs("canvas/settings/gradient-shape", &GRADIENT_TILES, &mut k, &[])
                .changed
            {
                tl.gradient_shape = Shape::ALL[k.min(Shape::ALL.len() - 1)];
            }
            if let Some(r) = tl.gradient_ramp {
                let b = f.alloc(0.0, 24.0);
                crate::shell::gradient_ui::swatch(f, b, &r);
                if f.button(
                    "canvas/settings/gradient-brush",
                    "Use the brush colour instead",
                    Kind::Secondary,
                )
                .clicked
                {
                    tl.gradient_ramp = None;
                }
            } else {
                let mut end = tl.gradient_end.is_some() as usize;
                if f.tabs(
                    "canvas/settings/gradient-end",
                    &["To see-through", "To a colour"],
                    &mut end,
                )
                .changed
                {
                    // (the current app's end colour to start with)
                    tl.gradient_end =
                        (end == 1).then_some([0x3d as f32 / 255.0, 0x6b as f32 / 255.0, 1.0]);
                }
            }
            if f.button(
                "canvas/settings/gradient-edit",
                crate::shell::gradient_ui::EDIT,
                Kind::Secondary,
            )
            .clicked
            {
                f.close();
                crate::shell::gradient_ui::open_tool(s);
                return;
            }
            let mut v = tl.gradient_dither;
            if f.toggle_hint(
"canvas/settings/gradient-dither",
"Dither",
"Fine noise so the blend has no bands.",
&mut v,
)
                .changed
            {
                tl.gradient_dither = v;
            }
            return;
        }
        if smudge {
            f.heading("Smudge settings");
            let l = f.lay_out(
                &format!("Strength {}%", (tl.smudge_strength * 100.0).round()),
                &Style::body(13.0, t.ink).weight(600),
                None,
            );
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            let mut v = tl.smudge_strength;
            if f.slider("canvas/settings/smudge", &mut v, 0.0, 1.0, iw)
                .changed
            {
                tl.smudge_strength = (v * 20.0).round() / 20.0;
            }
            if lines_here {
                let mut on = tl.line_bend;
                if f.toggle(
                    "canvas/settings/line-bend",
                    "Bend the lines (keeps them editable)",
                    &mut on,
                )
                .changed
                {
                    tl.line_bend = on;
                }
            }
            return;
        }
        f.heading("Clone settings");
        {
            use crate::shell::engine::heal;
            let mut k = tl.clone_mode.min(heal::MODES.len() - 1);
            let modes: Vec<(&str, &str)> = CLONE_ICONS.iter().copied().zip(heal::MODES).collect();
            if f
                .icon_tabs("canvas/settings/clone-mode", &modes, &mut k, &[])
                .changed
            {
                tl.clone_mode = k;
                tl.heal_drag = None;
            }
            if k != 0 {
                f.label(if k == heal::SPOT {
                    "Brush over a speck or a stray line: it's filled from the texture around it when you let go."
                } else {
                    "Select the area to mend (Lasso), then drag it onto a clean area: it takes what's there, blended in."
                });
                return;
            }
        }
        if f.button(
            "canvas/settings/clone-source",
            "Set source",
            Kind::Secondary,
        )
        .clicked
        {
            tl.clone_setting = true;
        }
        let mut v = tl.clone_aligned;
        if f.toggle_hint(
"canvas/settings/clone-aligned",
"Aligned",
"The source moves with your brush.",
&mut v,
)
            .changed
        {
            tl.clone_aligned = v;
        }
        let mut v = tl.clone_all_layers;
        if f.toggle_hint(
"canvas/settings/clone-all",
"All layers",
"Copy what you see, not just this layer.",
&mut v,
)
            .changed
        {
            tl.clone_all_layers = v;
        }
        let mut v = tl.clone_heal;
        if f.toggle_hint(
"canvas/settings/clone-heal",
"Heal",
"Blend the copy into what's around it.",
&mut v,
)
            .changed
        {
            tl.clone_heal = v;
        }
    });
}

/// The guides (the current app's Guides row): the grid, perspective, the ruler, symmetry,
/// a composition overlay; moving their points; drawing assist on this layer.
fn guides_settings(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    use super::Sym;
    use super::guides as gd;
    // (wide enough for the symmetry's five tabs; kept inside the window: as tall as what
    // it holds, as the last pass measured it, or the window's room, scrolling the rest)
    const CONTENT: &str = "canvas/guides/content";
    let win = f.window();
    let w = 560.0f32.min(win.w - 16.0);
    let content = f.value(CONTENT, 560.0);
    let h = (content + 32.0).min(win.h - 16.0).max(120.0);
    let y = y.min(win.bottom() - h - 8.0).max(win.y + 8.0);
    let x = x.min(win.right() - w - 8.0).max(win.x + 8.0);
    let layer = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    let size = s.tooling.guides_for;
    // (the grid in mm, cm or in: at the drawing's print resolution; its colour: the one picked)
    let dpi = s.dpi() as f32;
    let colour_hex = format!(
        "#{:02x}{:02x}{:02x}",
        (s.colour[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (s.colour[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (s.colour[2].clamp(0.0, 1.0) * 255.0).round() as u8
    );
    // (a dot on each tab whose guide is on)
    let on = {
        let tl = &s.tooling;
        let g = &tl.guides;
        [
            g.grid.on,
            g.perspective.points > 0 || g.ruler.on,
            tl.symmetry() != Sym::Off,
            !g.composition.preset.is_empty() && g.composition.preset != "off",
            !g.assistants.is_empty(),
            g.lighting.show,
        ]
    };
    f.popup_at(SETTINGS, Rect::new(x, y, w, h), ROUND, 16.0, 1.0, |f| {
        f.scroll_area("canvas/guides", h - 32.0, content, |f| {
            let t = f.theme();
            // (the scroll bar's room taken)
            let iw = w - 42.0;
            let label = |f: &mut Frame, text: &str, value: &str| {
                let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
                let vl = f.lay_out(value, &Style::body(13.0, subtle()).weight(600), None);
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                f.put_text(&vl, r.right() - vl.width, r.y);
            };
            // (where it starts, to measure how tall it all is)
            let top = f.remaining().y;
            f.heading("Guides");
            // one guide at a time: its tab (a dot on those switched on)
            let mut tab = f.value(GUIDES_TAB, 0.0) as usize;
            if f.icon_tabs("canvas/guides/tabs", &GUIDE_TABS, &mut tab, &on)
                .changed
            {
                f.set_value(GUIDES_TAB, tab as f32);
            }
            if tab == 0 {
                let tl = &mut s.tooling;
                // the grid
                let mut on = tl.guides.grid.on;
                if f.toggle("canvas/guides/grid", "Grid", &mut on).changed {
                    tl.guides.grid.on = on;
                }
                let mut kind = (tl.guides.grid.kind == "isometric") as usize;
                if f.tabs(
                    "canvas/guides/grid-kind",
                    &["Square", "Isometric"],
                    &mut kind,
                )
                .changed
                {
                    tl.guides.grid.kind = if kind == 1 { "isometric" } else { "square" }.into();
                }
                // its size in the unit picked (at the drawing's print resolution)
                let mut u = gd::GRID_UNITS
                    .iter()
                    .position(|x| x.0 == tl.guides.grid.unit)
                    .unwrap_or(0);
                if f.tabs("canvas/guides/grid-unit", &["px", "mm", "cm", "in"], &mut u)
                    .changed
                {
                    tl.guides.grid.unit = gd::GRID_UNITS[u].0.into();
                }
                let unit = tl.guides.grid.unit.clone();
                let shown = gd::from_px(tl.guides.grid.size, &unit, dpi);
                let text = if unit == "px" {
                    format!("{} px", tl.guides.grid.size.round())
                } else {
                    format!(
                        "{shown:.prec$} {unit} at {} ppi",
                        dpi.round(),
                        prec = if unit == "mm" { 1 } else { 2 }
                    )
                };
                label(f, "Grid size", &text);
                let mut v = tl.guides.grid.size;
                if f.slider("canvas/guides/grid-size", &mut v, 8.0, 512.0, iw)
                    .changed
                {
                    tl.guides.grid.size = if unit == "px" {
                        v.round()
                    } else {
                        gd::to_px(gd::grid_step(gd::from_px(v, &unit, dpi), &unit), &unit, dpi)
                            .max(8.0)
                    };
                }
                // its look: how strong, how thick, its colour
                label(
                    f,
                    "Grid strength",
                    &format!("{}%", (tl.guides.grid.opacity * 100.0).round()),
                );
                let mut v = tl.guides.grid.opacity;
                if f.slider("canvas/guides/grid-opacity", &mut v, 0.05, 1.0, iw)
                    .changed
                {
                    tl.guides.grid.opacity = (v * 20.0).round() / 20.0;
                }
                label(
                    f,
                    "Grid lines",
                    &format!("{:.1} px", tl.guides.grid.thickness),
                );
                let mut v = tl.guides.grid.thickness;
                if f.slider("canvas/guides/grid-thickness", &mut v, 0.5, 4.0, iw)
                    .changed
                {
                    tl.guides.grid.thickness = (v * 2.0).round() / 2.0;
                }
                f.row(36.0, |f| {
                    if f.button(
                        "canvas/guides/grid-colour",
                        "Grid in the colour picked",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        tl.guides.grid.colour = Some(colour_hex);
                    }
                    if tl.guides.grid.colour.is_some()
                        && f.button(
                            "canvas/guides/grid-colour-reset",
                            "Settings' colour",
                            Kind::Secondary,
                        )
                        .clicked
                    {
                        tl.guides.grid.colour = None;
                    }
                });
            }
            if tab == 1 {
                let tl = &mut s.tooling;
                // perspective
                label(f, "Perspective", "");
                let mut pts = tl.guides.perspective.points as usize;
                if f.tabs(
                    "canvas/guides/perspective",
                    &["Off", "1-point", "2-point", "3-point"],
                    &mut pts,
                )
                .changed
                {
                    tl.guides =
                        gd::with_perspective(&tl.guides, pts as u8, size.0 as f32, size.1 as f32);
                }
                // the points set from a photo's straight edges (S15-T15)
                if f.button(
                    "canvas/guides/find-perspective",
                    "Find from the picture",
                    Kind::Secondary,
                )
                .clicked
                {
                    s.actions
                        .push(Action::Other("Guides: find perspective".into()));
                }
                let mut on = tl.guides.ruler.on;
                if f.toggle(
                    "canvas/guides/ruler",
                    "Ruler (strokes started by it run along it)",
                    &mut on,
                )
                .changed
                {
                    tl.guides.ruler.on = on;
                }
            }
            if tab == 2 {
                let tl = &mut s.tooling;
                // symmetry
                label(f, "Symmetry", "");
                let mut sym = Sym::ALL
                    .iter()
                    .position(|x| *x == tl.symmetry())
                    .unwrap_or(0);
                if f.tabs(
                    "canvas/guides/symmetry",
                    &["Off", "Vertical", "Horizontal", "Both", "Radial"],
                    &mut sym,
                )
                .changed
                {
                    tl.guides.symmetry.mode = Sym::ALL[sym].mode().into();
                }
                if tl.symmetry() == Sym::Radial {
                    // mirrored parts in between (a kaleidoscope), or only turned copies
                    let mut k = usize::from(!tl.guides.symmetry.mirror);
                    if f.tabs("canvas/guides/radial-kind", &["Mirror", "Rotate"], &mut k)
                        .changed
                    {
                        tl.guides.symmetry.mirror = k == 0;
                    }
                    let parts = brush::Symmetry::radial_parts(
                        tl.guides.symmetry.n.round() as u32,
                        !tl.guides.symmetry.mirror,
                    );
                    label(f, "Parts", &format!("{parts}"));
                    let mut v = tl.guides.symmetry.n;
                    if f.slider("canvas/guides/copies", &mut v, 2.0, gd::MOST_PARTS, iw)
                        .changed
                    {
                        tl.guides.symmetry.n = v.round();
                    }
                } else if tl.symmetry() != Sym::Off {
                    let mut on = tl.guides.symmetry.rotational;
                    if f.toggle(
                        "canvas/guides/rotational",
                        "Turn the copies round instead of mirroring",
                        &mut on,
                    )
                    .changed
                    {
                        tl.guides.symmetry.rotational = on;
                    }
                }
                if tl.symmetry() != Sym::Off {
                    label(f, "Axis", &format!("{}°", tl.guides.symmetry.angle.round()));
                    let mut v = tl.guides.symmetry.angle;
                    if f.slider("canvas/guides/axis", &mut v, -180.0, 180.0, iw)
                        .changed
                    {
                        tl.guides.symmetry.angle = v.round();
                    }
                    // (or typed: any angle, to a tenth of a degree; −180° to 180°)
                    let name = "canvas/guides/axis-typed";
                    let mut typed = AXIS_TYPED.with(|t| t.borrow().clone());
                    if !f.has_focus(name) {
                        typed = format!("{}°", trim_angle(tl.guides.symmetry.angle));
                    }
                    let changed = f.text_field(name, &mut typed, "Type an angle", iw).changed;
                    if changed && let Some(a) = typed_angle(&typed) {
                        tl.guides.symmetry.angle = a;
                    }
                    AXIS_TYPED.with(|t| *t.borrow_mut() = typed);
                }
            }
            if tab == 3 {
                // composition: the next preset each press, flipped either way
                let names = [
                    ("off", "Off"),
                    ("thirds", "Thirds"),
                    ("phi", "Golden ratio"),
                    ("spiral", "Golden spiral"),
                    ("triangles", "Triangles"),
                    ("diagonals", "Diagonals"),
                    ("cross", "Cross"),
                    ("armature", "Armature"),
                    ("safe", "Safe areas"),
                ];
                // (then My compositions: guides of one's own)
                let mine = crate::shell::compose_ui::mine(s);
                let tl = &mut s.tooling;
                let custom_id = (tl.guides.composition.preset == "custom")
                    .then(|| {
                        tl.guides
                            .composition
                            .custom
                            .as_ref()
                            .and_then(super::compose::read_def)
                            .map(|d| (d.id, d.name))
                    })
                    .flatten();
                let all: Vec<(String, String)> = names
                    .iter()
                    .map(|(k, n)| (k.to_string(), n.to_string()))
                    .chain(
                        mine.iter()
                            .map(|d| (format!("custom:{}", d.id), d.name.clone())),
                    )
                    .collect();
                let key_now = match &custom_id {
                    Some((id, _)) => format!("custom:{id}"),
                    None => tl.guides.composition.preset.clone(),
                };
                let now = all.iter().position(|(k, _)| *k == key_now);
                let shown = match (now, &custom_id) {
                    (Some(i), _) => all[i].1.clone(),
                    (None, Some((_, n))) => n.clone(),
                    _ => "Off".into(),
                };
                // (one's own can be named at length: cut, so the row stays in the pop-up)
                let shown = crate::shell::strips::ellipsize(&shown, 18);
                // its button, with "Make your own…" (or "Change it…") beside it; then bringing
                // some in and deleting one's own
                let mut make = false;
                let mut import = false;
                let mut forget = None;
                let mut next_preset = false;
                f.row(34.0, |f| {
                    if f.button(
                        "canvas/guides/composition",
                        &format!("Composition: {shown} ›"),
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        next_preset = true;
                    }
                    let text = if custom_id.is_some() {
                        "Change it…"
                    } else {
                        "Make your own…"
                    };
                    if f.button("canvas/guides/compose", text, Kind::Secondary)
                        .clicked
                    {
                        make = true;
                    }
                });
                if next_preset {
                    let next = &all[now.map_or(0, |i| (i + 1) % all.len())].0;
                    match next.strip_prefix("custom:") {
                        Some(id) => {
                            if let Some(d) = mine.iter().find(|d| d.id == id) {
                                // (not flipped, as the current app's `useOwn`)
                                let c = &mut tl.guides.composition;
                                c.preset = "custom".into();
                                c.custom = Some(super::compose::write_def(d, true));
                                c.flip_x = false;
                                c.flip_y = false;
                            }
                        }
                        None => tl.guides.composition.preset = next.clone(),
                    }
                }
                f.row(34.0, |f| {
                    if f.button("canvas/guides/compose-import", "Import…", Kind::Secondary)
                        .clicked
                    {
                        import = true;
                    }
                    if let Some((id, _)) = &custom_id
                        && mine.iter().any(|d| d.id == *id)
                        && f.button("canvas/guides/compose-delete", "Delete", Kind::Secondary)
                            .clicked
                    {
                        forget = Some(id.clone());
                    }
                });
                if make {
                    f.close();
                    crate::shell::compose_ui::open(s);
                }
                if import {
                    crate::shell::compose_ui::import(s);
                }
                if let Some(id) = forget {
                    crate::shell::compose_ui::delete(s, &id);
                    s.tooling.guides.composition.preset = "off".into();
                    s.tooling.guides.composition.custom = None;
                }
                if !s.composer.open && !s.composer.note.is_empty() {
                    let n = s.composer.note.clone();
                    let l = f.lay_out(&n, &Style::body(12.0, subtle()).weight(600), Some(iw));
                    let r = f.alloc(0.0, l.height);
                    f.put_text(&l, r.x, r.y);
                }
                let tl = &mut s.tooling;
                let mut fx = tl.guides.composition.flip_x;
                if f.toggle("canvas/guides/flip-x", "Flip across", &mut fx)
                    .changed
                {
                    tl.guides.composition.flip_x = fx;
                }
                let mut fy = tl.guides.composition.flip_y;
                if f.toggle("canvas/guides/flip-y", "Flip down", &mut fy)
                    .changed
                {
                    tl.guides.composition.flip_y = fy;
                }
            }
            if tab == 4 {
                let tl = &mut s.tooling;
                // drawing assistants: add one (the next kind each click), each one's strength
                // and its removal
                // (the canvas's size, as the guides last knew it)
                let (cw, ch) = if size.0 == 0 {
                    (1920.0, 1080.0)
                } else {
                    (size.0 as f32, size.1 as f32)
                };
                let mut add: Option<usize> = None;
                if tl.guides.assistants.len() < super::assistants::MAX {
                    // (as many to a row as fit the card: the names are of different lengths)
                    let gap = f.theme().gap;
                    let mut rows: Vec<Vec<usize>> = Vec::new();
                    let mut used = f32::INFINITY;
                    for (k, (_, name)) in super::assistants::KINDS.iter().enumerate() {
                        let bw = crate::shell::kit::pill_width(f, &format!("+ {name}"));
                        if used + gap + bw > iw {
                            rows.push(Vec::new());
                            used = -gap;
                        }
                        used += gap + bw;
                        if let Some(r) = rows.last_mut() {
                            r.push(k);
                        }
                    }
                    for row in rows {
                        f.row(34.0, |f| {
                            for k in row {
                                let name = super::assistants::KINDS[k].1;
                                if f.button(
                                    &format!("canvas/guides/add-{k}"),
                                    &format!("+ {name}"),
                                    Kind::Secondary,
                                )
                                .clicked
                                {
                                    add = Some(k);
                                }
                            }
                        });
                    }
                }
                if let Some(k) = add {
                    let kind = super::assistants::KINDS[k].0;
                    tl.guides.assistants.push(super::assistants::new_assistant(
                        kind,
                        cw.max(1.0),
                        ch.max(1.0),
                    ));
                }
                let mut drop: Option<usize> = None;
                for (i, a) in tl.guides.assistants.iter_mut().enumerate() {
                    let name = super::assistants::KINDS
                        .iter()
                        .find(|(id, _)| *id == a.kind)
                        .map_or("Assistant", |(_, n)| *n);
                    label(
                        f,
                        &format!("{name}: snap strength"),
                        &format!("{}%", (a.strength * 100.0).round()),
                    );
                    let mut v = a.strength;
                    if f.slider(&format!("canvas/guides/assist-{i}"), &mut v, 0.0, 1.0, iw)
                        .changed
                    {
                        a.strength = (v * 20.0).round() / 20.0;
                    }
                    if f.button(
                        &format!("canvas/guides/assist-{i}-remove"),
                        &format!("Remove {name}"),
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        drop = Some(i);
                    }
                }
                if let Some(i) = drop {
                    tl.guides.assistants.remove(i);
                }
            }
            if tab == 5 {
                let tl = &mut s.tooling;
                // light sources: shown or not, and their card (the preset in use, if one)
                label(f, "Light sources", &{
                    let l = &tl.guides.lighting;
                    if l.lamps.is_empty() {
                        "none".to_string()
                    } else if !l.preset.is_empty() {
                        l.preset.clone()
                    } else if l.cel {
                        "Cel".to_string()
                    } else {
                        "Smooth".to_string()
                    }
                });
                let mut lit = tl.guides.lighting.show;
                let mut open_lights = false;
                if f.toggle(
                    "canvas/guides/lights",
                    "Show the light and its shading",
                    &mut lit,
                )
                .changed
                {
                    tl.guides.lighting.show = lit;
                    // (none yet: the card adds one)
                    open_lights = lit && tl.guides.lighting.lamps.is_empty();
                }
                f.row(34.0, |f| {
                    if f.button(
                        "canvas/guides/lights-open",
                        crate::shell::engine::light_guide::OPEN,
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        open_lights = true;
                    }
                });
                if open_lights {
                    s.actions.push(Action::Other(
                        crate::shell::engine::light_guide::OPEN.into(),
                    ));
                }
            }
            f.rule();
            let tl = &mut s.tooling;
            // guide sets: these guides kept under a name, put back with a click
            let mut act: Option<String> = None;
            f.row(34.0, |f| {
                if f.button("canvas/guides/save-set", "Save as a set", Kind::Secondary)
                    .clicked
                {
                    act = Some(crate::shell::engine::guide_sets::SAVE.into());
                }
            });
            for (i, g) in s.guide_sets.iter().enumerate() {
                f.row(34.0, |f| {
                    if f.button(&format!("canvas/guides/set-{i}"), &g.name, Kind::Secondary)
                        .clicked
                    {
                        act = Some(format!("{}{i}", crate::shell::engine::guide_sets::LOAD));
                    }
                    if f.button(&format!("canvas/guides/set-del-{i}"), "✕", Kind::Ghost)
                        .clicked
                    {
                        act = Some(format!("{}{i}", crate::shell::engine::guide_sets::DELETE));
                    }
                });
            }
            if let Some(a) = act {
                s.actions.push(Action::Other(a));
            }
            // moving them; drawing assist on this layer
            let mut mv = tl.move_guides;
            if f.toggle(
                "canvas/guides/move",
                "Move guides (drag their points)",
                &mut mv,
            )
            .changed
            {
                tl.move_guides = mv;
            }
            let mut assist = tl.assist.contains(&layer);
            if f.toggle(
                "canvas/guides/assist",
                "Guide snap on this layer",
                &mut assist,
            )
            .changed
                && layer != 0
            {
                tl.assist.retain(|l| *l != layer);
                if assist {
                    tl.assist.push(layer);
                }
            }
            if f.button("canvas/guides/centre", "Centre guides", Kind::Secondary)
                .clicked
            {
                s.actions.push(Action::Other("Guides: centre".into()));
            }
            // (how tall it all is, for the next pass)
            let used = f.remaining().y - top;
            f.set_value(CONTENT, used.max(60.0));
        });
    });
}

/// Liquify's size, strength, mode, distortion, momentum and pressure (the current app's).
fn liquify_settings(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    let w = 300.0;
    f.popup_fit(SETTINGS, x, y, w, 470.0, ROUND, 16.0, 1.0, |f| {
        let t = f.theme();
        let iw = w - 32.0;
        let label = |f: &mut Frame, text: &str, value: &str| {
            let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
            let vl = f.lay_out(value, &Style::body(13.0, subtle()).weight(600), None);
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.put_text(&vl, r.right() - vl.width, r.y);
        };
        f.heading("Liquify settings");
        let tl = &mut s.tooling;
        label(f, "Size", &format!("{}", tl.liquify_size.round()));
        let mut v = tl.liquify_size;
        if f.slider("canvas/settings/liquify-size", &mut v, 10.0, 200.0, iw)
            .changed
        {
            tl.liquify_size = (v / 2.0).round() * 2.0;
        }
        label(
            f,
            "Strength",
            &format!("{}%", (tl.liquify_strength * 100.0).round()),
        );
        let mut v = tl.liquify_strength;
        if f.slider("canvas/settings/liquify-strength", &mut v, 0.1, 1.0, iw)
            .changed
        {
            tl.liquify_strength = (v / 0.05).round() * 0.05;
        }
        // the mode: icon tiles, two rows of four
        let names: Vec<&str> = super::LIQUIFY_MODES.iter().map(|(_, n)| *n).collect();
        for (row, names) in names.chunks(4).enumerate() {
            let at = row * 4;
            let mut picked = if (at..at + names.len()).contains(&tl.liquify_mode) {
                tl.liquify_mode - at
            } else {
                usize::MAX
            };
            let tiles: Vec<(&str, &str)> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (LIQUIFY_ICONS[(at + i).min(LIQUIFY_ICONS.len() - 1)], *n))
                .collect();
            if f.icon_tabs(
                &format!("canvas/settings/liquify-mode-{row}"),
                &tiles,
                &mut picked,
                &[],
            )
            .changed
            {
                tl.liquify_mode = picked + at;
            }
        }
        let mode = super::LIQUIFY_MODES[tl.liquify_mode.min(7)].0;
        if mode != "push" && mode != "reconstruct" {
            label(
                f,
                "Distortion",
                &format!("{}%", (tl.liquify_distortion * 100.0).round()),
            );
            let mut v = tl.liquify_distortion;
            if f.slider("canvas/settings/liquify-distortion", &mut v, 0.0, 1.0, iw)
                .changed
            {
                tl.liquify_distortion = (v / 0.05).round() * 0.05;
            }
        }
        label(
            f,
            "Momentum",
            &format!("{}%", (tl.liquify_momentum * 100.0).round()),
        );
        let mut v = tl.liquify_momentum;
        if f.slider("canvas/settings/liquify-momentum", &mut v, 0.0, 1.0, iw)
            .changed
        {
            tl.liquify_momentum = (v / 0.05).round() * 0.05;
        }
        let mut on = tl.liquify_pressure;
        if f.toggle("canvas/settings/liquify-pressure", "Pressure", &mut on)
            .changed
        {
            tl.liquify_pressure = on;
        }
    });
}

/// The Transform tool's buttons (the current app's transform options): a quarter turn, the
/// flips, Distort and Warp, Reset, and keep or let go.
fn transform_settings(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    use crate::shell::view::MoveShape;
    let w = 420.0;
    let shape = s.tooling.transform.map(|b| b.shape);
    f.popup_fit(SETTINGS, x, y, w, 690.0, ROUND, 16.0, 1.0, |f| {
        f.heading("Transform");
        let push = |s: &mut State, a: &str| s.actions.push(Action::Other(a.into()));
        // a warp being made: its own settings
        if s.tooling.warp.is_some() {
            warp_settings(f, s);
            return;
        }
        // two tabs: its size, angle and flips; and the warps that bend it
        let mut xtab = f.value(XF_TAB, 0.0) as usize;
        if f.icon_tabs("canvas/settings/xf-tabs", &XF_TABS, &mut xtab, &[])
            .changed
        {
            f.set_value(XF_TAB, xtab as f32);
        }
        if xtab == 0 {
            // its size and angle, typed (several layers picked: they all go)
            if let Some(b) = s.tooling.transform {
                let t = f.theme();
                let (sx, sy, ang) = super::decompose(b.m);
                let [x0, y0, x1, y1] = b.rect;
                let now = [
                    format!("{}", ((x1 - x0) * sx.abs()).round()),
                    format!("{}", ((y1 - y0) * sy.abs()).round()),
                    format!("{:.1}", ang.to_degrees()),
                ];
                let n = s.tooling.transform_layers.len().max(1);
                if n > 1 {
                    let l = f.lay_out(
                        &format!("{n} layers together"),
                        &Style::body(12.0, subtle()).weight(600),
                        None,
                    );
                    let r = f.alloc(0.0, l.height);
                    f.put_text(&l, r.x, r.y);
                }
                for (k, label) in ["Width (px)", "Height (px)", "Angle (°)"]
                    .into_iter()
                    .enumerate()
                {
                    let name = format!("canvas/settings/xf-typed/{k}");
                    let mut v = std::mem::take(&mut s.tooling.xf_typed[k]);
                    if !f.has_focus(&name) {
                        v = now[k].clone();
                    }
                    let row = f.alloc(0.0, t.control_height);
                    let l = f.lay_out(label, &Style::body(13.0, t.ink).weight(600), None);
                    f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
                    let fw = 110.0;
                    let mut typed = false;
                    f.row_in(Rect::new(row.right() - fw, row.y, fw, row.h), 0.0, |f| {
                        typed = f.text_field(&name, &mut v, "", fw).changed;
                    });
                    let enter = f.has_focus(&name)
                        && (f.take_key("Return", false) || f.take_key("KP_Enter", false));
                    if (typed || enter) && v.trim().parse::<f32>().is_ok() {
                        // (a side typed: the other as it is now)
                        let act = match k {
                            0 => format!("{}{} {}", super::XF_SIZE, v.trim(), now[1]),
                            1 => format!("{}{} {}", super::XF_SIZE, now[0], v.trim()),
                            _ => format!("{}{}", super::XF_ANGLE, v.trim()),
                        };
                        if enter {
                            f.unfocus();
                        }
                        push(s, &act);
                    }
                    s.tooling.xf_typed[k] = v;
                }
                let mut sharp = s.tooling.xf_nearest;
                if f.toggle(
                    "canvas/settings/xf-sharp",
                    "Sharp edges (no smoothing)",
                    &mut sharp,
                )
                .changed
                {
                    push(s, super::XF_SHARP);
                }
            }
            if f.button("canvas/settings/xf-fit", "Fit to canvas", Kind::Secondary)
                .clicked
            {
                push(s, super::XF_FIT);
            }
        }
        if xtab == 1 {
            // the warps that bend it on a grid of their own (one row: the card is full)
            // distort and the 4×4 warp, then the warps with grids of their own (in rows of
            // small buttons: the card is full)
            let row = f.alloc(0.0, 34.0);
            let half = (row.w - 6.0) / 2.0;
            for (k, (name, label, act, on)) in [
                (
                    "distort",
                    "Distort",
                    "Transform: distort",
                    matches!(shape, Some(MoveShape::Distort(_))),
                ),
                (
                    "warp",
                    "Warp (4×4)",
                    "Transform: warp",
                    matches!(shape, Some(MoveShape::Warp(_))),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let pr = Rect::new(row.x + k as f32 * (half + 6.0), row.y, half, row.h);
                let kind = if on { Kind::Primary } else { Kind::Secondary };
                if crate::shell::kit::pill(
                    f,
                    &format!("canvas/settings/xf-{name}"),
                    pr,
                    label,
                    kind,
                    true,
                ) {
                    push(s, act);
                }
            }
            let row = f.alloc(0.0, 34.0);
            let bw = (row.w - 12.0) / 3.0;
            for (k, (name, label, act)) in [
                ("mesh", "Mesh", super::warps::MESH),
                ("puppet", "Puppet", super::warps::PUPPET),
                ("perspective", "Perspective", super::warps::PERSPECTIVE),
            ]
            .into_iter()
            .enumerate()
            {
                let pr = Rect::new(row.x + k as f32 * (bw + 6.0), row.y, bw, row.h);
                let wid = format!("canvas/settings/xf-{name}");
                if crate::shell::kit::pill(f, &wid, pr, label, Kind::Secondary, true) {
                    push(s, act);
                }
                f.tooltip(
                    krayumi_ui::ui::id(&wid),
                    match name {
                        "mesh" => "Mesh warp: a grid you choose, with handles",
                        "puppet" => "Puppet warp: pins that bend it",
                        _ => "Perspective warp: planes pulled to a new perspective",
                    },
                    pr,
                );
            }
        }
        for (name, label, kind) in [
            ("turn", "Turn 90°", Kind::Secondary),
            ("flip-h", "Flip horizontally", Kind::Secondary),
            ("flip-v", "Flip vertically", Kind::Secondary),
            ("reset", "Reset", Kind::Secondary),
            ("done", "Done", Kind::Primary),
            ("cancel", "Cancel", Kind::Ghost),
        ] {
            // (the turn and flips on the Size tab; Reset, Done, Cancel on both)
            if xtab != 0 && matches!(name, "turn" | "flip-h" | "flip-v") {
                continue;
            }
            if f.button(&format!("canvas/settings/xf-{name}"), label, kind)
                .clicked
            {
                push(
                    s,
                    match name {
                        "turn" => "Transform: turn 90",
                        "flip-h" => "Flip horizontally",
                        "flip-v" => "Flip vertically",
                        "reset" => "Transform: reset",
                        "done" => "Transform: commit",
                        _ => "Escape",
                    },
                );
            }
        }
    });
}

/// The selection tools' settings (the current app's selection options): the mode, the
/// Select tool's shape, the magic wand's tolerance, Colour range and All layers, and what
/// feather and grow do.
fn selection_settings(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    let w = 320.0;
    let wand = s.tool == Tool::Wand;
    let h = if wand { 556.0 } else { 426.0 };
    f.popup_fit(SETTINGS, x, y, w, h, ROUND, 16.0, 1.0, |f| {
        let t = f.theme();
        let iw = w - 32.0;
        let label = |f: &mut Frame, text: &str, value: &str| {
            let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
            let vl = f.lay_out(value, &Style::body(13.0, subtle()).weight(600), None);
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.put_text(&vl, r.right() - vl.width, r.y);
        };
        f.heading("Selection settings");
        let tl = &mut s.tooling;
        let mut mode = tl.select_mode as usize;
        if f.tabs(
            "canvas/settings/select-mode",
            &["New", "Add", "Subtract", "Intersect"],
            &mut mode,
        )
        .changed
        {
            tl.select_mode = mode as u8;
        }
        if s.tool == Tool::Select {
            let mut shape = tl.ellipse as usize;
            if f.tabs(
                "canvas/settings/select-shape",
                &["Rectangle", "Ellipse"],
                &mut shape,
            )
            .changed
            {
                tl.ellipse = shape == 1;
            }
        }
        if wand {
            label(
                f,
                "Tolerance",
                &format!("{}%", (tl.wand_tolerance * 100.0).round()),
            );
            let mut v = tl.wand_tolerance;
            if f.slider("canvas/settings/wand-tolerance", &mut v, 0.0, 0.6, iw)
                .changed
            {
                tl.wand_tolerance = (v / 0.02).round() * 0.02;
            }
            let mut range = !tl.wand_contiguous;
            if f.toggle("canvas/settings/wand-range", "Colour range", &mut range)
                .changed
            {
                tl.wand_contiguous = !range;
            }
            let mut all = tl.wand_all_layers;
            if f.toggle("canvas/settings/wand-all", "All layers", &mut all)
                .changed
            {
                tl.wand_all_layers = all;
            }
            // the area the reference's lines close round (the Fill's gaps), whatever colour
            let mut lines = tl.wand_lines_ref;
            if f.toggle(
                "canvas/settings/wand-lines",
                "Lines from reference",
                &mut lines,
            )
            .changed
            {
                tl.wand_lines_ref = lines;
            }
        }
        label(f, "Feather", &format!("{} px", tl.feather_px.round()));
        let mut v = tl.feather_px;
        if f.slider("canvas/settings/feather", &mut v, 2.0, 80.0, iw)
            .changed
        {
            tl.feather_px = v.round();
        }
        label(f, "Grow / shrink", &format!("{} px", tl.grow_px.round()));
        let mut v = tl.grow_px;
        if f.slider("canvas/settings/grow", &mut v, 1.0, 100.0, iw)
            .changed
        {
            tl.grow_px = v.round();
        }
        if f.button(
            "canvas/settings/select-colour",
            "Select colour",
            Kind::Secondary,
        )
        .clicked
        {
            s.actions.push(Action::Other("Select colour".into()));
        }
        if f.button(
            "canvas/settings/layer-contents",
            "Layer contents",
            Kind::Secondary,
        )
        .clicked
        {
            s.actions
                .push(Action::Other("Select layer contents".into()));
        }
        // each selection fills with the colour as it's made (the current app's)
        let mut fill = s.tooling.select_fill;
        if f.toggle("canvas/settings/select-fill", "Colour fill", &mut fill)
            .changed
        {
            s.tooling.select_fill = fill;
        }
    });
}

/// After a stroke snaps to a shape (Snap shapes), its other forms beside the shape
/// The Edit shape bar's Edit: the shape moved and turned by dragging it, not drawn over.
pub const EDIT_LABEL: &str = "Move";
pub const EDIT_ACTION: &str = "Shape: edit";

/// (the current app's Edit shape bar): Straight / Curved for one with corners, and Ellipse /
/// Circle, Rectangle / Square, Triangle / Even triangle, Line / Line at 15°. The one now
/// shows picked; a click draws the shape again that way (one step).
fn shape_bar(f: &mut Frame, card: Rect, s: &mut State) {
    use crate::shell::engine::quickshape;
    if s.tool != Tool::Brush {
        return;
    }
    let Some(sh) = s.tooling.shape_now.clone() else {
        return;
    };
    // (the other kinds it could be first, a thin line after them)
    let (mut choices, kinds) = quickshape::all_bar_choices(
        &sh,
        s.tooling.shape_kept.as_ref(),
        s.tooling.shape_solid,
        &s.tooling.shape_alts,
    );
    // (and Edit last: on, a drag on the outline turns and sizes it, anywhere else moves it)
    let edit_at = choices.len();
    choices.push((EDIT_LABEL, EDIT_ACTION, s.tooling.shape_moving));
    let split_kinds = (kinds > 0 && kinds < choices.len()).then_some(kinds);
    if choices.is_empty() {
        return;
    }
    let t = f.theme();
    let title = f.lay_out("Edit shape", &Style::body(13.0, subtle()).weight(700), None);
    let pw: Vec<f32> = choices
        .iter()
        .map(|c| crate::shell::kit::pill_width(f, c.0) - 8.0)
        .collect();
    // (a thin line between the two pairs)
    // (a thin line before the loose / perfect pair, when there are choices before it)
    let split = choices
        .iter()
        .position(|c| c.1 == "Shape: free")
        .filter(|&i| i > 0);
    let pairs = split.is_some();
    // (and one before the 3D form, Flat first when there is one)
    let split3d = choices
        .iter()
        .position(|c| c.1 == "Shape: flat" || c.1 == "Shape: solid")
        .filter(|&i| i > 0);
    let h = 44.0;
    let w = 16.0
        + title.width
        + 12.0
        + pw.iter().sum::<f32>()
        + 4.0 * (choices.len() as f32 - 1.0)
        + if pairs { 13.0 } else { 0.0 }
        + if split3d.is_some() { 13.0 } else { 0.0 }
        + if split_kinds.is_some() && split_kinds != split && split_kinds != split3d {
            13.0
        } else {
            0.0
        }
        + 13.0
        + 6.0;
    let ui = crate::shell::canvas::labels_room(card);
    // (beside the shape it edits, #1128: over it, or under it when there's no room above;
    // kept inside the canvas)
    let pts: Vec<(f32, f32)> = quickshape::handles(&sh)
        .into_iter()
        .map(|p| s.view.to_screen(card.inset(12.0), p.0, p.1))
        .collect();
    let (x, y) = if pts.is_empty() {
        (ui.x + (ui.w - w) / 2.0, ui.y + 14.0)
    } else {
        let (x0, x1) = pts
            .iter()
            .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = pts
            .iter()
            .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        let gap = 28.0;
        let above = y0 - gap - h;
        let y = if above >= ui.y + 8.0 { above } else { y1 + gap };
        let x = (x0 + x1) / 2.0 - w / 2.0;
        (
            x.min(ui.right() - w - 8.0).max(ui.x + 8.0),
            y.min(ui.bottom() - h - 8.0).max(ui.y + 8.0),
        )
    };
    let r = Rect::new(x, y, w, h);
    s.canvas_ui.push(r);
    crate::shell::kit::glass(f, r, r.h / 2.0);
    // Move on: what a drag does now, under the bar
    if s.tooling.shape_moving {
        let hint = f.lay_out(
            "Drag to move it · drag its outline to turn and size it · Esc to draw",
            &Style::body(12.5, t.ink).weight(600),
            None,
        );
        let hr = Rect::new(
            r.x + (r.w - hint.width - 24.0) / 2.0,
            r.bottom() + 8.0,
            hint.width + 24.0,
            hint.height + 12.0,
        );
        s.canvas_ui.push(hr);
        crate::shell::kit::glass(f, hr, hr.h / 2.0);
        f.put_text(&hint, hr.x + 12.0, hr.y + 6.0);
    }
    f.put_text(&title, r.x + 16.0, r.y + (h - title.height) / 2.0);
    let mut bx = r.x + 16.0 + title.width + 12.0;
    for (i, ((name, action, on), bw)) in choices.iter().zip(&pw).enumerate() {
        if split == Some(i) || split3d == Some(i) || split_kinds == Some(i) || i == edit_at {
            f.put(Quad::rect(bx + 2.0, r.y + 12.0, 1.0, 20.0, t.line));
            bx += 9.0;
        }
        let b = Rect::new(bx, r.y + 6.0, *bw, 32.0);
        let kind = if *on { Kind::Primary } else { Kind::Ghost };
        // (Edit goes on and off; the others are picked)
        if crate::shell::kit::pill(f, &format!("canvas/shape-bar/{i}"), b, name, kind, true)
            && (!on || i == edit_at)
        {
            s.actions.push(Action::Other((*action).to_string()));
        }
        bx += bw + 4.0;
    }
}

/// Manga panels being cut: each panel's outline (the picked one stronger) and the cut or
/// move being dragged.
fn panels_frame(f: &mut Frame, card: Rect, s: &mut State) {
    use crate::shell::engine::panels::Drag;
    let ui = &s.panels_ui;
    if !ui.open || !ui.cutting || ui.shown.is_empty() {
        return;
    }
    let t = f.theme();
    let inner = card.inset(12.0);
    let v = s.view;
    let to = |p: (f32, f32)| v.to_screen(inner, p.0, p.1);
    let blue = [0.18, 0.45, 0.95, 0.9];
    for (i, poly) in ui.shown.iter().enumerate() {
        let w = if i == ui.picked { 3.0 } else { 1.5 };
        for k in 0..poly.len() {
            let (a, b) = (to(poly[k]), to(poly[(k + 1) % poly.len()]));
            f.put(Quad::segment(a, b, w, blue));
        }
    }
    match ui.drag {
        Some(Drag::New(a, b)) => {
            f.put(Quad::segment(to(a), to(b), 3.0, t.ink));
            f.put(Quad::segment(to(a), to(b), 1.2, [1.0, 1.0, 1.0, 0.95]));
        }
        Some(Drag::Move(_, a, b)) => {
            f.put(Quad::segment(to(a), to(b), 2.0, blue));
        }
        None => {}
    }
}

/// View › Trim and bleed (#403): the printed page's trim line (where it's cut) inside the
/// bleed (the paint past it, to the canvas's edge), and the safe area inside that, which
/// words and faces should stay in.
fn trim_marks(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.settings.trim_guides {
        return;
    }
    let inner = card.inset(12.0);
    let v = s.view;
    let to = |p: (f32, f32)| v.to_screen(inner, p.0, p.1);
    let (w, h) = (v.doc_w as f32, v.doc_h as f32);
    let px = |mm: f32| mm / 25.4 * s.dpi() as f32;
    let (bleed, safe) = (
        px(s.settings.bleed_mm.clamp(0.0, 50.0)),
        px(s.settings.safe_mm.clamp(0.0, 50.0)),
    );
    let boxes = [
        (bleed, [0.86, 0.16, 0.16, 0.9], 1.5),
        (bleed + safe, [0.18, 0.45, 0.95, 0.75], 1.0),
    ];
    for (inset, colour, width) in boxes {
        if 2.0 * inset >= w.min(h) {
            continue;
        }
        let c = [
            (inset, inset),
            (w - inset, inset),
            (w - inset, h - inset),
            (inset, h - inset),
        ];
        for k in 0..4 {
            f.put(Quad::segment(to(c[k]), to(c[(k + 1) % 4]), width, colour));
        }
    }
}

/// The crop frame over the canvas, while it's up: the page outside it shaded, its edges,
/// thirds, corner handles and the turn handle; and its bar at the top of the canvas.
fn crop_frame(f: &mut Frame, card: Rect, s: &mut State) {
    use crate::shell::engine::crop::{self, ASPECTS};
    let Some(fr) = s.tooling.crop.clone() else {
        return;
    };
    let t = f.theme();
    let inner = card.inset(12.0);
    let v = s.view;
    let to = |p: (f32, f32)| v.to_screen(inner, p.0, p.1);
    let c = fr.corners().map(to);
    // the page outside: shaded (four bands round the frame's box, then its own edges)
    let shade = [0.09, 0.09, 0.1, 0.45];
    let (x0, y0) = c
        .iter()
        .fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = c
        .iter()
        .fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    for r in [
        Rect::new(card.x, card.y, card.w, (y0 - card.y).max(0.0)),
        Rect::new(card.x, y1, card.w, (card.bottom() - y1).max(0.0)),
        Rect::new(card.x, y0, (x0 - card.x).max(0.0), y1 - y0),
        Rect::new(x1, y0, (card.right() - x1).max(0.0), y1 - y0),
    ] {
        if r.w > 0.0 && r.h > 0.0 {
            f.put(Quad::rect(r.x, r.y, r.w, r.h, shade));
        }
    }
    let white = [1.0, 1.0, 1.0, 0.95];
    // (dark with a light core: it shows on paper and on paint alike)
    for k in 0..4 {
        f.put(Quad::segment(c[k], c[(k + 1) % 4], 4.0, t.ink));
        f.put(Quad::segment(c[k], c[(k + 1) % 4], 1.5, white));
    }
    // thirds
    let lerp =
        |a: (f32, f32), b: (f32, f32), u: f32| (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
    for u in [1.0 / 3.0, 2.0 / 3.0] {
        f.put(Quad::segment(
            lerp(c[0], c[1], u),
            lerp(c[3], c[2], u),
            1.0,
            [1.0, 1.0, 1.0, 0.5],
        ));
        f.put(Quad::segment(
            lerp(c[0], c[3], u),
            lerp(c[1], c[2], u),
            1.0,
            [1.0, 1.0, 1.0, 0.5],
        ));
    }
    for p in c.iter().chain(
        [
            lerp(c[0], c[1], 0.5),
            lerp(c[1], c[2], 0.5),
            lerp(c[2], c[3], 0.5),
            lerp(c[3], c[0], 0.5),
        ]
        .iter(),
    ) {
        f.put(
            Quad::rect(p.0 - 6.0, p.1 - 6.0, 12.0, 12.0, white)
                .radius(3.0)
                .border(1.5, t.coral),
        );
    }
    let th = to(fr.turn_handle(v.zoom));
    f.put(Quad::segment(lerp(c[0], c[1], 0.5), th, 1.5, t.ink));
    f.put(
        Quad::rect(th.0 - 8.0, th.1 - 8.0, 16.0, 16.0, t.coral)
            .radius(8.0)
            .border(2.0, white),
    );
    // the bar
    let h = 44.0;
    let (ow, oh) = fr.out_size();
    let mut bar_w = 0.0f32;
    let title = f.lay_out("Crop", &Style::body(13.0, subtle()).weight(700), None);
    bar_w += 16.0 + title.width + 12.0;
    let shape_label = format!("Shape: {}", ASPECTS.get(fr.aspect).map_or("Free", |a| a.0));
    let resample_label = if fr.resample.is_some() {
        "Resample: on"
    } else {
        "Resample: off"
    };
    let size_label = format!("{ow} × {oh}");
    let labels = [shape_label.as_str(), resample_label, "Crop", "Cancel"];
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| crate::shell::kit::pill_width(f, l) - 8.0)
        .collect();
    let size_l = f.lay_out(&size_label, &Style::body(13.0, t.ink).weight(600), None);
    let field_w = 64.0;
    bar_w += 70.0
        + field_w
        + 12.0
        + widths.iter().sum::<f32>()
        + 4.0 * 4.0
        + size_l.width.max(2.0 * field_w + 20.0)
        + 16.0;
    let ui = crate::shell::canvas::labels_room(card);
    let r = Rect::new(ui.x + (ui.w - bar_w) / 2.0, ui.y + 14.0, bar_w, h);
    s.canvas_ui.push(r);
    crate::shell::kit::glass(f, r, r.h / 2.0);
    f.put_text(&title, r.x + 16.0, r.y + (h - title.height) / 2.0);
    let mut x = r.x + 16.0 + title.width + 12.0;
    // the angle, typed
    let al = f.lay_out("Angle", &Style::body(13.0, subtle()).weight(600), None);
    f.put_text(&al, x, r.y + (h - al.height) / 2.0);
    x += 70.0 - 20.0;
    let mut typed = fr.typed.clone();
    let name = "canvas/crop/angle";
    if !f.has_focus(name) {
        typed[0] = format!("{:.1}°", fr.angle);
    }
    let mut angle_changed = false;
    f.row_in(Rect::new(x, r.y + 4.0, field_w, 36.0), 0.0, |f| {
        angle_changed = f.text_field(name, &mut typed[0], "0", field_w).changed;
    });
    if angle_changed && let Ok(a) = typed[0].trim().trim_end_matches('°').trim().parse::<f32>() {
        s.actions.push(Action::Other(format!("{}{a}", crop::ANGLE)));
    }
    x += field_w + 12.0;
    // the shape (a click: the next one), Resample and its size
    let mut bx = x;
    let pill = |f: &mut Frame, i: usize, bx: &mut f32, kind: Kind| -> bool {
        let b = Rect::new(*bx, r.y + 6.0, widths[i], 32.0);
        *bx += widths[i] + 4.0;
        crate::shell::kit::pill(f, &format!("canvas/crop/{i}"), b, labels[i], kind, true)
    };
    if pill(f, 0, &mut bx, Kind::Ghost) {
        s.actions.push(Action::Other(format!(
            "{}{}",
            crop::ASPECT,
            (fr.aspect + 1) % ASPECTS.len()
        )));
    }
    if pill(
        f,
        1,
        &mut bx,
        if fr.resample.is_some() {
            Kind::Primary
        } else {
            Kind::Ghost
        },
    ) {
        s.actions.push(Action::Other(if fr.resample.is_some() {
            crop::RESAMPLE.to_string()
        } else {
            format!("{} {ow} {oh}", crop::RESAMPLE)
        }));
    }
    if fr.resample.is_some() {
        // the new canvas's pixels, typed
        for (k, val) in [(1usize, ow), (2, oh)] {
            let name = format!("canvas/crop/size/{k}");
            if !f.has_focus(&name) {
                typed[k] = val.to_string();
            }
            let mut ch = false;
            f.row_in(Rect::new(bx, r.y + 4.0, field_w, 36.0), 0.0, |f| {
                ch = f.text_field(&name, &mut typed[k], "", field_w).changed;
            });
            bx += field_w + if k == 1 { 20.0 } else { 4.0 };
            if ch {
                let w: u32 = typed[1].trim().parse().unwrap_or(ow);
                let hh: u32 = typed[2].trim().parse().unwrap_or(oh);
                s.actions
                    .push(Action::Other(format!("{} {w} {hh}", crop::RESAMPLE)));
            }
        }
    } else {
        f.put_text(&size_l, bx, r.y + (h - size_l.height) / 2.0);
        bx += size_l.width.max(2.0 * field_w + 20.0) + 4.0;
    }
    if pill(f, 2, &mut bx, Kind::Primary) {
        s.actions.push(Action::Other(crop::APPLY.into()));
    }
    if pill(f, 3, &mut bx, Kind::Ghost) {
        s.actions.push(Action::Other(crop::CANCEL.into()));
    }
    if let Some(fr) = s.tooling.crop.as_mut() {
        fr.typed = typed;
    }
}

/// The motion path (S23-T01), while the motion card is open: the line the layer travels,
/// a dot on each frame (close dots: slow, far apart: fast), the keys (the one on this
/// frame filled) and the handles where it bends. Drags on them are `motion::path_pointer`'s.
fn motion_path(f: &mut Frame, card: Rect, s: &mut State) {
    use crate::shell::engine::motion;
    pivot_mark(f, card, s);
    let (Some(layer), Some((al, anchor))) = (s.motion_ui, s.motion_anchor) else {
        return;
    };
    if al != layer {
        return;
    }
    let Some(keys) = s.motion.get(&layer) else {
        return;
    };
    let t = f.theme();
    let inner = card.inset(12.0);
    let v = s.view;
    let to = |p: (f32, f32)| v.to_screen(inner, p.0, p.1);
    // (where its parents carry it: S23-T08)
    let pv = motion::path_view_shown(s, layer, keys, anchor);
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let inside =
        |p: (f32, f32)| p.0 >= clip[0] && p.0 <= clip[2] && p.1 >= clip[1] && p.1 <= clip[3];
    let white = [1.0, 1.0, 1.0, 0.95];
    let path_c = [0.27, 0.45, 0.95, 1.0];
    // the line (dark with a light core: it shows on paper and on paint alike)
    for w in pv.line.windows(2) {
        let (a, b) = (to(w[0]), to(w[1]));
        if inside(a) || inside(b) {
            f.put(Quad::segment(a, b, 4.0, alpha(t.ink, 0.55)));
            f.put(Quad::segment(a, b, 2.0, path_c));
        }
    }
    // a tick on each frame
    for p in pv.ticks.iter().map(|p| to(*p)).filter(|p| inside(*p)) {
        f.put(
            Quad::rect(p.0 - 3.0, p.1 - 3.0, 6.0, 6.0, white)
                .radius(3.0)
                .border(1.5, path_c),
        );
    }
    // the handles
    for (_, kp, hin, hout) in &pv.handles {
        let kp = to(*kp);
        for h in [hin, hout].into_iter().flatten() {
            let h = to(*h);
            f.put(Quad::segment(kp, h, 1.5, alpha(t.ink, 0.8)));
            f.put(
                Quad::rect(h.0 - 5.0, h.1 - 5.0, 10.0, 10.0, path_c)
                    .radius(5.0)
                    .border(1.5, white),
            );
        }
    }
    // the keys
    for (frame, p) in &pv.keys {
        let p = to(*p);
        if !inside(p) {
            continue;
        }
        let here = *frame == s.frame;
        f.put(
            Quad::rect(
                p.0 - 7.0,
                p.1 - 7.0,
                14.0,
                14.0,
                if here { t.coral } else { white },
            )
            .radius(3.0)
            .border(2.0, t.coral),
        );
    }
    // where the layer is now
    let now = motion::motion_at(keys, s.frame);
    let p = to((anchor.0 + now.dx, anchor.1 + now.dy));
    if inside(p) {
        f.put(Quad::segment(
            (p.0 - 9.0, p.1),
            (p.0 + 9.0, p.1),
            2.0,
            t.coral,
        ));
        f.put(Quad::segment(
            (p.0, p.1 - 9.0),
            (p.0, p.1 + 9.0),
            2.0,
            t.coral,
        ));
    }
}

/// A warp's marks on the canvas: a mesh's lines (its cells' edges, as they bend), its
/// points, and the picked point's handles; a puppet's mesh (faint) and its pins (the picked
/// one filled); a perspective warp's planes and their corners.
fn warp_marks(
    pen: &mut Pen<'_, '_>,
    to: &impl Fn((f32, f32)) -> (f32, f32),
    w: &super::warps::WarpEdit,
    _zoom: f32,
) {
    use super::warps::WarpKind;
    let g = &w.grid;
    let node = |c: usize, r: usize| g.nodes[r * (g.cols + 1) + c];
    let faint = alpha(ACCENT, 0.35);
    match &w.kind {
        WarpKind::Mesh(m) => {
            // the control grid's lines through the fine grid
            let (sc, sr) = (g.cols / m.cols, g.rows / m.rows);
            for r in (0..=g.rows).step_by(sr.max(1)) {
                let row: Vec<(f32, f32)> = (0..=g.cols).map(|c| to(node(c, r))).collect();
                pen.path(&row, false, 1.2, ACCENT, false);
            }
            for c in (0..=g.cols).step_by(sc.max(1)) {
                let col: Vec<(f32, f32)> = (0..=g.rows).map(|r| to(node(c, r))).collect();
                pen.path(&col, false, 1.2, ACCENT, false);
            }
            if let Some(i) = w.sel.filter(|i| *i < m.points.len()) {
                let p = m.points[i];
                for h in m.handles[i] {
                    let end = (p.0 + h.0, p.1 + h.1);
                    pen.line(to(p), to(end), 1.0, ACCENT, false, 0.0);
                    pen.handle(to(end), true);
                }
            }
            for (i, p) in m.points.iter().enumerate() {
                pen.handle(to(*p), w.sel == Some(i));
            }
        }
        WarpKind::Puppet(p) => {
            for r in 0..=g.rows {
                let row: Vec<(f32, f32)> = (0..=g.cols).map(|c| to(node(c, r))).collect();
                pen.path(&row, false, 0.8, faint, false);
            }
            for c in 0..=g.cols {
                let col: Vec<(f32, f32)> = (0..=g.rows).map(|r| to(node(c, r))).collect();
                pen.path(&col, false, 0.8, faint, false);
            }
            for (i, pin) in p.pins.iter().enumerate() {
                let c = to(pin.at);
                // (a turned pin: a line showing which way)
                let arm = (c.0 + 14.0 * pin.turn.cos(), c.1 + 14.0 * pin.turn.sin());
                pen.line(c, arm, 1.5, ACCENT, false, 0.0);
                pen.handle(c, w.sel != Some(i));
            }
        }
        WarpKind::Perspective(p, laying) => {
            let list = if *laying { &p.planes } else { &p.moved };
            if !*laying {
                for q in &p.planes {
                    let pts: Vec<(f32, f32)> = q.iter().map(|c| to(*c)).collect();
                    pen.path(&pts, true, 1.0, faint, true);
                }
            }
            for q in list {
                let pts: Vec<(f32, f32)> = q.iter().map(|c| to(*c)).collect();
                pen.path(&pts, true, 1.6, ACCENT, false);
                // (the plane's middle lines: its perspective)
                let mid = |a: usize, b: usize| ((q[a].0 + q[b].0) / 2.0, (q[a].1 + q[b].1) / 2.0);
                pen.line(to(mid(0, 1)), to(mid(3, 2)), 1.0, faint, true, 0.0);
                pen.line(to(mid(0, 3)), to(mid(1, 2)), 1.0, faint, true, 0.0);
                for c in pts {
                    pen.handle(c, false);
                }
            }
        }
    }
}

/// A warp's own settings (in Transform's): a mesh's grid size; a perspective warp's
/// planes (laid out or pulled; one or two); a puppet's picked pin (turn, depth, remove);
/// then Reset, Done and Cancel.
fn warp_settings(f: &mut Frame, s: &mut State) {
    use super::warps::{self, WarpKind};
    let t = f.theme();
    let push = |s: &mut State, a: &str| s.actions.push(Action::Other(a.into()));
    let iw = 268.0;
    let note = |f: &mut Frame, text: &str| {
        let l = f.lay_out(text, &Style::body(12.0, subtle()).weight(500), Some(iw));
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
    };
    let label = |f: &mut Frame, text: &str| {
        let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
    };
    let Some(mut w) = s.tooling.warp.clone() else {
        return;
    };
    label(f, w.name());
    let mut changed = false;
    match &mut w.kind {
        WarpKind::Mesh(m) => {
            note(
                f,
                "Drag a point to bend the picture; click one to show its handles and curve its edges.",
            );
            let (mut c, mut r) = (m.cols as f32, m.rows as f32);
            label(f, &format!("Grid: {} × {}", m.cols, m.rows));
            let a = f
                .slider("canvas/settings/warp-cols", &mut c, 2.0, 10.0, iw)
                .changed;
            let b = f
                .slider("canvas/settings/warp-rows", &mut r, 2.0, 10.0, iw)
                .changed;
            if a || b {
                warps::resize_mesh(&mut w, c.round() as usize, r.round() as usize);
                changed = true;
            }
        }
        WarpKind::Perspective(_, laying) => {
            let mut k = usize::from(!*laying);
            if f.tabs(
                "canvas/settings/warp-stage",
                &["Lay out planes", "Pull"],
                &mut k,
            )
            .changed
            {
                *laying = k == 0;
                changed = true;
            }
            if *laying {
                note(
                    f,
                    "Drag the planes' corners onto the picture's surfaces (a wall, a floor), then Pull. Moving a plane here starts its pull again.",
                );
                let mut two = 1usize;
                if let WarpKind::Perspective(p, _) = &w.kind {
                    two = usize::from(p.planes.len() > 1);
                }
                if f.tabs(
                    "canvas/settings/warp-planes",
                    &["One plane", "Two planes"],
                    &mut two,
                )
                .changed
                {
                    warps::set_planes(&mut w, two == 1);
                    changed = true;
                }
            } else {
                note(f, "Drag the corners to give the planes a new perspective.");
            }
        }
        WarpKind::Puppet(p) => {
            note(
                f,
                "Click to add pins; drag a pin to bend; Alt+drag a pin turns it.",
            );
            if let Some(pin) = w.sel.and_then(|i| p.pins.get_mut(i)) {
                let mut deg = pin.turn.to_degrees();
                label(f, &format!("Turn: {}°", deg.round()));
                if f.slider("canvas/settings/warp-turn", &mut deg, -180.0, 180.0, iw)
                    .changed
                {
                    pin.turn = deg.round().to_radians();
                    changed = true;
                }
                label(f, &format!("Depth: {}", pin.depth));
                let mut d = pin.depth;
                f.row(32.0, |f| {
                    if f.button("canvas/settings/warp-back", "Back", Kind::Secondary)
                        .clicked
                    {
                        d -= 1;
                    }
                    if f.button("canvas/settings/warp-front", "Front", Kind::Secondary)
                        .clicked
                    {
                        d += 1;
                    }
                });
                if d != pin.depth {
                    pin.depth = d.clamp(-9, 9);
                    changed = true;
                }
                if f.button("canvas/settings/warp-remove", "Remove pin", Kind::Secondary)
                    .clicked
                {
                    push(s, warps::REMOVE_PIN);
                }
            } else if !p.pins.is_empty() {
                note(f, "Click a pin to turn it or change its depth.");
            }
        }
    }
    if changed {
        s.tooling.warp = Some(w);
        push(s, warps::CHANGED);
    }
    for (name, text, kind, act) in [
        ("reset", "Reset", Kind::Secondary, "Transform: reset"),
        ("done", "Done", Kind::Primary, "Transform: commit"),
        ("cancel", "Cancel", Kind::Ghost, "Escape"),
    ] {
        if f.button(&format!("canvas/settings/warp-{name}"), text, kind)
            .clicked
        {
            push(s, act);
        }
    }
}

/// The motion card's layer's pivot (S23-T08), where it shows: a ring with a cross.
fn pivot_mark(f: &mut Frame, card: Rect, s: &State) {
    use crate::shell::engine::motion;
    let Some(layer) = s.motion_ui else {
        return;
    };
    let Some(&p) = s.pivots.get(&layer) else {
        return;
    };
    let inner = card.inset(12.0);
    let wh = (s.view.doc_w as f32, s.view.doc_h as f32);
    let q = motion::apply_motion(&motion::world_motion(s, layer, s.frame as f32), wh, p);
    let c = s.view.to_screen(inner, q.0, q.1);
    if !card.contains(c.0, c.1) {
        return;
    }
    let ring = [0.95, 0.55, 0.12, 1.0];
    f.put(
        Quad::rect(c.0 - 9.0, c.1 - 9.0, 18.0, 18.0, [1.0, 1.0, 1.0, 0.85])
            .radius(9.0)
            .border(2.5, ring),
    );
    f.put(Quad::segment(
        (c.0 - 13.0, c.1),
        (c.0 + 13.0, c.1),
        2.0,
        ring,
    ));
    f.put(Quad::segment(
        (c.0, c.1 - 13.0),
        (c.0, c.1 + 13.0),
        2.0,
        ring,
    ));
}

#[cfg(test)]
mod tests {
    /// The user's ask (12-19): the symmetry axis's angle typed, not only slid.
    #[test]
    fn an_axis_angle_is_read_as_typed() {
        use super::typed_angle;
        assert_eq!(typed_angle("-26"), Some(-26.0));
        assert_eq!(typed_angle(" 12.5° "), Some(12.5));
        assert_eq!(typed_angle("−45"), Some(-45.0), "a typographic minus");
        assert_eq!(typed_angle("400"), Some(40.0), "round the circle");
        assert_eq!(typed_angle("-190"), Some(170.0));
        assert_eq!(typed_angle("33.333"), Some(33.3), "to a tenth");
        assert_eq!(typed_angle("abc"), None);
        assert_eq!(typed_angle(""), None);
        assert_eq!(super::trim_angle(-26.0), "-26");
        assert_eq!(super::trim_angle(12.5), "12.5");
    }

    #[test]
    fn the_shade_covers_the_page_outside_the_selection() {
        // a 100 × 100 page with a 20 × 20 hole at (40, 40)
        let page = vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        let hole = vec![(40.0, 40.0), (60.0, 40.0), (60.0, 60.0), (40.0, 60.0)];
        let clip = [0.0, 0.0, 1000.0, 1000.0];
        let spans = super::outside_spans(&[hole, page], clip);
        let at = |y: f32| -> Vec<(f32, f32)> {
            spans
                .iter()
                .filter(|s| s.1 == y)
                .map(|s| (s.0, s.2))
                .collect()
        };
        assert_eq!(at(10.0), [(0.0, 100.0)], "above the hole: all of it");
        assert_eq!(
            at(50.0),
            [(0.0, 40.0), (60.0, 100.0)],
            "beside it: not the hole"
        );
        assert_eq!(
            spans.iter().filter(|s| s.1 >= 100.0).count(),
            0,
            "nothing off the page"
        );
        // clipped to the card
        let spans = super::outside_spans(
            &[vec![
                (-50.0, 0.0),
                (500.0, 0.0),
                (500.0, 10.0),
                (-50.0, 10.0),
            ]],
            [0.0, 0.0, 200.0, 5.0],
        );
        assert!(
            spans
                .iter()
                .all(|s| s.0 >= 0.0 && s.2 <= 200.0 && s.1 < 5.0)
        );
    }

    use super::*;

    #[test]
    fn points_in_the_outline() {
        let sq = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]];
        assert!(in_outline(&sq, (5.0, 5.0)));
        assert!(!in_outline(&sq, (15.0, 5.0)));
        let mut holed = sq.clone();
        holed.push(vec![(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]);
        assert!(!in_outline(&holed, (5.0, 5.0)));
        assert!(in_outline(&holed, (1.0, 5.0)));
    }
}
