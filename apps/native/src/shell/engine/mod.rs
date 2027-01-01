//! The drawing engine behind the canvas card: the brush engine (`crates/brush`) painting
//! with the brush, colour, size and tool the interface has picked.
//!
//! - this file: the engine, painting with the Brush and the Eraser, and handing out the
//!   rest: pointer input on the canvas for the other tools goes to [`tools`], what the
//!   interface asks for (actions) goes to [`tools`] then [`frames`];
//! - [`tools`]: Fill, Lasso, Select, Transform, Eyedropper, Shape, Text, the selection and
//!   canvas menus, the clipboard;
//! - [`frames`]: layers, drawings and their exposures, onion skin, playback, and the picture
//!   the canvas shows.
//!
//! Positions here are the document's pixels (the shell maps the screen through the view).

pub mod actions;
pub mod adjust;
pub mod align;
pub mod anim_brush;
pub mod artboards;
pub mod balloons;
pub mod batch;
pub mod beats;
pub mod board;
pub mod boil;
pub mod bones;
pub mod branches;
#[cfg(test)]
mod branches_tests;
pub mod brushes;
pub mod camera;
pub mod canvas_size;
pub mod check;
#[cfg(test)]
mod check_tests;
pub mod clips;
pub mod coach;
pub mod colorize;
pub mod colour_script;
pub mod colours;
pub mod comps;
pub mod crop;
pub mod deform;
pub mod drawtime;
pub mod drills;
pub mod export;
pub mod files;
pub mod fill;
pub mod fill_check;
pub mod film;
pub mod finish;
pub mod frames;
pub mod game_export;
pub mod games;
#[cfg(test)]
mod gpu_strokes_tests;
pub mod gradients;
pub mod greyscale;
#[cfg(test)]
mod greyscale_tests;
pub mod guide_sets;
pub mod guided;
pub mod handoff;
pub mod heal;
pub mod hose;
pub mod impasto;
pub mod import;
pub mod inbetween;
pub mod ink;
pub mod ink_over;
#[cfg(test)]
mod ink_tests;
pub mod labels;
pub mod library;
pub mod light;
pub mod light_guide;
pub mod limbs;
pub mod line_colour;
pub mod line_fix;
pub mod line_weight;
pub mod lines;
pub mod lines_geom;
pub mod link;
pub mod linked;
pub mod lipsync;
pub mod live_paint;
pub mod lottie;
pub mod mannequin;
pub mod motion;
pub mod normal_map;
#[cfg(test)]
mod normal_map_tests;
pub mod paint3d;
pub mod panels;
pub mod paper;
pub mod particles;
pub mod past;
#[cfg(test)]
mod past_tests;
pub mod pdf_in;
pub mod pencil_test;
pub mod perform;
pub mod pictures;
pub mod pixel_art;
pub mod post;
pub mod practice_art;
pub mod print;
pub mod quickshape;
pub mod recording;
pub mod redraw;
pub mod ref_find;
pub mod replay;
pub mod rive;
pub mod saved_sel;
pub mod scan_lines;
pub mod scene3d;
pub mod screens;
pub mod scripts;
pub mod sel_stroke;
pub mod shake;
pub mod shape_curves;
pub mod shapes;
pub mod share;
pub mod shots;
pub mod sketch;
#[cfg(test)]
mod sketch_tests;
pub mod smear;
pub mod solid;
pub mod sound;
pub mod spacing;
pub mod sprite;
mod steady_hands;
#[cfg(test)]
mod stroke_probe;
pub mod strokelog;
pub mod svg_export;
pub mod timelapse;
pub mod timesheet;
pub mod titles;
pub mod together;
pub mod tools;
pub mod track;
pub mod video_ref;
pub mod walk;
pub mod warmup;
pub mod webtoon;

use brush::Painter;
use brushes::LineTexture as _;
use hokusai::BrushSetting;

use crate::state::{Action, State, Tool};

/// A transform's lifted pixels while they move: shown by the GPU over the document, so a
/// drag costs no redrawing at all; drawn into the layer once, on [`Engine::float_end`].
#[derive(Debug, Clone, PartialEq)]
pub struct Float {
    /// straight RGBA8, `w`×`h`
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
    /// where its top-left was lifted from (document pixels)
    pub at: (f32, f32),
    /// where it goes: document → document, `dest = (a·x + c·y + e, b·x + d·y + f)` as
    /// `[a, b, c, d, e, f]` (the painter's `transform_preview`'s matrix)
    pub m: [f32; 6],
    /// distorted or warped instead of `m`
    pub shape: crate::shell::view::MoveShape,
    /// which lift this is (a new one each [`Engine::float_begin`]: the shell uploads `rgba`
    /// once per lift)
    pub lift: u64,
}

/// A point held back while a stroke's direction is decided: x, y, pressure, tilt, ms.
type Held = (f32, f32, f32, (f32, f32), u32);

/// A stroke held to a guide.
#[derive(Debug, Clone, Default)]
enum Keep {
    #[default]
    Free,
    /// along the line through `origin` in direction `u`
    Along { origin: [f32; 2], u: [f32; 2] },
    /// drawing assist (or Shift: straight): the direction (of `dirs`) its first `after`
    /// pixels go nearest; its points till then held back (drawn along it once it's known,
    /// or as they were if the stroke ends first)
    Deciding {
        origin: [f32; 2],
        dirs: Vec<[f32; 2]>,
        /// the assistants' ways (an ellipse, parallel lines…)
        choices: Vec<tools::assistants::Choice>,
        after: f32,
        held: Vec<Held>,
    },
    /// following an assistant
    Follow(tools::assistants::Choice),
}

pub const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// How long the pen rests on a stroke before it picks it up ([`Engine::tick`]).
const HOLD: std::time::Duration = std::time::Duration::from_millis(500);

/// The pen's place for the hold is its average over this long (ms) ...
const HOLD_AVERAGE_MS: u32 = 30;
/// A held snapped shape is painted again at most this often.
const HELD_GAP: std::time::Duration = std::time::Duration::from_millis(4);
/// ... it rests while that stays this near where the rest began (screen px), and moves under
/// this (screen px) don't count at all; a hold can begin only after this much stroke (screen
/// px): ProCraft's stillness test.
const HOLD_TRAVEL_PX: f32 = 3.0;
const HOLD_DEAD_PX: f32 = 0.6;
const HOLD_AFTER_PX: f32 = 15.0;

/// The stroke in progress, for Snap shapes: its points as they came (x, y, pressure), where
/// and since when the pen rests, how far it may wander (document px), and whether it's on.
#[derive(Debug, Default)]
struct ShapeHold {
    pts: Vec<(f32, f32, f32)>,
    rest: Option<(std::time::Instant, (f32, f32))>,
    tol: f32,
    on: bool,
    /// it snapped: the pen's moves change nothing until it lifts
    snapped: bool,
    /// what it snapped to, editable once the pen lifts
    edit: Option<quickshape::EditShape>,
    /// held after the snap: the shape as it snapped and where the pen was then (dragging
    /// turns and grows it, as in Procreate), and when it was last painted again
    held: Option<(quickshape::EditShape, (f32, f32))>,
    held_painted: Option<(std::time::Instant, std::time::Duration)>,
    /// a place the pen moved to that isn't painted yet (the tick paints it when due)
    held_due: bool,
    /// Shift held: the held turn goes in 15° steps
    steps: bool,
    /// where the pen was last while held (a lift paints the shape there, past the 30 ms)
    last: Option<(f32, f32)>,
    /// the stroke as steadied (what's painted: Smoothing's string pulled along), which a
    /// shape is fitted to
    steady: Vec<(f32, f32)>,
    /// how far from its end a flick as the pen lifts is looked for (document px)
    hook: f32,
    /// what it snapped from: the stroke as fitted, and the other shapes it could be (the
    /// bar's choices)
    fitted: Vec<(f32, f32)>,
    alts: Vec<quickshape::Kind>,
    /// the stroke's input (where, how hard, the lean, when), and the pen along it as fitted
    /// (the hold left off): the shape is drawn with them
    pen: Vec<quickshape::PenSample>,
    along: Option<quickshape::Along>,
    /// the stroke as it was drawn before it snapped (a line stroke's points): kept as a step
    /// of its own when the pen lifts, so undo gives it back
    drawn: Vec<f32>,
    /// how long a rest snaps it (Settings' Hold to snap); a screen pixel in document px; the
    /// pen's last 30 ms (x, y, ms), its average last counted, and how far the stroke has gone
    wait: std::time::Duration,
    px: f32,
    recent: std::collections::VecDeque<(f32, f32, u32)>,
    steady_at: Option<(f32, f32)>,
    gone: f32,
    /// Shift made it perfect while held: the shape as it was, for a second Shift to go back to
    loose: Option<quickshape::EditShape>,
    /// Shift as it was last told (a press is a change to down)
    shift_was: bool,
    /// a held shape whose brush is slow to paint: painted once, then slid and turned on the
    /// screen as pixels while the pen drags it, and painted again only where it's let go
    slide: Option<Slide>,
    /// the Eraser's: never slid (its pixels are what it took away)
    erasing: bool,
    /// how long the brush has taken to paint the stroke so far, as it was drawn (a snap
    /// paints it all again: past [`SNAP_BUDGET`] it doesn't snap)
    paint_cost: std::time::Duration,
    /// how long painting the snapped shape took: slow, it slides as pixels from the first
    /// move of the pen (not painted again first)
    snap_cost: Option<std::time::Duration>,
}

/// A held shape sliding as pixels ([`ShapeHold::slide`]): the pivot it turns and grows
/// about, the scale and turn it was painted at, and where it's going (painted on the lift).
#[derive(Debug, Clone)]
struct Slide {
    pv: (f32, f32),
    k0: f32,
    r0: f32,
    to: Option<quickshape::EditShape>,
}

/// A held shape that took longer than this to paint slides as pixels from then on: a heavy
/// brush painted again at every move would hold the window up (seconds with a big chalk).
const SLIDE_AFTER: std::time::Duration = std::time::Duration::from_millis(12);
/// A stroke the painter paints (not the GPU: a big smudging brush, #942) whose brush took
/// longer than this to paint as it was drawn doesn't snap to a shape: snapping paints it
/// all again at once (a big chalk stroke: seconds, the app frozen while the pen rests), so
/// it stays as drawn. A GPU stroke always snaps: the GPU paints the shape.
const SNAP_BUDGET: std::time::Duration = std::time::Duration::from_millis(400);

/// The map taking what was painted at scale `k0`, turn `r0` (about `pv`) to scale `k`,
/// turn `r`: `[a, b, c, d, e, f]` as [`Float::m`].
pub(crate) fn slide_map(pv: (f32, f32), k0: f32, r0: f32, k: f32, r: f32) -> [f32; 6] {
    let s = k.max(0.02) / k0.max(0.02);
    let (sn, cs) = (r - r0).sin_cos();
    let (a, b, c, d) = (s * cs, s * sn, -s * sn, s * cs);
    [
        a,
        b,
        c,
        d,
        pv.0 - a * pv.0 - c * pv.1,
        pv.1 - b * pv.0 - d * pv.1,
    ]
}

/// The Edit shape bar's choices (`Shape: <word>`).
const SHAPE_BAR: [&str; 8] = [
    "line", "straight", "curved", "free", "perfect", "solid", "flat", "edit",
];

/// A drag of the shape in its Edit: on the outline it turns and sizes it about its pivot,
/// anywhere else it moves it; the shape as it was and where the drag began.
#[derive(Debug, Clone)]
enum ShapeGrab {
    Turn(quickshape::EditShape, (f32, f32)),
    Move(quickshape::EditShape, (f32, f32)),
    /// a 3D form: turned round in 3D
    Orbit(quickshape::EditShape, (f32, f32)),
}

/// Edit Shape: the last snapped stroke (an editable one: its layer and id) and its shape;
/// which handle is being dragged.
#[derive(Debug, Clone)]
struct ShapeEdit {
    layer: u32,
    id: String,
    shape: quickshape::EditShape,
    dragging: Option<usize>,
    /// made a straight line from a curve (the bar's Straight): the curve, to go back to
    kept: Option<quickshape::EditShape>,
    /// made perfect (the bar's Circle, Square, Even triangle…): the shape as it was, so the
    /// loose choice brings it back
    loose: Option<quickshape::EditShape>,
    /// a handle pressed and not moved yet: let go so, it's a tap (a curve's anchor goes round
    /// its ways, smooth → broken → corner)
    tapped: Option<usize>,
    /// the undo history's depth after the shape's last step, and how many of its edits have
    /// been steps since the snap's own (each undoes on its own while it's edited; once it's
    /// put down, they join the snap's: undo takes the snap and its edits back together, then
    /// gives the stroke as drawn)
    step: Option<usize>,
    steps: u32,
    /// the bar's Edit is on: drags move and turn the shape instead of drawing; and the drag
    /// under way
    moving: bool,
    grab: Option<ShapeGrab>,
    /// the stroke as drawn (fitted), which the bar's other kinds are fitted to again, and
    /// those kinds
    stroke: Vec<(f32, f32)>,
    alts: Vec<quickshape::Kind>,
    /// the shape as it was when the handle being dragged was pressed (a drag that only
    /// shifts it whole slides a slow brush's stroke as pixels)
    from: Option<quickshape::EditShape>,
    /// opened again later (the shape picked up again, not just snapped): its edits stay
    /// steps of their own when it's put down, never joined to whatever step came before
    reopened: bool,
}

/// A handle drag that took `from` to `to` without changing its form (it shifted whole, as an
/// ellipse's centre handle does): the shift, as a map ([`Float::m`]).
fn shifted_whole(from: &quickshape::EditShape, to: &quickshape::EditShape) -> Option<[f32; 6]> {
    let (a, b) = (quickshape::shape_path(from), quickshape::shape_path(to));
    let (p, q) = (a.first()?, b.first()?);
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let same = a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(p, q)| (p.0 + dx - q.0).abs() < 0.05 && (p.1 + dy - q.1).abs() < 0.05);
    same.then_some([1.0, 0.0, 0.0, 1.0, dx, dy])
}

/// A stroke's tapers (S18-T10): its pressure eased in over its first `len` (document px)
/// and out over its last, so a brush whose size or opacity follows pressure draws pointed
/// ends (a mouse's too). The last stretch waits until the pen lifts: only then is it known to
/// be the last. The pressure eased is what the stroke keeps, so it's drawn again the same.
/// A stroke point as the filter and the taper pass it on: x, y, pressure, tilt, time.
type StrokePoint = (f32, f32, f32, (f32, f32), f64);
/// A point the taper holds back: a stroke point and the length drawn up to it.
type HeldPoint = (f32, f32, f32, (f32, f32), f64, f32);

#[derive(Debug, Default)]
struct Taper {
    len: f32,
    gone: f32,
    last: Option<(f32, f32)>,
    held: std::collections::VecDeque<HeldPoint>,
}

impl Taper {
    fn new(len: f32) -> Taper {
        Taper {
            len: len.max(0.0),
            ..Default::default()
        }
    }

    /// How much of its pressure a point `along` (document px) from an end keeps.
    fn ease(&self, along: f32) -> f32 {
        if self.len <= 0.0 {
            return 1.0;
        }
        let t = (along / self.len).clamp(0.0, 1.0);
        // (quick at first, then gently up to full: a point, not a blunt stub)
        0.04 + 0.96 * (1.0 - (1.0 - t) * (1.0 - t))
    }
}

/// Motion filtering and pressure smoothing (S18-T16). The path: each point a Gaussian
/// average of the points either side of it, the same weight each way, so the hand's tremor
/// goes and the line neither trails behind nor cuts inside a curve (a few points are held
/// back for the ones after: at most 12, about 25 ms of a pen). The pressure: eased toward
/// each new reading, more as the amount is higher, a big change let through quicker.
#[derive(Debug, Default)]
struct Filter {
    /// points either side averaged, and their weights (index 0: the point itself)
    reach: usize,
    weights: Vec<f32>,
    /// pressure smoothing: how much of the last pressure each reading keeps
    keep: f32,
    pressure: Option<f32>,
    /// the points not drawn yet, and how many have been drawn
    pts: std::collections::VecDeque<StrokePoint>,
    first: usize,
    out: usize,
    /// Steady hands (S15-T18), before the rest: a tremor's wobbles and reversals taken out
    steady: steady_hands::SteadyHands,
}

impl Filter {
    fn new(motion: f32, pressure: f32) -> Filter {
        let motion = motion.clamp(0.0, 1.0);
        let reach = (motion * 12.0).round() as usize;
        let sigma = (reach as f32 / 2.0).max(0.5);
        let weights = (0..=reach)
            .map(|k| (-(k as f32 * k as f32) / (2.0 * sigma * sigma)).exp())
            .collect();
        Filter {
            reach,
            weights,
            keep: 0.85 * pressure.clamp(0.0, 1.0),
            ..Default::default()
        }
    }

    /// With Steady hands at `amount` (0–1) for a view zoomed `zoom` times.
    fn with_steady(mut self, amount: f32, zoom: f32) -> Filter {
        self.steady = steady_hands::SteadyHands::new(amount, zoom);
        self
    }

    /// A point in; those it lets out (through Steady hands first, when it's on).
    fn push(&mut self, x: f32, y: f32, p: f32, tilt: (f32, f32), dt: f64) -> Vec<StrokePoint> {
        if !self.steady.on() {
            return self.push_one(x, y, p, tilt, dt);
        }
        let mut out = Vec::new();
        for (x, y, p, tilt, dt) in self.steady.push((x, y, p, tilt, dt)) {
            out.extend(self.push_one(x, y, p, tilt, dt));
        }
        out
    }

    /// The stroke's end: Steady hands' last points, then those still held.
    fn end(&mut self) -> Vec<StrokePoint> {
        let mut out = Vec::new();
        if self.steady.on() {
            for (x, y, p, tilt, dt) in self.steady.end() {
                out.extend(self.push_one(x, y, p, tilt, dt));
            }
        }
        out.extend(self.end_held());
        out
    }

    /// A point in; those it lets out (each once the points after it it needs are in).
    fn push_one(&mut self, x: f32, y: f32, p: f32, tilt: (f32, f32), dt: f64) -> Vec<StrokePoint> {
        // the pressure: eased, a jump of more than a quarter let through half way at once
        let p = match self.pressure {
            Some(was) if self.keep > 0.0 => {
                let keep = if (p - was).abs() > 0.25 {
                    self.keep * 0.5
                } else {
                    self.keep
                };
                was * keep + p * (1.0 - keep)
            }
            _ => p,
        };
        self.pressure = Some(p);
        self.pts.push_back((x, y, p, tilt, dt));
        let mut out = Vec::new();
        while self.out + self.reach < self.first + self.pts.len() {
            out.push(self.at(self.out));
            self.out += 1;
        }
        self.trim();
        out
    }

    /// The points still held, each averaged with what's there.
    fn end_held(&mut self) -> Vec<StrokePoint> {
        let mut out = Vec::new();
        while self.out < self.first + self.pts.len() {
            out.push(self.at(self.out));
            self.out += 1;
        }
        self.pts.clear();
        self.first = self.out;
        out
    }

    /// Point `i` (counting from the stroke's start), averaged with those either side that
    /// are here (the ends: with what's there, the stroke's own ends kept where they were).
    fn at(&self, i: usize) -> StrokePoint {
        let get = |k: usize| self.pts[k - self.first];
        let last = self.first + self.pts.len() - 1;
        let (x, y, p, tilt, dt) = get(i);
        if self.reach == 0 || i == 0 {
            return (x, y, p, tilt, dt);
        }
        // (as far each way as there are points both ways: the same on each side)
        let r = self.reach.min(i).min(last - i);
        let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
        for (k, &w) in self.weights.iter().enumerate().take(r + 1) {
            let both = [i - k, i + k];
            for &j in if k == 0 { &both[..1] } else { &both[..] } {
                let q = get(j);
                (sx, sy, sw) = (sx + q.0 * w, sy + q.1 * w, sw + w);
            }
        }
        (sx / sw, sy / sw, p, tilt, dt)
    }

    /// The points no longer needed: those drawn and out of reach behind.
    fn trim(&mut self) {
        while self.first + self.reach < self.out && !self.pts.is_empty() {
            self.pts.pop_front();
            self.first += 1;
        }
    }
}

/// A rest this long at a stroke's end shows the hold's ring (shorter rests are pauses).
pub const HOLD_RING_LEAD: std::time::Duration = std::time::Duration::from_millis(120);

/// The pen pressed and held still: on a stroke that can be picked up, it picks it up; on
/// the canvas anywhere else (`id` None), it picks the colour there (#1162: the eyedropper,
/// picking as it moves and on lift).
#[derive(Debug, Clone)]
struct Hold {
    at: (f32, f32),
    since: std::time::Instant,
    /// how far it may wander (document px) and still be resting
    tol: f32,
    layer: u32,
    id: Option<String>,
}

/// The GPU strokes are painted on: the device, and the layers' compositor whose tiles they're
/// painted into (the shell's: it makes it again for a document of another size).
#[derive(Clone)]
pub struct GpuLink {
    pub gpu: std::rc::Rc<krayumi_gpu::Gpu>,
    pub comp: std::rc::Rc<std::cell::RefCell<Option<krayumi_gpu::Compositor>>>,
}

/// Where a stroke started, and whether it has moved since.
#[derive(Debug, Clone, Copy)]
struct Tap {
    x: f32,
    y: f32,
    pressure: f32,
    tilt: (f32, f32),
    size: f32,
    moved: bool,
}

/// A pointer on the canvas, in document pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    /// 0–1 (a mouse: 0.5)
    pub pressure: f32,
    /// −1–1 each way
    pub tilt: (f32, f32),
    /// the input's time, ms
    pub ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
}

/// A brush by its id in the library (the current app's ids), parsed once.
pub fn brush_by_id(id: &str) -> Option<hokusai::Brush> {
    brushes::parsed(id)
}

/// A GPU stroke that ended without waiting: its source, its layer, its tiles.
type LateStroke = (u64, u32, Vec<(i32, i32)>);

/// A check of strokes' tiles waiting ([`Engine::gpu_check`]).
#[derive(Debug, Clone)]
struct GpuCheck {
    layer: u32,
    src: u64,
    keys: Vec<(i32, i32)>,
    /// the painter's edits as the stroke was done with (its undo step made: the first tick
    /// after it), anything else changed since: not checked
    edits: Option<u64>,
    at: std::time::Instant,
}

/// A stroke's tiles are checked this long after it ends (quiet by then).
const GPU_CHECK_AFTER: std::time::Duration = std::time::Duration::from_millis(1000);
/// The most tiles one check reads (a huge stroke: its first ones).
const GPU_CHECK_MOST: usize = 1024;

pub struct Engine {
    pub painter: Painter,
    /// where strokes are painted on the GPU (none: the painter paints them)
    pub gpu_link: Option<GpuLink>,
    /// the GPU couldn't take this stroke's dabs: the painter paints them when it ends
    gpu_stroke_failed: bool,
    /// what this stroke is held inside (a selection, the shape it began in), as the GPU has
    /// it (its mark): None, not sent yet
    gpu_clip_sent: Option<Option<u64>>,
    /// some of this stroke's dabs went to the GPU already
    gpu_sent_any: bool,
    /// the stroke last abandoned was the GPU's and its tiles couldn't be put back at once
    /// ([`Engine::abandon_stroke`])
    put_back_failed: bool,
    /// why the stroke in progress (or the last) is the painter's, as far as the engine
    /// decided it (the painter has its own reasons: [`brush::Painter::cpu_why`]), #960
    cpu_why: Option<&'static str>,
    /// a GPU stroke that ended without waiting for its last tiles (#959): they're read with
    /// the next frame, then put in its layer (its source, its layer, its tiles: read from
    /// the GPU there and then if the read with the frame is lost, #1145)
    gpu_late: Option<LateStroke>,
    /// strokes' tiles to check a moment after they end: the GPU's copy (what shows) against
    /// the painter's (what's saved and sent), put right from the GPU where they differ
    gpu_check: Option<GpuCheck>,
    /// for checks: tiles a check put right
    pub gpu_mended: u64,
    /// the GPU stroke has dabs made since they last went to the GPU: they go together with
    /// the next frame ([`Engine::pen_flush`]), not one hand-off per pen sample
    gpu_due: bool,
    /// for checks: batches of dabs handed to the GPU so far
    pub gpu_handoffs: u64,
    /// the GPU stroke's tiles being read back with the frames (`gpu_read_ask`), not while
    /// the pen waits
    gpu_reads: GpuReads,
    /// the time the brush has taken working out dabs, and handing them to the GPU, so far
    /// (ns): the shell counts each frame's part for the stroke's lag line (#965)
    pub brush_ns: u64,
    pub flush_ns: u64,
    /// a clone stroke's source is on the GPU (`gpu_clone`)
    gpu_clone_sent: bool,
    /// the stroke is held in a feathered selection: painted whole on the GPU
    /// (`WHOLE_SOURCE`) and held in over the layer as it began (`ORIGIN_SOURCE`), both copied
    /// from the layer where the stroke reaches, as the painter holds it
    gpu_origin: bool,
    /// the tiles the stroke has reached so far, copied (or found empty) then: a tile's taken
    /// once a stroke, as it was before the stroke, never again once its paint is held there
    gpu_origin_seen: std::collections::HashSet<(i32, i32)>,
    /// the GPU styles the stroke's layer as it paints it (its stroke, shadow and glow), and
    /// the tiles it has styled so far
    gpu_style: Option<krayumi_gpu::GpuStyle>,
    gpu_styled: std::collections::HashSet<(i32, i32)>,
    /// where the stroke held inside the reference's lines began (a stroke begun again, a
    /// snapped shape, is held there too)
    inside_at: Option<(f32, f32, u32, u32)>,
    /// the pen resting on a stroke it may pick up, and a stroke picked up (the pen's moves
    /// move it: [`tools::lines_tool`])
    hold: Option<Hold>,
    grabbed: bool,
    /// a press that let a picked stroke go: it and its moves do nothing more (as the
    /// current app's tap away)
    letting_go: bool,
    /// a drag on the motion path going on (S23-T01)
    pub motion_drag: Option<motion::Drag>,
    /// a live take going on: the layer moved with the pen while it plays (#405)
    pub motion_live: Option<motion::Live>,
    /// a layer's pivot being dragged (S23-T08)
    pub pivot_drag: Option<u32>,
    /// Snap shapes for the stroke in progress
    /// a snapped stroke kept as drawn, to be made its shape at the next tick: its layer,
    /// id, shape
    shape_due: Option<(u32, String, quickshape::EditShape)>,
    /// The stroke's glaze and dual brush as it began ([`Engine::down`]): the painter lets go
    /// of both when a stroke is dropped, so a stroke begun again in its place (a snapped
    /// shape) is given them back, its opacity with them ([`Engine::stroke_setup_again`]).
    stroke_glaze: Option<f32>,
    stroke_dual: Option<(hokusai::Brush, brush::DualMode)>,
    shape: ShapeHold,
    /// the stroke's tapers: its start eased in, its last stretch held back to be eased out
    /// when the pen lifts
    taper: Taper,
    /// motion filtering and pressure smoothing (S18-T16), before the tapers
    filter: Filter,
    /// the last snapped shape, still editable
    shape_edit: Option<ShapeEdit>,
    /// a drag's drawing slower than this: what it moves slides as pixels instead of being
    /// drawn again at every move (a held shape, Edit Shape, a picked-up stroke)
    pub(crate) slide_after: std::time::Duration,
    /// [`SNAP_BUDGET`] (tests: never, as the debug build paints slowly; one test sets it)
    pub(crate) snap_budget: std::time::Duration,
    stroking: Option<hokusai::Brush>,
    last_ms: Option<u32>,
    /// how the stroke started (a tap paints a dot)
    tap: Option<Tap>,
    /// the other tools' state ([`tools`])
    pub tools: tools::Tools,
    /// the 3D view's model and texture
    pub paint3d: paint3d::Cache,
    /// layers, drawings, playback ([`frames`])
    pub frames: frames::Frames,
    /// pixels being moved, shown by the GPU ([`Engine::float_begin`])
    pub float: Option<Float>,
    /// the open project on disk ([`files`])
    pub files: files::Files,
    /// strokes on vector layers kept as line data ([`lines`])
    pub lines: lines::Lines,
    /// an export in progress ([`export`])
    pub exporter: export::Exporter,
    /// the scene's sound ([`sound`])
    pub sound: sound::Sounds,
    /// the reference video's frames (S23-T15)
    pub video: video_ref::VideoFrames,
    /// animated clips' places: their copies (S23-T17)
    pub clips: clips::ClipCopies,
    /// the pencil test's camera (S23-T22)
    pub camera: pencil_test::Camera,
    /// a character performed live: its inputs, its stage and its page
    pub perform: perform::Perform,
    /// the microphone listened to while Record sound is open (S19-T10)
    pub recorder: Option<krayumi_sound::record::Recorder>,
    /// the missed-fill checker's scan under way (S23-T28)
    pub fill_check: fill_check::Job,
    /// the light sources' preview: the drawing's shapes read, and the map (Guides › Light
    /// sources…)
    pub light_guide: light_guide::Cache,
    /// a spot heal, patch or content-aware fill working on its own thread (S19-T04)
    /// (boxed: the engine is moved whole, so it stays as small as it can)
    pub heal: Option<Box<heal::Job>>,
    /// heals done at once rather than on a thread (Help's live previews)
    pub heal_inline: bool,
    /// the 3D scene's meshes read so far (boxed: the engine is moved whole)
    pub scene_meshes: Box<scene3d::Meshes>,
    /// live watercolour's wet paint, a flowing stroke under way, and washes dried
    /// (boxed: the engine is moved whole)
    pub live: Option<Box<live_paint::Session>>,
    pub live_stroke: Option<Box<live_paint::Pending>>,
    pub live_dried: u32,
    /// titles that animate: the drawings and keys laid for them (S23-T18)
    pub titles: titles::Titles,
    /// drawing together ([`together`]): nothing runs until Host or Join
    pub together: together::Together,
    /// the game being played in the session
    pub games: games::Games,
    /// a press that may draw in it is under way
    game_press: bool,
    /// linked pictures being read, and when their files were last looked at
    pub links: link::Links,
    lifts: u64,
    /// the colour this stroke paints in (the brush's per-stroke jitter put in), and how
    /// the pen meets the brush (zoom, a second colour); the pen's twist now
    stroke_rgb: [f32; 4],
    feel: brush::Feel,
    twist_now: f32,
    /// Clone, aligned: the first stroke's offset (source − brush), kept for later strokes
    pub clone_kept: Option<(f32, f32)>,
    /// a pixel-art stroke in progress (`pixel_art`)
    pub pixel_stroke: Option<pixel_art::PixelStroke>,
    /// a normal-map stroke in progress (`normal_map`)
    pub normal_stroke: Option<normal_map::NormalStroke>,
    /// the project is greyscale (`greyscale`): pasted and imported pixels go grey
    pub greyscale: bool,
    /// an image hose's stroke in progress (`hose`)
    pub hose_stroke: Option<hose::Stroke>,
    /// a thick-paint (oil) stroke in progress, and how wet each thick layer's paint is
    pub oil: Option<impasto::Oil>,
    pub wet: std::collections::HashMap<u32, Vec<u8>>,
    /// a path stroked (the Pen's): no steady lines, it's already the line
    no_steady: bool,
    /// Adjustments: its preview being worked out
    pub adjusting: adjust::Adjusting,
    /// colorize masks: their flats made again as the hints change
    pub colorizing: colorize::Colorizing,
    /// a lip-sync being worked out (Rhubarb running)
    pub lipsync: lipsync::LipSyncJob,
    /// bones: the rest drawing made small for the live ghost
    pub bones: bones::BonesCache,
    /// Line weight: the lines as they were while its window is open
    pub line_weight: Option<line_weight::WeightJob>,
    /// Vector select's corrections (smooth, simplify, taper) showing, and a drag of the line
    /// width brush
    pub line_fix: Option<line_fix::FixJob>,
    pub line_width: Option<line_fix::WidthRun>,
    /// the paper animation window's preview being made (S23-T12)
    pub paper_preview: Option<paper::PreviewRun>,
    /// the batch export's queue running (S23-T11)
    pub batch: Option<batch::Runner>,
    /// a hand-off to editors under way (S23-T23)
    pub handoff: Option<handoff::Running>,
    /// Convert to vector layer… while its window is open
    pub scan_lines: Option<scan_lines::ScanJob>,
    /// a replay open in the Replay window
    pub replay: Option<replay::Viewer>,
    /// Find beats listening to a sound
    pub beats: beats::BeatsJob,
    /// frames coming in (an image sequence, a video's)
    pub importing: import::Importing,
    /// a PDF page being drawn (File › Import… of a PDF)
    pub pdf_in: pdf_in::PdfIn,
    /// every stroke painted here (the stroke log)
    pub strokelog: strokelog::StrokeLog,
    /// a sketchbook's own picture and view (None: an ordinary project)
    pub sketch: Option<Box<sketch::Sketch>>,
    /// Drawing review: the AI being asked
    pub check: check::Check,
    /// the History panel's Strokes tab (change the past)
    pub past: past::Past,
    /// the project's branches (File › Versions… › Branches)
    pub branches: branches::Branches,
    /// the timelapse: a picture after every change
    pub timelapse: timelapse::Timelapse,
    /// the project's file opened for the timelapse player's pictures (read once, not per
    /// picture)
    pub(crate) timelapse_file: Option<crate::shell::player_ui::FileReader>,
    /// a film of the drawing being made
    pub film: film::FilmJob,
    /// the stroke kept to a guide: the ruler's line or a drawing assist direction
    keep: Keep,
    /// steady lines: the brush's tip on its string behind the pen
    stab: brushes::stabilizer::Stabilizer,
    /// this stroke shows where its steadied line is heading (S19-T18)
    stab_preview: bool,
    /// the input's time of the last point painted (ms)
    painted_ms: Option<u32>,
    /// the pictures (tips, grains) the painter has, by their ids
    tex_ids: std::collections::HashMap<String, u32>,
    /// the colour the last stroke (or fill, shape…) began with: one of the recent colours
    /// at the next tick
    painted_colour: Option<[f32; 4]>,
    /// the layer style window's layer, and its settings from before it opened
    style_before: Option<(u32, brush::LayerProps)>,
    /// the stroke's points as painted (x, y, pressure, tilt, seconds since the last): Snap
    /// to ink draws it again to end on the ink, Close and fill fills inside it
    painted: Vec<ink::Painted>,
    /// the stroke's last pen samples where they're kept (x, y, ms), for the line drawn
    /// ahead of the pen ([`Engine::predicted_tail`]); and whether this stroke has one
    pen_hist: std::collections::VecDeque<(f32, f32, u32)>,
    predict: bool,
    /// Snap to ink, Shift+click lines and Close and fill for the stroke in progress
    ink: ink::InkStroke,
    /// where the last stroke ended: Shift+click draws a straight line from there
    pub last_end: Option<ink::LastEnd>,
    /// the line ends Snap to ink snaps to, kept while the drawing doesn't change
    ink_ends: ink::EndsCache,
    /// speed or focus lines' handle being dragged ([`fill::pointer`])
    pub lines_edit: fill::LinesEdit,
}

/// The layer style window and the layer: its style read in when it opens, each change shown
/// (not a step yet), and when it closes kept as one undo step (or put back: Cancel).
pub fn layer_style_tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.style;
    if w.open {
        let Some(props) = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == w.layer)
            .map(|l| l.props.clone())
        else {
            w.open = false;
            return;
        };
        if !w.loaded {
            w.style = props.style;
            // the Screentone window: the tone on as it opens (Cancel takes it off again)
            let before = props.clone();
            if w.tone_mode && props.style.tone.is_none() {
                w.style.tone = Some(w.kept_tone);
                let mut p = props;
                p.style = w.style;
                e.painter.set_layer_props(w.layer, p, false);
            }
            w.kept_tone = w.style.tone.unwrap_or(w.kept_tone);
            w.loaded = true;
            e.style_before = Some((w.layer, before));
        } else if props.style != w.style {
            let mut p = props;
            p.style = w.style;
            e.painter.set_layer_props(w.layer, p, false);
        }
        return;
    }
    if let Some((id, before)) = e.style_before.take() {
        if std::mem::take(&mut w.cancelled) {
            e.painter.set_layer_props(id, before, false);
            // a layer made for the window: gone again (its making is the last step)
            if std::mem::take(&mut w.made) {
                frames::history::undo(e, s);
            }
        } else {
            e.painter.commit_layer_props(id, before);
        }
    }
}

/// The most recent colours kept (the current app's: 12).
pub const RECENT_COLOURS: usize = 12;

/// A colour painted with, first among the recent ones (`#rrggbb`, as the current app keeps
/// them).
/// The colour picked from the screen, once it's come: the one painted with now, and one of
/// the recent colours.
pub fn screen_picked(s: &mut State) {
    let Some(answer) = s.screen_pick.as_ref().and_then(|p| p.answer()) else {
        return;
    };
    s.screen_pick = None;
    match answer {
        Ok([r, g, b]) => {
            let c = [r, g, b, 1.0];
            s.colour = c;
            s.colour_name = crate::shell::panel::hex_name(c);
            remember_colour(s, c);
            s.screen_picks += 1;
            s.project.note = format!("Picked {} from the screen.", s.colour_name);
        }
        Err(why) => {
            if !why.is_empty() {
                s.project.note = why;
            }
        }
    }
}

/// Starts picking a colour from the screen (not while one is being picked already).
pub fn pick_from_screen(s: &mut State) {
    if s.screen_pick.is_none() {
        s.screen_pick = Some(crate::screen_pick::pick());
    }
}

pub fn remember_colour(s: &mut State, c: [f32; 4]) {
    let h = crate::shell::panel::hex_name(c).to_lowercase();
    let r = &mut s.settings.recent_colours;
    if r.first() == Some(&h) {
        return;
    }
    r.retain(|x| *x != h);
    r.insert(0, h);
    r.truncate(RECENT_COLOURS);
}

impl Engine {
    /// The project's colour space (the painter's: the opened file's, or what Colours made
    /// it; new projects are sRGB).
    pub fn space(&self) -> krayumi_export::Space {
        self.painter.space()
    }

    pub fn new(width: u32, height: u32) -> Engine {
        Engine {
            painted_colour: None,
            style_before: None,
            gpu_link: None,
            gpu_stroke_failed: false,
            gpu_clip_sent: None,
            gpu_sent_any: false,
            put_back_failed: false,
            cpu_why: None,
            gpu_late: None,
            gpu_check: None,
            gpu_mended: 0,
            gpu_due: false,
            gpu_handoffs: 0,
            gpu_reads: GpuReads::default(),
            brush_ns: 0,
            flush_ns: 0,
            gpu_clone_sent: false,
            gpu_origin: false,
            gpu_origin_seen: Default::default(),
            gpu_style: None,
            gpu_styled: Default::default(),
            inside_at: None,
            hold: None,
            grabbed: false,
            letting_go: false,
            motion_drag: None,
            motion_live: None,
            pivot_drag: None,
            shape: ShapeHold::default(),
            taper: Taper::default(),
            filter: Filter::default(),
            shape_due: None,
            stroke_glaze: None,
            stroke_dual: None,
            shape_edit: None,
            painter: Painter::new(width, height),
            slide_after: SLIDE_AFTER,
            snap_budget: if cfg!(test) {
                std::time::Duration::MAX
            } else {
                SNAP_BUDGET
            },
            stroking: None,
            last_ms: None,
            tap: None,
            tools: tools::Tools::default(),
            paint3d: Default::default(),
            frames: frames::Frames::default(),
            float: None,
            lifts: 0,
            stroke_rgb: [0.0, 0.0, 0.0, 1.0],
            feel: brush::Feel::default(),
            twist_now: 0.0,
            clone_kept: None,
            pixel_stroke: None,
            normal_stroke: None,
            greyscale: false,
            hose_stroke: None,
            oil: None,
            wet: std::collections::HashMap::new(),
            no_steady: false,
            adjusting: Default::default(),
            colorizing: Default::default(),
            lipsync: Default::default(),
            bones: Default::default(),
            line_weight: None,
            line_fix: None,
            line_width: None,
            paper_preview: None,
            batch: None,
            handoff: None,
            scan_lines: None,
            replay: None,
            beats: Default::default(),
            importing: Default::default(),
            pdf_in: Default::default(),
            strokelog: Default::default(),
            sketch: None,
            check: Default::default(),
            past: Default::default(),
            branches: Default::default(),
            timelapse: Default::default(),
            timelapse_file: None,
            film: Default::default(),
            keep: Keep::Free,
            files: files::Files::default(),
            lines: lines::Lines::default(),
            exporter: export::Exporter::default(),
            sound: sound::Sounds::default(),
            video: video_ref::VideoFrames::default(),
            clips: clips::ClipCopies::default(),
            fill_check: fill_check::Job::default(),
            light_guide: light_guide::Cache::default(),
            scene_meshes: Default::default(),
            live: None,
            live_stroke: None,
            live_dried: 0,
            camera: pencil_test::Camera::default(),
            perform: Default::default(),
            recorder: None,
            heal: None,
            heal_inline: false,
            titles: titles::Titles::default(),
            together: together::Together::default(),
            games: Default::default(),
            game_press: false,
            links: Default::default(),
            stab: Default::default(),
            stab_preview: false,
            painted_ms: None,
            tex_ids: Default::default(),
            painted: Vec::new(),
            pen_hist: Default::default(),
            predict: false,
            ink: Default::default(),
            last_end: None,
            ink_ends: Default::default(),
            lines_edit: Default::default(),
        }
    }

    /// Lifts the selection (or the active layer's paint) to move it: the pixels move on the
    /// GPU from now on ([`Engine::float_move`]); the layer shows without them. Returns the
    /// lifted box (x0, y0, x1, y1, document pixels), empty when there's nothing to lift.
    pub fn lift(&mut self) -> Vec<f32> {
        let b = self.painter.transform_begin_lifted();
        if b.is_empty() || !self.float_from_painter(false) {
            return Vec::new();
        }
        b
    }

    /// After `painter.transform_begin()`: the lifted pixels move on the GPU from now on
    /// ([`Engine::float_move`]); the layer shows without them. False when nothing's lifted.
    pub fn float_begin(&mut self) -> bool {
        self.float_from_painter(true)
    }

    /// The lifted pixels become the GPU's picture; `show_base`: the layer shows without
    /// them now (not needed after `transform_begin_lifted`, which already does).
    fn float_from_painter(&mut self, show_base: bool) -> bool {
        let Some((rgba, x, y, w, h)) = self.painter.transform_float() else {
            return false;
        };
        if show_base {
            self.painter.transform_show_base();
        }
        self.lifts += 1;
        self.float = Some(Float {
            rgba,
            w: w as u32,
            h: h as u32,
            at: (x as f32, y as f32),
            m: IDENTITY,
            shape: Default::default(),
            lift: self.lifts,
        });
        true
    }

    /// Pixels that aren't on any layer yet (a paste) float at `at` (document pixels): the
    /// GPU shows them moving as lifted ones; whoever floated them draws them in (the
    /// painter has no transform for them, so [`Engine::float_end`] would only drop them).
    pub fn float_pixels(&mut self, rgba: Vec<u8>, w: u32, h: u32, at: (f32, f32)) {
        self.lifts += 1;
        // (a greyscale project: what's pasted or imported comes in as its greys)
        let mut rgba = rgba;
        if self.greyscale {
            greyscale::grey_rgba8(&mut rgba);
        }
        self.float = Some(Float {
            rgba,
            w,
            h,
            at,
            m: IDENTITY,
            shape: Default::default(),
            lift: self.lifts,
        });
    }

    /// Moves the lifted pixels to `m` (see [`Float::m`]): nothing is redrawn but the screen.
    pub fn float_move(&mut self, m: [f32; 6]) {
        if let Some(f) = &mut self.float {
            f.m = m;
        }
    }

    /// Ends the move: `commit` draws the pixels into the layer where they are (one undo
    /// step), otherwise they go back. Returns whether the picture changed.
    pub fn float_end(&mut self, commit: bool) -> bool {
        let Some(f) = self.float.take() else {
            return false;
        };
        if commit {
            self.painter.transform_preview(f.m);
            // a move, scale, turn or flip takes editable strokes along: they stay editable
            // (paint since the last tick that made strokes plain pixels is seen to first, so
            // only strokes still editable follow)
            let pending = self.painter.take_tainted();
            if !pending.is_empty() {
                tools::lines_tool::bake_tainted(self, &pending);
            }
            let layer = self.painter.active_layer();
            let Some(follow) = tools::lines_tool::strokes_following(self, layer) else {
                return self.painter.transform_commit();
            };
            let ok = self.painter.transform_commit_keeping(false);
            if ok {
                tools::lines_tool::follow_transform(self, layer, f.m, &follow);
            } else {
                self.painter.xf_forget();
            }
            ok
        } else {
            self.painter.transform_cancel();
            true
        }
    }

    /// A pointer on the canvas (pen or mouse, pressed). The Brush and the Eraser paint;
    /// the other tools are [`tools`]'.
    pub fn pointer(&mut self, s: &mut State, phase: Phase, p: Sample) {
        // (a game: only whoever's turn it is draws)
        if s.games.view.is_some() {
            if phase == Phase::Down && !games::may_draw(s)
                || phase != Phase::Down && !self.game_press
            {
                return;
            }
            self.game_press = phase != Phase::Up;
            if phase == Phase::Up {
                games::pressed(s);
            }
        }
        let p = Sample {
            x: games::bent(s, p.x, self.painter.width()),
            ..p
        };
        // (local builds with devtools: a drawing tool's stroke, point by point, and what each
        // point cost; any press timed)
        if krayumi_probe::active() {
            let drawing = Engine::paints(s);
            if drawing && phase == Phase::Down {
                let (w, h) = (self.painter.width(), self.painter.height());
                krayumi_probe::stroke_begin(|| krayumi_probe::Recorded {
                    brush: s.paint_brush().to_string(),
                    tool: format!("{:?}", s.tool),
                    size: s.brush_scale,
                    opacity: s.colour[3],
                    canvas: (w, h),
                    colour: [s.colour[0], s.colour[1], s.colour[2]],
                    line_layer: {
                        let a = self.painter.active_layer();
                        self.painter
                            .layers()
                            .iter()
                            .any(|l| l.id == a && l.props.lines)
                    },
                    shape_hold_ms: s.settings.shape_hold_ms,
                    points: Vec::new(),
                });
            }
            if drawing {
                krayumi_probe::stroke_point([p.x, p.y, p.pressure, p.tilt.0, p.tilt.1], p.ms);
            }
            let t = std::time::Instant::now();
            {
                let _probe = krayumi_probe::span(match phase {
                    Phase::Down => "engine.pointer.down",
                    Phase::Move => "engine.pointer.move",
                    Phase::Up => "engine.pointer.up",
                });
                self.pointer_inner(s, phase, p);
            }
            if drawing {
                krayumi_probe::stroke_point_took(t.elapsed().as_nanos() as u64);
            }
            if phase == Phase::Up {
                krayumi_probe::stroke_end();
            }
            return;
        }
        self.pointer_inner(s, phase, p);
    }

    fn pointer_inner(&mut self, s: &mut State, phase: Phase, p: Sample) {
        self.frames.gpu.input_at = Some(std::time::Instant::now());
        // drawing time (S19-T12): presses on the canvas counted; and XP's (S17-T23)
        let now = drawtime::clock();
        match phase {
            Phase::Down => {
                drawtime::press(s, true);
                s.xp.clock.down(now, p.x, p.y);
                // (a prompt being drawn: something's on its page)
                if let Some(r) = s.prompts.run.as_mut() {
                    r.strokes += 1;
                }
                // (a brush never used before: a daily challenge, S17-T24)
                if s.tool == crate::state::Tool::Brush {
                    crate::xp::note(crate::challenges::Event::Brush(s.brush_id.clone()));
                }
            }
            Phase::Move => s.xp.clock.moved(p.x, p.y),
            Phase::Up => {
                drawtime::press(s, false);
                s.xp.clock.up(now);
            }
        }
        // (the pen's twist, for the points it paints)
        self.twist_now = s.tooling.twist;
        // a sketchbook: the card's picture is its view; framing drags a frame; tools that
        // need edges aren't there yet
        let mut p = p;
        // a light source's handle: before every tool and card (#1175)
        if self.sketch.is_none()
            && !self.is_stroking()
            && tools::lamp_pointer(self, s, phase, (p.x, p.y))
        {
            return;
        }
        // manga panels being cut: drags cut and move them, taps pick one
        if s.panels_ui.open && s.panels_ui.cutting && s.page.is_some() {
            panels::pointer(self, s, phase, (p.x, p.y));
            return;
        }
        // Drawing review's proportions: taps mark the head, the eyes…
        if s.check.open && s.check.marking {
            if phase == Phase::Up {
                check::tap(self, s, (p.x, p.y));
            }
            return;
        }
        // the crop frame, while it's up: presses move, size and turn it
        if s.tooling.crop.is_some() {
            crop::pointer(s, phase, (p.x, p.y));
            return;
        }
        // the motion path, while the motion card is open: presses on it drag its keys,
        // handles and bends (elsewhere the tool works as ever)
        if self.sketch.is_none()
            && (self.motion_drag.is_some()
                || self.motion_live.is_some()
                || (phase == Phase::Down && !self.is_stroking()))
            && motion::path_pointer(self, s, phase, (p.x, p.y))
        {
            return;
        }
        // the pivot, while the motion card is open (S23-T08): placed, or its mark dragged
        if self.sketch.is_none()
            && s.motion_ui.is_some()
            && (self.pivot_drag.is_some() || (phase == Phase::Down && !self.is_stroking()))
            && motion::pivot_pointer(self, s, phase, (p.x, p.y))
        {
            return;
        }
        if self.sketch.is_some() {
            if s.sketch.framing {
                sketch::frame_pointer(self, s, phase, p.x, p.y);
                return;
            }
            if !sketch::tool_ok(s.tool) {
                if phase == Phase::Down {
                    s.project.note = "This tool isn't in a sketchbook yet: frame the part you want and send it to a project to use it.".into();
                }
                return;
            }
            (p.x, p.y) = sketch::to_world(self, p.x, p.y);
        }
        // an adjustment painted on: the pen paints where it shows
        if adjust::paint(self, s, phase, p) {
            return;
        }
        // Smudge bending a vector layer's strokes
        if s.tool == Tool::Smudge
            && s.tooling.line_bend
            && (phase != Phase::Down || !self.is_stroking())
            && (self.tools.lines.bend.is_some() || phase == Phase::Down)
            && tools::lines_tool::bend(self, s, phase, (p.x, p.y))
        {
            return;
        }
        // the Adjust panel open: a tap applies it, a drag with a filter sets it (drag to
        // adjust), no paint
        if adjust::canvas_press(self, s, phase, (p.x, p.y)) {
            return;
        }
        self.shape.steps = s.tooling.shift;
        // Edit Shape: a press on the last snapped shape's handle drags it
        if self.edit_shape_pointer(s, phase, (p.x, p.y)) {
            self.mirror_shape(s);
            // (picked again: its box and points follow the shape)
            if s.tooling.line_sel.is_some() {
                tools::lines_tool::publish(self, s);
            }
            return;
        }
        // a stroke picked up by holding the pen on it: the pen moves it, and puts it down
        if self.grabbed {
            tools::lines_tool::pointer(self, s, phase, (p.x, p.y));
            if phase == Phase::Up {
                self.grabbed = false;
                // (it stays picked: its points, box and handles can be dragged next)
                self.tools.lines.picked = s.tooling.line_sel.is_some() && s.tool != Tool::Lines;
                // (a snapped shape: its Edit shape bar comes back)
                self.reopen_shape(s);
            }
            return;
        }
        if self.letting_go {
            if phase == Phase::Up {
                self.letting_go = false;
            }
            return;
        }
        // a stroke picked from another tool: a press on it edits it (as Vector select), one
        // elsewhere only lets it go (the next press draws)
        if phase == Phase::Down && self.tools.lines.picked && !self.is_stroking() {
            if s.tool != Tool::Lines && tools::lines_tool::on_selection(self, s, (p.x, p.y)) {
                self.grabbed = true;
                tools::lines_tool::pointer(self, s, phase, (p.x, p.y));
                return;
            }
            self.tools.lines.picked = false;
            if s.tool != Tool::Lines {
                s.tooling.line_sel = None;
                s.tooling.line_view = None;
                self.letting_go = true;
                return;
            }
        }
        if phase == Phase::Down {
            // (the painter shows the frame's drawings: the GPU may have shown them alone)
            frames::catch_up(self, s);
        }
        if phase == Phase::Down && !self.is_stroking() {
            tools::sync_guides(self, s);
        }
        // Move guides: a press on a guide's point drags it, whatever the tool
        if !self.is_stroking() && tools::guide_pointer(self, s, phase, (p.x, p.y)) {
            return;
        }
        // speed or focus lines: a press on the active one's handle drags it, whatever the
        // tool
        if !self.is_stroking() && fill::pointer(self, s, phase, (p.x, p.y)) {
            return;
        }
        // Alt+click with a painting tool: the eyedropper
        if !self.is_stroking() && tools::alt_pick(self, s, phase, (p.x, p.y)) {
            return;
        }
        // painting on a text layer: asked first (the press goes no further)
        if phase == Phase::Down && !self.is_stroking() && tools::ask_rasterize(self, s) {
            self.tools.drop_press = true;
            return;
        }
        // after a colour drop's "Continue filling": a press fills with it
        if phase == Phase::Down
            && !self.is_stroking()
            && tools::colour::drop_continue(self, s, (p.x, p.y))
        {
            self.tools.drop_press = true;
            return;
        }
        if phase != Phase::Down && self.tools.drop_press {
            if phase == Phase::Up {
                self.tools.drop_press = false;
            }
            return;
        }
        // Clone's Spot heal and Patch modes: their own strokes and drags
        if heal::takes(s) && !self.is_stroking() {
            heal::pointer(self, s, phase, p);
            return;
        }
        // live watercolour's hair dryer and blot
        if live_paint::takes(self, s) && !self.is_stroking() {
            live_paint::pointer(self, s, phase, p);
            return;
        }
        // Clone: Alt+click (or the press after "Set source") sets where it copies from
        if phase == Phase::Down
            && s.tool == Tool::Clone
            && !self.is_stroking()
            && (s.tooling.alt || s.tooling.clone_setting)
        {
            s.tooling.clone_from = Some((p.x, p.y));
            s.tooling.clone_setting = false;
            self.clone_kept = None;
            return;
        }
        if phase == Phase::Up && s.tool == Tool::Clone && !s.tooling.clone_aligned {
            self.clone_kept = None;
        }
        // an image hose: its pictures along the stroke
        if (self.hose_stroke.is_some() || (hose::takes(s) && phase == Phase::Down))
            && !self.is_stroking()
        {
            hose::pointer(self, s, phase, p);
            return;
        }
        // thick paint: the Brush paints oil on a thick-paint layer
        if (self.oil.is_some() || (impasto::takes(self, s) && phase == Phase::Down))
            && !self.is_stroking()
        {
            impasto::pointer(self, s, phase, p);
            return;
        }
        // a normal-map layer: the Brush paints normals
        if (self.normal_stroke.is_some() || (normal_map::takes(self, s) && phase == Phase::Down))
            && !self.is_stroking()
        {
            normal_map::pointer(self, s, phase, p);
            return;
        }
        // pixel art: the Brush and Eraser set whole pixels, Fill fills exactly
        if (self.pixel_stroke.is_some() || (pixel_art::takes(s) && phase == Phase::Down))
            && !self.is_stroking()
        {
            pixel_art::pointer(self, s, phase, p);
            return;
        }
        if s.pixel.on && s.tool == Tool::Fill && !self.is_stroking() {
            if phase == Phase::Down {
                pixel_art::fill(self, s, (p.x, p.y));
            }
            return;
        }
        if Engine::paints(s) || self.is_stroking() {
            // pixels still being moved are put down first (the painter takes no stroke while
            // they float), as picking the brush would have
            if phase == Phase::Down && (self.float.is_some() || self.painter.transforming()) {
                tools::apply(self, s, &Action::Other("Transform: commit".into()));
                // (lifted other than by the Transform tool)
                if self.float.is_some() {
                    self.float_end(true);
                } else if self.painter.transforming() {
                    self.painter.transform_commit();
                }
            }
            match phase {
                Phase::Down => self.down(s, p.x, p.y, p.pressure, p.tilt, p.ms),
                Phase::Move => {
                    // Shift pressed during the stroke: it's drawn straight from its start
                    if s.tooling.shift && self.can_straighten(s) {
                        self.straighten(s, p);
                    } else {
                        self.moved(p.x, p.y, p.pressure, p.tilt, p.ms);
                    }
                }
                Phase::Up => {
                    // Snap to ink: the end onto ink; Close and fill: the inside filled
                    self.ink_end(s);
                    let fill = self.closes_now(s);
                    let was = self.is_stroking();
                    self.up();
                    if was {
                        self.ink_after(s, fill);
                    }
                }
            }
            // the last snapped shape's handles
            self.mirror_shape(s);
            // a stamp being dragged: where it'll land, shown till the pen lifts
            s.tooling.stamp_view = match &self.stroking {
                Some(b) if self.painter.stamp() => self.painter.stamp_preview(b),
                _ => Vec::new(),
            };
        } else {
            tools::pointer(self, s, phase, p);
        }
    }

    /// Whether a press on the canvas at this document point goes to the engine with the
    /// current tool (the Hand, and Review, move the view instead).
    pub fn takes_canvas_input(s: &State) -> bool {
        // (not while a note's place is being picked: that click is the note's)
        s.workspace != crate::state::Workspace::Review
            && s.tool != Tool::Hand
            && !s.panel.commenting
    }

    /// Carries out what the interface asked for. Returns whether the picture may have
    /// changed (the shell then shows it).
    pub fn apply(&mut self, s: &mut State, a: &Action) -> bool {
        // (a stroke that ended without waiting: its last tiles in first, #959)
        self.gpu_late_now();
        krayumi_probe::event("action", || format!("{a:?}"));
        let _probe = krayumi_probe::span("engine.action");
        // (anything asked for is activity for XP's drawing time, S17-T23; undo and redo
        // only a few in a row)
        match a {
            Action::Undo | Action::Redo => s.xp.clock.undo(drawtime::clock()),
            _ => s.xp.clock.act(drawtime::clock()),
        }
        self.apply_inner(s, a)
    }

    fn apply_inner(&mut self, s: &mut State, a: &Action) -> bool {
        // (a greyscale project: the colours painted with are greys, whatever set them)
        greyscale::enforce(s);
        self.greyscale = s.grey.on;
        if games::refuses(s, a) {
            return false;
        }
        if matches!(a, Action::Undo) {
            s.games.stroke = false;
        }
        if let Action::Other(n) = a
            && n.starts_with("Game: ")
        {
            return games::apply(self, s, n);
        }
        // (the side panel's tabs floated, docked, folded)
        if let Action::Other(n) = a
            && crate::shell::panel::act(s, n)
        {
            return true;
        }
        crate::shell::tour::note_action(s, a);
        // going from frame to frame needs nothing of the painter; anything else is done on
        // the drawings it shows (the GPU may have shown the frame alone)
        if !matches!(
            a,
            Action::GoToFrame(_)
                | Action::NextFrame
                | Action::PreviousFrame
                | Action::NextDrawing
                | Action::PreviousDrawing
                | Action::Play
                | Action::Stop
        ) {
            frames::catch_up(self, s);
        } else if !matches!(a, Action::Play | Action::Stop) {
            // (going from frame to frame is input too: the painter's own catching up and the
            // thumbnails wait until it rests, as they wait for the pen)
            self.frames.gpu.input_at = Some(std::time::Instant::now());
        }
        let edits = self.painter.edits();
        // (undo or redo: the shape being edited isn't the last any more)
        if matches!(a, Action::Undo | Action::Redo) {
            past::undone(self, s);
            self.shape_edit = None;
            s.tooling.shape_handles.clear();
            s.tooling.shape_now = None;
        }
        // courses (S17-T13): a passed final project's page kept for its certificate; the rest
        if let Action::Other(n) = a
            && let Some(id) = n.strip_prefix(crate::shell::courses_ui::PICTURE)
        {
            let (w, h) = (self.painter.width(), self.painter.height());
            if let Some(png) = crate::profile::square_png(self.painter.rgba(), w, h, 512) {
                s.courses.pictures.retain(|(k, _)| k != id);
                s.courses.pictures.push((id.to_string(), png));
            }
            return false;
        }
        if let Action::Other(n) = a
            && crate::shell::courses_ui::act(s, n)
        {
            return false;
        }
        // the monthly progress report (S17-T14)
        if let Action::Other(n) = a
            && crate::shell::reports_ui::act(s, n)
        {
            return false;
        }
        // the open drawing as the profile picture (S17-T26)
        if let Action::Other(n) = a
            && n == crate::shell::badges_ui::USE_DRAWING
        {
            let (w, h) = (self.painter.width(), self.painter.height());
            let rgba = self.painter.rgba().to_vec();
            crate::shell::badges_ui::send_picture(s, &rgba, w, h);
            return false;
        }
        // the endless daily challenge's prompts (S17-T21)
        if let Action::Other(n) = a
            && crate::shell::prompts_ui::act(s, n)
        {
            return false;
        }
        // QuickShape after the fact: the last stroke snapped to its shape (one step)
        if let Action::Other(n) = a
            && n == quickshape::SNAP_LAST
        {
            let done = self.snap_last(s);
            self.mirror_shape(s);
            return done;
        }
        // the Edit shape bar: the last snapped shape in another of its forms (one step)
        // (only the bar's own words: the Shape tool's "Shape: next", "Shape: layer"… go on
        // to the tools)
        if let Action::Other(n) = a
            && let Some(what) = n.strip_prefix("Shape: ")
            && (SHAPE_BAR.contains(&what) || what.starts_with("as "))
        {
            let changed = self.shape_bar(s, what);
            self.mirror_shape(s);
            if s.tooling.line_sel.is_some() {
                tools::lines_tool::publish(self, s);
            }
            return changed;
        }
        // pixel art's switches and its colour swap
        if let Action::Other(n) = a
            && n.starts_with("Pixel art: ")
        {
            return pixel_art::apply(self, s, n);
        }
        // normal maps
        if let Action::Other(n) = a
            && (n.starts_with("Normal map") && normal_map::apply(self, s, n))
        {
            return true;
        }
        // greyscale's switches, and Start colouring
        if let Action::Other(n) = a
            && (n.starts_with("Greyscale: ") || n.starts_with(greyscale::START))
            && greyscale::apply(self, s, n)
        {
            self.greyscale = s.grey.on;
            return true;
        }
        if let Action::Other(n) = a
            && hose::apply(s, n)
        {
            return false;
        }
        if let Action::Other(n) = a
            && n.starts_with("Thick paint: ")
        {
            return impasto::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n.starts_with("Sketch: ") || n == sketch::NEW)
        {
            return sketch::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == drills::OPEN || n.starts_with("Drills: "))
        {
            return drills::act(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == guided::OPEN || n.starts_with("Guided: "))
        {
            return guided::act(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == panels::OPEN || n.starts_with("Panels: "))
        {
            return panels::act(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == scan_lines::OPEN || n.starts_with("Scan lines: "))
        {
            return scan_lines::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && n == practice_art::OPEN
        {
            practice_art::open(self, s);
            return true;
        }
        if let Action::Other(n) = a
            && (n == frames::retime::OPEN
                || n == frames::retime::CLOSE
                || n.starts_with(frames::retime::PREFIX))
        {
            return frames::retime::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == spacing::OPEN || n == spacing::CLOSE || n.starts_with(spacing::PREFIX))
        {
            return spacing::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == frames::rate::CLOSE || n.starts_with(frames::rate::PREFIX))
        {
            let done = frames::rate::apply(self, s, n);
            frames::history::record(self, s, false);
            return done;
        }
        if let Action::Other(n) = a
            && (n == timesheet::OPEN || n == timesheet::CLOSE || n.starts_with(timesheet::PREFIX))
        {
            return timesheet::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == board::OPEN || n == board::CLOSE || n.starts_with(board::PREFIX))
        {
            return board::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == handoff::OPEN || n == handoff::CLOSE || n.starts_with(handoff::PREFIX))
        {
            return handoff::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == batch::OPEN || n == batch::CLOSE || n.starts_with(batch::PREFIX))
        {
            return batch::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == paper::OPEN || n == paper::CLOSE || n.starts_with(paper::PREFIX))
        {
            return paper::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == line_weight::OPEN || n.starts_with("Line weight: "))
        {
            return line_weight::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == library::OPEN || n.starts_with("Library: "))
        {
            return library::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == perform::OPEN || n.starts_with(perform::PREFIX))
        {
            return perform::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == boil::OPEN || n.starts_with("Boil: "))
        {
            return boil::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == bones::OPEN || n.starts_with("Bones: "))
        {
            return bones::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == replay::ITEM
                || n == replay::SHARE
                || n == replay::OPEN
                || n.starts_with("Replay: "))
        {
            return replay::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && n.starts_with("PDF: ")
            && pdf_in::apply(self, s, n)
        {
            return true;
        }
        if let Action::Other(n) = a
            && (n == game_export::OPEN || n.starts_with("Game export: "))
        {
            return game_export::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == screens::OPEN || n.starts_with("Screens: "))
        {
            return screens::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && n.starts_with("Check: ")
        {
            return check::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && (n == coach::RUN || n.starts_with("Coach: "))
        {
            return coach::apply(self, s, n);
        }
        if let Action::Other(n) = a
            && n.starts_with("Past: ")
        {
            let edits = self.painter.edits();
            past::apply(self, s, n);
            frames::history::record(self, s, self.painter.edits() != edits);
            return self.painter.edits() != edits;
        }
        if let Action::Other(n) = a
            && n.starts_with("Branches: ")
        {
            let edits = self.painter.edits();
            branches::apply(self, s, n);
            frames::history::record(self, s, self.painter.edits() != edits);
            return true;
        }
        let done = match a {
            // (a selection step undone or redone: its outline follows)
            // (while transforming: the box's own last change first)
            Action::Undo if tools::xf_step(self, s, true) => return true,
            Action::Redo if tools::xf_step(self, s, false) => return true,
            Action::Undo => {
                // (wet paint: its flow so far is a step of its own, undone first)
                live_paint::before_undo(self);
                let done = frames::history::undo(self, s);
                tools::refresh_selection(self, s);
                return done;
            }
            Action::Redo => {
                let done = frames::history::redo(self, s);
                tools::refresh_selection(self, s);
                return done;
            }
            _ => {
                if together::apply(self, s, a) {
                    true
                } else {
                    sound::apply(self, s, a);
                    if let Action::Other(n) = a
                        && (sound::mixer::apply(self, s, n)
                            || video_ref::apply(self, s, n)
                            || clips::apply(self, s, n)
                            || walk::apply(self, s, n)
                            || fill_check::apply(self, s, n)
                            || heal::apply(self, s, n)
                            || scene3d::apply(self, s, n)
                            || live_paint::apply(self, s, n)
                            || colour_script::apply(self, s, n)
                            || crate::shell::phone_ui::apply(self, s, n)
                            || light::apply(self, s, n)
                            || light_guide::apply(self, s, n)
                            || track::apply(self, s, n)
                            || anim_brush::apply(self, s, n)
                            || pencil_test::apply(self, s, n)
                            || shake::apply(self, s, n)
                            || camera::apply(self, s, n)
                            || inbetween::apply(self, s, n)
                            || smear::apply(self, s, n)
                            || finish::apply(self, s, n)
                            || recording::apply(self, s, n)
                            || particles::apply(self, s, n)
                            || webtoon::apply(self, s, n)
                            || sprite::apply(self, s, n)
                            || print::apply(self, s, n)
                            || ref_find::apply(self, s, n)
                            || labels::apply(s, n)
                            || titles::apply(self, s, n)
                            || shots::apply(self, s, n)
                            || frames::fast::apply(self, s, n))
                    {
                        return true;
                    }
                    let adjusted = matches!(a, Action::Other(n) if adjust::apply(self, s, n))
                        || matches!(a, Action::Other(n) if actions::apply(self, s, n))
                        || matches!(a, Action::Other(n) if colorize::apply(self, s, n));
                    adjusted
                        || matches!(a, Action::Other(n) if linked::apply(self, s, n))
                        || matches!(a, Action::Other(n) if crate::shell::palettes::apply(s, n))
                        || files::apply(self, s, a)
                        || matches!(a, Action::Other(n) if crop::apply(self, s, n))
                        || matches!(a, Action::Other(n) if motion::apply(self, s, n))
                        || matches!(a, Action::Other(n) if scripts::apply(self, s, n))
                        || matches!(a, Action::Other(n) if balloons::apply(self, s, n))
                        || matches!(a, Action::Other(n) if canvas_size::apply_action(self, s, n))
                        || matches!(a, Action::Other(n) if redraw::apply_action(self, s, n))
                        || matches!(a, Action::Other(n) if align::apply(self, s, n))
                        || matches!(a, Action::Other(n) if sel_stroke::apply(self, s, n))
                        || matches!(a, Action::Other(n) if colours::apply(self, s, n))
                        || matches!(a, Action::Other(n) if files::depth_action(self, s, n))
                        || matches!(a, Action::Other(n) if files::dpi_action(s, n))
                        || post::apply(self, s, a)
                        || share::apply(self, s, a)
                        || crate::shell::cloud_ui::apply(s, a)
                        || export::apply(self, s, a)
                        || tools::apply(self, s, a)
                        || frames::apply(self, s, a)
                }
            }
        };
        // a change of the selection is an undo step (with the action's own, when it made one)
        let painted = self.painter.edits() != edits;
        if self.painter.note_selection() && painted {
            self.painter.join_last_edits();
        }
        // a timeline change is an undo step (with the painter's, when the action made one)
        frames::history::record(self, s, self.painter.edits() != edits);
        done
    }

    /// Once a loop, before drawing: playback and anything else that moves with time.
    /// Returns whether the picture changed.
    pub fn tick(&mut self, s: &mut State, now: std::time::Instant) -> bool {
        let _probe = krayumi_probe::span("engine.tick");
        // the start page over a drawing never saved: its picture, for Recent (#1108)
        if s.home.current_due {
            s.home.current_due = false;
            if s.project.path.is_none() && !self.painter.is_blank() {
                self.gpu_late_now();
                frames::picture(self, s);
                let (w, h, px) = files::save::thumbnail(self);
                s.home.current = Some(std::sync::Arc::new((w, h, px)));
            }
        }
        // (a stroke that ended without waiting: its last tiles in if a frame has read them;
        // a shape about to be made from it needs them now)
        if self.shape_due.is_some() {
            self.gpu_late_now();
        } else {
            self.gpu_late_ready();
        }
        self.gpu_check_now(now);
        // a greyscale project: a colour picked since (the panel, the eyedropper, a palette,
        // the mixer) is its grey
        let greyed = greyscale::enforce(s);
        self.greyscale = s.grey.on;
        // the Brush, the Eraser and Smudge each with its own brush and size
        s.sync_tool_brush();
        // a manga page's panels undone: forgotten
        panels::prune(self, s);
        // a drill asked for in this tab, a timed round's end
        drills::tick(self, s);
        // Coach mode: your strokes for the guide under way checked
        guided::tick(self, s);
        // a brush's own steady-lines preset comes back with it
        crate::shell::engine::brushes::steady::follow(s);
        // roughs no longer inked over (undone) forgotten
        ink_over::prune(self, s);
        // (the interface shows the project's colour depth: opened, new or changed)
        s.project.deep = self.files.doc.deep;
        // the undo steps kept, as Settings says; the history as the History panel lists it
        let want = s.settings.undo_steps as usize;
        if self.painter.undo_limit() != want {
            self.painter.set_undo_limit(want);
        }
        let (done, undone) = self.painter.history_steps();
        let name = |(kind, note): (&'static str, u32)| -> String {
            if strokelog::StrokeLog::is_note(note) {
                "Stroke".into()
            } else if lines::Lines::is_note(note) {
                "Strokes edited".into()
            } else {
                kind.into()
            }
        };
        s.tooling.history_done = done.len();
        s.tooling.history = done.into_iter().chain(undone).map(name).collect();
        // the reference's "Show drawing": the drawing over the picture, when it changed
        if !self.is_stroking() {
            krayumi_probe::measure("tick.refs.mirror_tick", || {
                crate::shell::refs::mirror_tick(self, s)
            });
            krayumi_probe::measure("tick.paint3d.tick", || paint3d::tick(self, s));
            krayumi_probe::measure("tick.frames.split_frame_tick", || {
                frames::split_frame_tick(self, s)
            });
            krayumi_probe::measure("tick.mannequin.tick", || mannequin::tick(self, s, now));
        } else {
            // (the 3D view shows the stroke as it's painted)
            krayumi_probe::measure("tick.paint3d.tick_live", || paint3d::tick_live(self, s));
        }
        // Edit Shape with a slow brush: the handle's latest place, drawn once it's time
        let reshaped = tools::lines_tool::reshape_catch_up(self) | self.held_catch_up();
        // the pen rested at the end of a stroke: it snaps to a shape
        let snapped = reshaped
            | match self.shape.rest {
                Some((t, _))
                    if now.duration_since(t) >= self.shape.wait
                        && self.stroking.is_some()
                        && !self.shape.snapped
                        && (self.painter.stroke_on_gpu()
                            || self.shape.paint_cost <= self.snap_budget) =>
                {
                    self.snap_shape(s.tooling.shift, s.settings.shape_curve)
                }
                _ => false,
            };
        // the pen rested on a stroke long enough: it's picked up
        let grabbed = snapped
            | match self.hold.take() {
                Some(h) if now.duration_since(h.since) >= HOLD => self.grab_held(s, h),
                h => {
                    self.hold = h;
                    false
                }
            };
        // other paint landed on editable strokes of plain layers: they'll be plain pixels
        // (only those strokes, and the older ones under them, become plain pixels: the rest
        // stay editable)
        let t = self.painter.take_tainted();
        if !t.is_empty() {
            krayumi_probe::measure("tick.tools.lines_tool.bake_tainted", || {
                tools::lines_tool::bake_tainted(self, &t)
            });
        }
        // (changes the interface made in its last pass are steps before anything from the
        // session comes in)
        // (thick paint's helpers follow their layer's timeline, in the same step)
        let followed = krayumi_probe::measure("tick.impasto.follow", || impasto::follow(self, s));
        if followed {
            frames::show(self, s);
        }
        // (a numbered palette's colour changed: every pixel of it)
        krayumi_probe::measure("tick.pixel_art.tick", || pixel_art::tick(self, s));
        sprite::tick(self, s);
        // (a selection a tool made, let go of: its step)
        self.painter.note_selection();
        krayumi_probe::measure("tick.frames.history.record", || {
            frames::history::record(self, s, false)
        });
        // the History panel's Strokes tab
        krayumi_probe::measure("tick.past.publish", || past::publish(self, s));
        // the project's branches, as File › Versions… lists them
        krayumi_probe::measure("tick.branches.publish", || branches::publish(self, s));
        // Drawing review: the AI's answer
        let checked = krayumi_probe::measure("tick.check.tick", || check::tick(self, s));
        // (first: layers and drawings from the session join before the frames part syncs)
        let t = krayumi_probe::measure("tick.together.tick", || together::tick(self, s, now));
        let t = games::tick(self, s, now) || t;
        let f = krayumi_probe::measure("tick.files.tick", || files::tick(self, s, now));
        let x = krayumi_probe::measure("tick.export.tick", || export::tick(self, s, now));
        // (a post's frames, once the export wrote them)
        post::tick(s);
        let p = krayumi_probe::measure("tick.frames.tick", || frames::tick(self, s, now));
        // a snapped stroke kept as drawn: its shape now, a step after the stroke's (and after
        // the timeline's note of a frame it began, which joins the stroke's)
        let shaped = self.shape_due.is_some() && {
            krayumi_probe::measure("tick.frames.history.record", || {
                frames::history::record(self, s, false)
            });
            self.shape_now_due()
        };
        // a shading layer picked: its tone is painted with (once the layers are synced)
        tools::colour::tone_follow(self, s);
        // (each layer as its keys say on the frame on show)
        motion::show(self, s);
        let a = krayumi_probe::measure("tick.adjust.tick", || adjust::tick(self, s))
            | krayumi_probe::measure("tick.lipsync.tick", || lipsync::tick(self, s))
            | krayumi_probe::measure("tick.replay.tick", || replay::tick(self, s))
            | krayumi_probe::measure("tick.bones.tick", || bones::tick(self, s))
            | krayumi_probe::measure("tick.paper", || paper::tick(self, s))
            | krayumi_probe::measure("tick.board", || {
                board::tick(self, s);
                false
            })
            | krayumi_probe::measure("tick.shots", || shots::tick(self, s))
            | krayumi_probe::measure("tick.batch", || batch::tick(self, s))
            | handoff::tick(self, s)
            | krayumi_probe::measure("tick.beats.tick", || beats::tick(self, s))
            | krayumi_probe::measure("tick.import.tick", || import::tick(self, s))
            | krayumi_probe::measure("tick.pdf_in.tick", || pdf_in::tick(self, s))
            | krayumi_probe::measure("tick.film.tick", || film::tick(self, s))
            | krayumi_probe::measure("tick.share.tick", || share::tick(self, s))
            | krayumi_probe::measure("tick.player_ui.tick", || {
                crate::shell::player_ui::tick(self, s)
            });
        krayumi_probe::measure("tick.tools.keep_fill", || tools::keep_fill(self, s));
        let held = krayumi_probe::measure("tick.tools.liquify_hold", || {
            tools::liquify_hold(self, s, now)
        });
        let coloured =
            krayumi_probe::measure("tick.colorize.tick", || colorize::tick(self, s, now));
        krayumi_probe::measure("tick.timelapse.tick", || timelapse::tick(self, s));
        krayumi_probe::measure("tick.tools.lines_tool.tick", || {
            tools::lines_tool::tick(self, s)
        });
        krayumi_probe::measure("tick.layer_style_tick", || layer_style_tick(self, s));
        krayumi_probe::measure("tick.fill.tick", || fill::tick(self, s));
        krayumi_probe::measure("tick.tools.refine_tick", || tools::refine_tick(self, s));
        krayumi_probe::measure("tick.sel_stroke.tick", || sel_stroke::tick(self, s));
        krayumi_probe::measure("tick.shapes.tick", || shapes::tick(self, s));
        let linked = krayumi_probe::measure("tick.link.tick", || link::tick(self, s, now));
        if let Some(c) = self.painted_colour.take() {
            // (a stroke on a shading layer in its tone)
            let on = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
            if s.tool == Tool::Brush
                && on.and_then(|l| s.tones.get(&l)) == Some(&tools::colour::tone_of(c))
            {
                s.tone_strokes += 1;
                // (which kind: Multiply darkens, so it's a shadow; the rest light)
                let dark = on.is_some_and(|l| {
                    self.painter
                        .layers()
                        .iter()
                        .any(|x| x.id == l && x.props.blend == brush::Blend::Multiply)
                });
                if dark {
                    s.shadow_strokes += 1;
                } else {
                    s.light_strokes += 1;
                }
            }
            remember_colour(s, c);
        }
        screen_picked(s);
        let carrying = krayumi_probe::measure("tick.tools.colour.carry_tick", || {
            tools::colour::carry_tick(self, s)
        });
        // a colour drop's Spread slider goes after a while
        if s.tooling.dropped.is_some_and(|d| now >= d.until) {
            s.tooling.dropped = None;
        }
        // (after playback's: it follows the clock playback has just set)
        let n = krayumi_probe::measure("tick.sound.tick", || sound::tick(self, s, now))
            | sound::mixer::tick(self, s, now)
            | video_ref::tick(self, s)
            | clips::tick(self, s)
            | fill_check::tick(self, s)
            | heal::tick(self, s)
            | scene3d::tick(self, s)
            | live_paint::tick(self, s)
            | colour_script::tick(self, s)
            | crate::shell::phone_ui::tick(self, s)
            | finish::tick(self, s)
            | track::tick(self, s)
            | pencil_test::tick(self, s)
            | recording::tick(self, s)
            | perform::tick(self, s, now)
            | titles::tick(self, s)
            | krayumi_probe::measure("tick.light_guide.tick", || light_guide::tick(self, s));
        // (changes the interface made itself: a static layer, a clip moved or muted)
        krayumi_probe::measure("tick.frames.history.record", || {
            frames::history::record(self, s, false)
        });
        // the Normal map window's pictures follow the drawing
        let normals = krayumi_probe::measure("tick.normal_map.tick", || normal_map::tick(self, s));
        // (and a colour set during the tick: the interface shows its grey too)
        let greyed = greyed | greyscale::enforce(s);
        p | f
            | x
            | n
            | t
            | a
            | carrying
            | grabbed
            | held
            | coloured
            | linked
            | followed
            | checked
            | shaped
            | greyed
            | normals
    }

    /// The pen held still at a stroke's end, about to snap to a shape (#1128): where it
    /// rests (document px) and how far along the hold is (0–1), once it's clearly a hold
    /// (past [`HOLD_RING_LEAD`]); None otherwise, or once it has snapped.
    pub fn shape_hold_ring(&self) -> Option<((f32, f32), f32)> {
        if !self.shape.on || self.shape.snapped || self.stroking.is_none() {
            return None;
        }
        let (t, at) = self.shape.rest?;
        let gone = t.elapsed();
        if gone < HOLD_RING_LEAD {
            return None;
        }
        let span = self
            .shape
            .wait
            .saturating_sub(HOLD_RING_LEAD)
            .as_secs_f32()
            .max(0.01);
        Some((at, ((gone - HOLD_RING_LEAD).as_secs_f32() / span).min(1.0)))
    }

    /// When [`Engine::tick`] next has something to do (the shell sleeps until then).
    pub fn next_tick_at(&self, s: &State) -> Option<std::time::Instant> {
        [
            frames::next_tick_at(self, s),
            self.gpu_check.as_ref().map(|c| c.at + GPU_CHECK_AFTER),
            adjust::next_tick_at(self, s),
            lipsync::next_tick_at(self),
            replay::next_tick_at(self, s),
            beats::next_tick_at(self),
            import::next_tick_at(self),
            pdf_in::next_tick_at(self),
            film::next_tick_at(self),
            timelapse::next_tick_at(self),
            // (the AI being asked: looked at every 200 ms)
            check::waiting(self)
                .then(|| std::time::Instant::now() + std::time::Duration::from_millis(200)),
            // (a linked picture being read; the files looked at every couple of seconds)
            Some(std::time::Instant::now() + std::time::Duration::from_secs(2)),
            crate::shell::player_ui::next_tick_at(s),
            self.tools.carry.as_ref().map(|_| std::time::Instant::now()),
            s.tooling.dropped.map(|d| d.until),
            self.hold.as_ref().map(|h| h.since + HOLD),
            self.shape
                .rest
                .filter(|_| self.stroking.is_some() && !self.shape.snapped)
                .map(|(t, _)| t + self.shape.wait),
            // (the hold's ring filling: drawn again each frame while it does, #1128)
            self.shape
                .rest
                .filter(|_| self.shape.on && self.stroking.is_some() && !self.shape.snapped)
                .map(|(t, _)| {
                    (t + HOLD_RING_LEAD)
                        .max(std::time::Instant::now() + std::time::Duration::from_millis(16))
                }),
            tools::lines_tool::reshape_due(self),
            // (a held shape's latest place, when its time comes)
            self.shape
                .held_painted
                .filter(|_| self.shape.held_due)
                .map(|(t, cost)| t + cost.max(HELD_GAP)),
            files::next_tick_at(self, s),
            export::next_tick_at(self, s),
            // (a hand-off to editors: its progress looked at every 200 ms)
            self.handoff
                .as_ref()
                .map(|_| std::time::Instant::now() + std::time::Duration::from_millis(200)),
            sound::next_tick_at(self, s),
            sound::mixer::next_tick_at(s, s.playing),
            light_guide::next_tick_at(self, s),
            video_ref::next_tick_at(self, s),
            pencil_test::next_tick_at(self, s),
            recording::next_tick_at(s),
            perform::next_tick_at(self, s),
            together::next_tick_at(self, s),
            games::next_tick_at(self, s),
            crate::shell::refs::mirror_due(s, self.is_stroking()),
            tools::liquify_hold_at(self, s),
            colorize::next_tick_at(self, s),
            heal::next_tick_at(self),
            scene3d::due(s),
            live_paint::next_tick_at(self),
            // (it ticks only between strokes)
            mannequin::due(s).filter(|_| !self.is_stroking()),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// The canvas's picture (straight RGBA8, document size) and what changed in it since
    /// the last call (x, y, w, h), if anything.
    pub fn picture(&mut self, s: &State) -> Option<(&[u8], [u32; 4])> {
        frames::picture(self, s)
    }

    /// The canvas's picture made on the GPU into `comp` where it can be, otherwise the
    /// painter's as [`Engine::picture`] gives it ([`frames::gpu`]).
    pub fn picture_gpu(
        &mut self,
        s: &State,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
    ) -> frames::gpu::Pic<'_> {
        frames::gpu::picture(self, s, gpu, comp)
    }

    /// The drawings of the frames around this one go up to the GPU ahead of being shown,
    /// for `budget` at most ([`frames::gpu::ahead`]). Whether there's more to do.
    pub fn gpu_ahead(
        &mut self,
        s: &State,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
        budget: std::time::Duration,
    ) -> bool {
        frames::gpu::ahead(self, s, gpu, comp, budget)
    }

    /// The brush to paint with now: the picked one (the Eraser's own with the Eraser), in
    /// the picked colour, size and opacity, set up as the current app sets it up.
    fn brush(s: &State) -> Option<hokusai::Brush> {
        let eraser = s.tool == Tool::Eraser;
        let id = s.paint_brush();
        let src = brushes::parsed(id).or_else(|| {
            brushes::parsed(if eraser {
                brushes::DEFAULT_ERASER
            } else {
                brushes::DEFAULT_BRUSH
            })
        })?;
        let colour = if s.grey.on {
            greyscale::grey(s.colour)
        } else {
            s.colour
        };
        let [r, g, bl, _] = colour.map(|c| (c * 255.0).round() as u8);
        let mut b = brushes::setup(
            &src,
            tools::paint_scale(s),
            tools::stroke_opacity(s),
            [r, g, bl],
            eraser,
        );
        tools::tune_brush(&mut b, s);
        // a greyscale project: the brush's own hue and saturation changes go (its lightness
        // changes keep a grey grey)
        if s.grey.on {
            use hokusai::BrushSetting as B;
            for k in [B::ChangeColorH, B::ChangeColorHslS, B::ChangeColorHsvS] {
                let sv = b.get_mut(k);
                sv.base_value = 0.0;
                sv.inputs.clear();
            }
        }
        // Smudge pushes the paint on the layer; Clone copies the picture (each the current
        // app's `smudgeSource` / `cloneBrushSource`: the brush's shape and pressure kept)
        use hokusai::BrushSetting as B;
        let mut set = |k: B, v: f32| {
            let sv = b.get_mut(k);
            sv.base_value = v;
            sv.inputs.clear();
        };
        match s.tool {
            Tool::Smudge => {
                let k = s.tooling.smudge_strength.clamp(0.0, 1.0);
                set(B::Smudge, 1.0);
                set(B::SmudgeLength, 0.4 + 0.58 * k);
                set(B::SmudgeRadiusLog, 0.3);
                set(B::Eraser, 0.0);
                set(B::Opaque, 1.0);
                set(B::OpaqueMultiply, 1.0);
                set(B::OpaqueLinearize, 0.0);
            }
            Tool::Clone => {
                set(B::Opaque, 1.0);
                set(B::OpaqueLinearize, 0.0);
                set(B::Smudge, 0.0);
                set(B::Eraser, 0.0);
            }
            _ => {}
        }
        Some(b)
    }

    /// The painter's next strokes textured as the current brush is (strands, a picture tip,
    /// grain), before a stroke starts.
    fn style_strokes(&mut self, s: &State) {
        let t = brushes::texture_now(s);
        brushes::style(&mut self.painter, &t, &mut self.tex_ids);
    }

    /// Whether the tool paints on the canvas.
    pub fn paints(s: &State) -> bool {
        matches!(
            s.tool,
            Tool::Brush | Tool::Eraser | Tool::Smudge | Tool::Clone
        )
    }

    pub fn is_stroking(&self) -> bool {
        self.stroking.is_some()
    }

    /// A stroke's sample (canvas pixels; pressure 0–1; tilt −1–1; the input's time in ms).
    /// The reference layer a Brush stroke now stays inside (Procreate's reference layer, for
    /// painting): one that's there and isn't the layer painted on.
    fn inside_of(&self, s: &State) -> Option<u32> {
        let r = s.tooling.paint_inside;
        (r != 0
            && s.tool == Tool::Brush
            && self.painter.active_layer() != r
            && self.painter.layers().iter().any(|l| l.id == r))
        .then_some(r)
    }

    /// A plain stroke begun: held inside the reference's lines (the shape where it began,
    /// the colour tucked 2 px under the lines) when `inside_at` says.
    /// The stroke's glaze and dual brush given back to a stroke begun again in its place
    /// (the painter let go of them with the stroke dropped): a snapped shape keeps the
    /// brush's opacity.
    fn stroke_setup_again(&mut self) {
        self.painter.set_glaze(self.stroke_glaze);
        self.painter.set_dual_brush(self.stroke_dual.clone());
    }

    fn begin_plain(&mut self) -> bool {
        match self.inside_at {
            Some((x, y, r, gap)) => self.painter.begin_stroke_inside(x, y, &[r], gap, 2),
            None => self.painter.begin_stroke(),
        }
    }

    pub fn down(&mut self, s: &State, x: f32, y: f32, pressure: f32, tilt: (f32, f32), ms: u32) {
        // (a stroke that ended without waiting: its last tiles in first, #959; its paint off
        // the canvas only if this stroke is the painter's, which the painter sees to)
        self.gpu_late_tiles_now();
        let _probe = krayumi_probe::span("engine.down");
        frames::catch_up(self, s);
        // the stroke's colour (strayed once, as the brush says) and feel: the view's zoom
        // (speeds on screen), the second colour to blend to by pressure and tilt
        let dynamics = brushes::colour_dynamics(s.paint_brush());
        let brushing = s.tool == Tool::Brush;
        let seed = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos()))
            ^ (self.lifts as u32).wrapping_mul(2_246_822_519);
        self.stroke_rgb = if brushing {
            brushes::stroke_colour(s.colour, &dynamics, seed)
        } else {
            s.colour
        };
        // (a greyscale project: the brush's own colour changes stay grey)
        if s.grey.on {
            self.stroke_rgb = greyscale::grey(self.stroke_rgb);
        }
        self.feel = brush::Feel {
            view_zoom: s.view.zoom.max(0.01),
            barrel: s.tooling.twist,
            mix_to: (brushing && dynamics.mixes()).then(|| {
                let c = if s.grey.on {
                    greyscale::grey(s.colour2)
                } else {
                    s.colour2
                };
                [c[0], c[1], c[2]]
            }),
            mix_by_pressure: dynamics.pressure_mix,
            mix_by_tilt: dynamics.tilt_mix,
        };
        // (a tool laying the colour: it's one of the recent colours)
        if matches!(
            s.tool,
            Tool::Brush | Tool::Fill | Tool::Shape | Tool::Gradient | Tool::Pen | Tool::Text
        ) {
            self.painted_colour = Some(s.colour);
        }
        // Snap to ink: the stroke starts on ink close by; Shift: a line from the last end
        let (x, y) = self.ink_begin(s, x, y);
        let line_from = self.line_from(s);
        // (where the pen landed, before Shift's line moves its end onto a 15° step)
        let landed = (x, y);
        // (Shift's line from the last end goes in 15° steps, as every tool's Shift does)
        let (x, y) = match &line_from {
            Some(l) if !s.tooling.guides.grid.on => {
                tools::snap_angle((l.x, l.y), (x, y), tools::SNAP_DEG)
            }
            _ => (x, y),
        };
        self.keep = self.keep_for(s, x, y);
        let (x, y) = match &self.keep {
            Keep::Along { origin, u } => {
                let q = tools::guides::project(*origin, *u, [x, y]);
                (q[0], q[1])
            }
            // (Shift with the grid on: the stroke starts on a grid crossing)
            Keep::Deciding { origin, .. } => (origin[0], origin[1]),
            _ => (x, y),
        };
        // Clone: Alt+click (or a press after "Set source") sets where it copies from; a
        // stroke copies from there (the offset kept for later strokes when aligned)
        if s.tool == Tool::Clone {
            let Some(b) = Engine::brush(s) else { return };
            let Some((dx, dy)) = self.clone_offset(s, (x, y)) else {
                return;
            };
            // (the GPU paints a clone stroke too: it copies from its own copy of the picture
            // as the stroke began, `gpu_clone`)
            let gpu = self.gpu_paints() && !self.ink_replay_why();
            self.painter.set_gpu_strokes(gpu);
            self.painter.set_gpu_smudge(false);
            self.gpu_style_decide(gpu);
            self.gpu_stroke_failed = false;
            self.gpu_clip_sent = None;
            self.gpu_sent_any = false;
            self.gpu_clone_sent = false;
            let t = &s.tooling;
            if !self
                .painter
                .begin_clone_stroke(dx, dy, t.clone_all_layers, t.clone_heal)
            {
                return;
            }
            self.clone_kept = Some((dx, dy));
            self.start_stroke(s, b, x, y, pressure, tilt, ms);
            return;
        }
        // the brush's texture (tip, grain, strands…), for an editable stroke too
        self.style_strokes(s);
        // the blend mode the Brush paints in (the painter leaves it out where it can't be:
        // the eraser, watercolour, a line stroke, a mask)
        self.painter.set_paint_blend(if s.tool == Tool::Brush {
            s.panel.paint_blend
        } else {
            brush::Blend::Normal
        });
        // a glazing brush: painted whole at full strength, laid over at its opacity
        self.stroke_glaze = brushes::glazes_now(s).then(|| tools::stroke_opacity(s));
        self.painter.set_glaze(self.stroke_glaze);
        // a dual brush: its second brush along the same stroke, combined as it says
        let dual = (s.tool == Tool::Brush)
            .then(|| brushes::texture(s.paint_brush()).dual_brush)
            .flatten()
            .and_then(|d| {
                let src = brushes::parsed(&d.id)?;
                let [r, g, bl, _] = s.colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                let b2 =
                    brushes::setup(&src, tools::paint_scale(s) * d.size, 1.0, [r, g, bl], false);
                Some((b2, d.engine_mode()))
            });
        self.stroke_dual = dual.clone();
        self.painter.set_dual_brush(dual);
        // (the GPU paints the stroke where it can; a stroke drawn again (to end on ink,
        // straight) too, the one it replaces put back at once, `abandon_stroke`; if that
        // couldn't be, its paint is still on the GPU till the next frame: the painter's)
        let gpu = self.gpu_paints() && !self.ink_replay_why();
        self.painter.set_gpu_strokes(gpu);
        self.gpu_style_decide(gpu);
        if gpu
            && let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            // (a sketchbook's strokes are painted in a window of the page, the tiles they
            // reach and read put up as they come: smudging too, #960)
            self.painter.set_gpu_smudge(c.smudges(&link.gpu));
        }
        self.gpu_stroke_failed = false;
        self.gpu_sent_any = false;
        self.gpu_clip_sent = None;
        // on a vector layer, the Brush paints a line stroke (kept as the current app keeps it),
        // and the Eraser an erase mark (or takes whole lines)
        let b = match self
            .line_brush(s)
            .filter(|_| matches!(s.tool, Tool::Brush | Tool::Eraser))
        {
            Some((b, rec)) => {
                self.lines.recording = Some(rec);
                b
            }
            None => {
                let Some(mut b) = Engine::brush(s) else {
                    return;
                };
                if brushes::glazes_now(s) {
                    // (the stroke's opacity is the glaze's cap, laid over when it's done)
                    if let Some(src) = brushes::parsed(s.paint_brush()) {
                        brush::set_opacity(&mut b, src.get(BrushSetting::Opaque), 1.0);
                    }
                }
                if self.stroke_rgb != s.colour {
                    let [r, g, bl, _] = self
                        .stroke_rgb
                        .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                    brush::set_brush_rgb(&mut b, r, g, bl);
                }
                // (x, y, the reference, the gap: its gaps closed as the fill's are)
                let gap = if s.panel.close_gaps {
                    s.settings.fill_gap_engine()
                } else {
                    0
                };
                self.inside_at = self.inside_of(s).map(|r| (x, y, r, gap));
                self.begin_plain();
                b
            }
        };
        match line_from {
            Some(from) => {
                self.begin_with_line(s, b, from, (x, y), pressure, tilt, ms);
                // (a pen wobbles as it lands and lifts: that isn't a stroke on from the
                // line, only a move past a few pixels on screen is)
                self.ink.line_slop = Some((
                    landed.0,
                    landed.1,
                    ink::LINE_SLOP_PX / s.view.zoom.max(0.01),
                ));
            }
            None => self.start_stroke(s, b, x, y, pressure, tilt, ms),
        }
        // Snap shapes: the stroke's points kept, for a rest at its end
        self.shape = ShapeHold {
            pts: vec![(x, y, pressure)],
            rest: None,
            tol: 4.0 / s.view.zoom.max(1e-3),
            // (not for live watercolour: a wet wash doesn't snap to a shape)
            on: s.settings.quick_shape
                && matches!(s.tool, Tool::Brush | Tool::Eraser)
                && live_paint::cfg_of(s).is_none(),
            snapped: false,
            edit: None,
            held: None,
            held_painted: None,
            held_due: false,
            slide: None,
            erasing: s.tool == Tool::Eraser,
            steps: false,
            last: None,
            steady: vec![(x, y)],
            hook: quickshape::END_HOOK_PX / s.view.zoom.max(1e-3),
            fitted: Vec::new(),
            alts: Vec::new(),
            pen: vec![(x, y, pressure, tilt, ms)],
            along: None,
            drawn: Vec::new(),
            wait: std::time::Duration::from_millis(s.settings.shape_hold_ms.clamp(200, 1500) as u64),
            px: 1.0 / s.view.zoom.max(1e-3),
            recent: std::collections::VecDeque::from([(x, y, ms)]),
            steady_at: Some((x, y)),
            gone: 0.0,
            loose: None,
            shift_was: s.tooling.shift,
            paint_cost: std::time::Duration::ZERO,
            snap_cost: None,
        };
        // pressed on a stroke that can be picked up: held there, it is ([`Engine::tick`])
        self.hold = None;
        if s.tool == Tool::Brush && !self.no_steady {
            let layer = self.painter.active_layer();
            let on_stroke = if s.settings.hold_to_move {
                tools::lines_tool::stroke_at(self, s, layer, (x, y))
            } else {
                None
            };
            // (on a stroke: picked up; elsewhere, if asked: the colour picked, #1162)
            // (the pick is the pen's: a mouse has Alt and the eyedropper)
            if on_stroke.is_some() || (s.settings.hold_to_pick && s.tooling.pen_input) {
                self.hold = Some(Hold {
                    at: (x, y),
                    since: std::time::Instant::now(),
                    tol: 4.0 / s.view.zoom.max(1e-3),
                    layer,
                    id: on_stroke,
                });
            }
        }
    }

    /// Edit Shape: the pen on the last snapped shape (the Brush). A press on a handle drags
    /// it (the stroke drawn along the shape as it changes; one step when the pen lifts); a
    /// press anywhere else ends the editing. Whether this took the pointer.
    fn edit_shape_pointer(&mut self, s: &mut State, phase: Phase, at: (f32, f32)) -> bool {
        let Some(ed) = self.shape_edit.as_mut() else {
            return false;
        };
        if s.tool != Tool::Brush {
            self.put_shape_down();
            return false;
        }
        match phase {
            Phase::Down => {
                let r = 14.0 / s.view.zoom.max(1e-3);
                let hit = edit_handles(ed)
                    .iter()
                    .position(|q| (q.0 - at.0).hypot(q.1 - at.1) <= r);
                match hit {
                    Some(i) => {
                        ed.dragging = Some(i);
                        ed.tapped = Some(i);
                        ed.from = Some(ed.shape.clone());
                        true
                    }
                    // Edit on: the outline turns and sizes it, anywhere else moves it
                    None if ed.moving => {
                        let turn = quickshape::turns_from_outline(&ed.shape)
                            && quickshape::on_outline(&ed.shape, at, r);
                        // (a 3D form: a drag on it turns it round in 3D, off it moves it)
                        let solid = ed.shape.solid().is_some();
                        ed.grab = Some(if solid && solid::contains(&ed.shape, at) {
                            ShapeGrab::Orbit(ed.shape.clone(), at)
                        } else if solid {
                            ShapeGrab::Move(ed.shape.clone(), at)
                        } else if turn {
                            ShapeGrab::Turn(ed.shape.clone(), at)
                        } else {
                            ShapeGrab::Move(ed.shape.clone(), at)
                        });
                        true
                    }
                    None => {
                        self.put_shape_down();
                        // (its bar and handles gone at once, whatever the press does next)
                        self.mirror_shape(s);
                        false
                    }
                }
            }
            Phase::Move if ed.grab.is_some() => {
                // (moved or turned whole: the map from where it began, so a slow brush's
                // stroke can slide as pixels; an orbit draws it anew)
                let mut m = None;
                let Some(grab) = ed.grab.as_ref() else {
                    return false;
                };
                let next = match grab {
                    ShapeGrab::Turn(base, from) => {
                        let pv = quickshape::pivot(base);
                        let (k, rot) = quickshape::follow(pv, *from, at, s.tooling.shift);
                        m = Some(slide_map(pv, 1.0, 0.0, k, rot));
                        quickshape::transform(base, pv, k, rot)
                    }
                    ShapeGrab::Move(base, from) => {
                        let (dx, dy) = (at.0 - from.0, at.1 - from.1);
                        m = Some([1.0, 0.0, 0.0, 1.0, dx, dy]);
                        quickshape::translated(base, dx, dy)
                    }
                    ShapeGrab::Orbit(base, from) => match base.solid() {
                        Some(sd) => solid::orbit(base, &sd, at.0 - from.0, at.1 - from.1),
                        None => base.clone(),
                    },
                };
                ed.shape = next.clone();
                let (layer, id) = (ed.layer, ed.id.clone());
                let back = back_of(ed);
                self.tools.lines.reshape_m = m;
                tools::lines_tool::reshape_live(self, layer, &id, &next, back);
                true
            }
            Phase::Up if ed.grab.is_some() => {
                ed.grab = None;
                let before = self.undo_depth();
                tools::lines_tool::reshape_end(self);
                self.join_shape_step(before);
                true
            }
            Phase::Move => {
                let Some(i) = ed.dragging else { return false };
                // (a little way first: a tap's tremor is no drag)
                if ed.tapped.is_some() {
                    let h = edit_handles(ed);
                    if h.get(i).is_some_and(|q| {
                        (q.0 - at.0).hypot(q.1 - at.1) < 3.0 / s.view.zoom.max(1e-3)
                    }) {
                        return true;
                    }
                    ed.tapped = None;
                }
                // (a 3D form's handles are on its face, and its depth's last)
                ed.shape = solid::move_handle(&ed.shape, i, at, s.tooling.shift);
                let (layer, id, next) = (ed.layer, ed.id.clone(), ed.shape.clone());
                let back = back_of(ed);
                // (shifted whole, not reshaped: a slow brush's stroke can slide as pixels)
                self.tools.lines.reshape_m = ed.from.as_ref().and_then(|f| shifted_whole(f, &next));
                tools::lines_tool::reshape_live(self, layer, &id, &next, back);
                true
            }
            Phase::Up => {
                if ed.dragging.take().is_none() {
                    return false;
                }
                // a tap on a curve's anchor: its next way
                if let Some(i) = ed.tapped.take()
                    && let Some(next) = quickshape::cycle_anchor(&ed.shape, i)
                {
                    ed.shape = next.clone();
                    let (layer, id) = (ed.layer, ed.id.clone());
                    let back = back_of(ed);
                    tools::lines_tool::reshape_live(self, layer, &id, &next, back);
                }
                let before = self.undo_depth();
                tools::lines_tool::reshape_end(self);
                self.join_shape_step(before);
                true
            }
        }
    }

    /// Whether the pen rests at the stroke's end (ProCraft's stillness test): its place
    /// averaged over the last 30 ms, moves of it under 0.6 screen px left out, resting while
    /// it stays within 3 screen px of where the rest began, and only once the stroke has gone
    /// 15 screen px (a dab never snaps). The rest starts again from where it went past.
    fn shape_rest(&mut self, x: f32, y: f32, ms: u32) {
        let h = &mut self.shape;
        h.recent.push_back((x, y, ms));
        while h
            .recent
            .front()
            .is_some_and(|q| ms.wrapping_sub(q.2) > HOLD_AVERAGE_MS && h.recent.len() > 1)
        {
            h.recent.pop_front();
        }
        let n = h.recent.len() as f32;
        let avg = h
            .recent
            .iter()
            .fold((0.0, 0.0), |a, q| (a.0 + q.0 / n, a.1 + q.1 / n));
        // (jitter under the dead zone: the average as it was)
        let at = match h.steady_at {
            Some(a) if (avg.0 - a.0).hypot(avg.1 - a.1) < HOLD_DEAD_PX * h.px => a,
            _ => avg,
        };
        h.steady_at = Some(at);
        if h.gone < HOLD_AFTER_PX * h.px {
            h.rest = None;
            return;
        }
        let still = h
            .rest
            .is_some_and(|(_, a)| (at.0 - a.0).hypot(at.1 - a.1) <= HOLD_TRAVEL_PX * h.px);
        if !still {
            h.rest = Some((std::time::Instant::now(), at));
        }
    }

    /// Snap shapes: the stroke so far, if it's clearly a line, polyline, curve, triangle,
    /// rectangle, circle or ellipse, is painted again as that clean shape (the hand-drawn one
    /// dropped), at its average pressure; the pen's moves then change nothing until it lifts.
    /// `curved`: shapes with corners come out as a smooth curve through them (the current
    /// app's "Curved").
    fn snap_shape(&mut self, perfect: bool, curved: bool) -> bool {
        let _probe = krayumi_probe::span("shape.snap");
        let rest = self.shape.rest.take();
        // (the stroke as steadied, to where the pen rests: Smoothing's string still slack)
        let mut pts = self.shape.steady.clone();
        if let (Some(&end), Some(&(x, y, _))) = (pts.last(), self.shape.pts.last())
            && (end.0 - x).hypot(end.1 - y) > 0.5
        {
            pts.push((x, y));
        }
        let mut found = quickshape::candidates_with(&pts, self.shape.hook, curved);
        if found.is_empty() {
            return false;
        }
        let shape = found.remove(0);
        self.shape.alts = found.iter().map(|c| c.kind).collect();
        self.shape.fitted = pts;
        // the pen along the stroke, the hold that snapped it left off (its pressure isn't the
        // stroke's, and it took no way)
        let mut pen = self.shape.pen.clone();
        if let Some(at) = rest
            .map(|r| r.1)
            .or(self.shape.pts.last().map(|p| (p.0, p.1)))
        {
            let tol = self.shape.tol;
            while pen.len() > 2 && {
                let q = pen[pen.len() - 2];
                (q.0 - at.0).hypot(q.1 - at.1) < tol
            } {
                pen.pop();
            }
        }
        self.shape.along = Some(quickshape::Along::of(&pen));
        let n = self.shape.pts.len().max(1) as f32;
        let pressure = self.shape.pts.iter().map(|p| p.2).sum::<f32>() / n;
        let mut edit = quickshape::editable(&shape, pressure);
        // (Shift held: its perfect form, a circle, a square, an even triangle, a line at 15°)
        if perfect {
            edit = quickshape::perfect(&edit);
        }
        let at = self.shape.pts.last().map_or((0.0, 0.0), |p| (p.0, p.1));
        let base = edit.clone();
        let t0 = std::time::Instant::now();
        let done = self.paint_shape(edit);
        if done {
            self.shape.held = Some((base, at));
            self.shape.snap_cost = Some(t0.elapsed());
        }
        done
    }

    /// The last snapped shape's handles and the shape itself, for the interface.
    fn mirror_shape(&self, s: &mut State) {
        s.tooling.shape_handles = self
            .shape_edit
            .as_ref()
            .map(edit_handles)
            .unwrap_or_default();
        s.tooling.shape_solid = self
            .shape_edit
            .as_ref()
            .is_some_and(|e| e.shape.solid().is_some());
        s.tooling.shape_now = self.shape_edit.as_ref().map(|e| e.shape.clone());
        s.tooling.shape_kept = self.shape_edit.as_ref().and_then(|e| e.kept.clone());
        s.tooling.shape_moving = self.shape_edit.as_ref().is_some_and(|e| e.moving);
        s.tooling.shape_alts = self
            .shape_edit
            .as_ref()
            .map(|e| e.alts.clone())
            .unwrap_or_default();
    }

    /// The Edit shape bar's choice (see [`quickshape::bar_apply`]): the stroke drawn again
    /// in that form, one step; Straight / Curved also kept for the next shapes (Settings'
    /// "Curved shapes", as the current app keeps it).
    fn shape_bar(&mut self, s: &mut State, what: &str) -> bool {
        let Some(ed) = self.shape_edit.as_mut() else {
            return false;
        };
        // (Straight / Curved on an open stroke is kept for the next ones)
        let open = matches!(
            &ed.shape,
            quickshape::EditShape::Poly { closed: false, .. }
                | quickshape::EditShape::Curve { closed: false, .. }
        );
        match what {
            "straight" if open => s.settings.shape_curve = false,
            "curved" if open => s.settings.shape_curve = true,
            _ => {}
        }
        if what == "edit" {
            ed.moving = !ed.moving;
            ed.grab = None;
            return true;
        }
        let next = match what {
            // another kind it could be: fitted again to the stroke as drawn
            w if w.starts_with("as ") => {
                let Some(kind) = quickshape::Kind::from_word(&w[3..]) else {
                    return false;
                };
                let Some(shape) = quickshape::as_kind(kind, &ed.stroke) else {
                    return false;
                };
                let now = quickshape::kind_of(&ed.shape);
                if now == kind {
                    return false;
                }
                // (the kind it was is one of the choices now)
                ed.alts.retain(|k| *k != kind);
                ed.alts.insert(0, now);
                ed.kept = None;
                ed.loose = None;
                quickshape::editable(&shape, quickshape::pressure(&ed.shape))
            }
            // one straight line, the curve kept to go back to
            "line" => {
                let Some(l) = quickshape::as_line(&ed.shape) else {
                    return false;
                };
                ed.kept = Some(ed.shape.clone());
                l
            }
            // corners or a curve, fitted again to the stroke as drawn (a Bézier through its
            // bends, or straight pieces between them)
            "straight" | "curved" if open && !ed.stroke.is_empty() => {
                let kind = if what == "curved" {
                    quickshape::Kind::Curve
                } else {
                    quickshape::Kind::Polyline
                };
                let Some(shape) = quickshape::as_kind(kind, &ed.stroke) else {
                    return false;
                };
                let now = quickshape::kind_of(&ed.shape);
                if now == kind {
                    return false;
                }
                ed.kept = None;
                quickshape::editable(&shape, quickshape::pressure(&ed.shape))
            }
            // back from the straight line: the curve it was, corners or smooth
            "straight" | "curved"
                if ed.kept.is_some() && quickshape::handles(&ed.shape).len() == 2 =>
            {
                let Some(mut k) = ed.kept.take() else {
                    return false;
                };
                if let quickshape::EditShape::Poly { smooth, .. } = &mut k {
                    *smooth = what == "curved";
                }
                k
            }
            // made perfect: the shape as it was kept, to go back to
            "perfect" => {
                let Some(n) = quickshape::bar_apply(&ed.shape, what) else {
                    return false;
                };
                if !quickshape::is_perfect(&ed.shape) {
                    ed.loose = Some(ed.shape.clone());
                }
                n
            }
            // and back: as it was (where it is now), or loosened (drawn perfect)
            "free" => {
                let Some(n) = quickshape::loosen(&ed.shape, ed.loose.as_ref()) else {
                    return false;
                };
                ed.loose = None;
                n
            }
            // made 3D: a solid turned to show its side and top, as deep as reads well; and
            // flat again
            "solid" => {
                if ed.shape.solid().is_some() || solid::name(&ed.shape).is_none() {
                    return false;
                }
                ed.shape.with_solid(Some(solid::first(&ed.shape)))
            }
            "flat" => {
                if ed.shape.solid().is_none() {
                    return false;
                }
                ed.shape.with_solid(None)
            }
            _ => match quickshape::bar_apply(&ed.shape, what) {
                Some(n) => n,
                None => return false,
            },
        };
        // (a shape with no 3D form, now: flat)
        let next = if solid::name(&next).is_none() {
            next.with_solid(None)
        } else {
            next
        };
        ed.shape = next.clone();
        let (layer, id) = (ed.layer, ed.id.clone());
        let back = back_of(ed);
        tools::lines_tool::reshape_live(self, layer, &id, &next, back);
        let before = self.undo_depth();
        tools::lines_tool::reshape_end(self);
        self.join_shape_step(before);
        true
    }

    /// A held snapped shape following the pen (see [`Engine::pointer`]'s moves).
    pub(crate) fn follow_held(&mut self, x: f32, y: f32) {
        let Some((base, from)) = self.shape.held.clone() else {
            return;
        };
        if self.stroking.is_none() {
            return;
        }
        self.shape.last = Some((x, y));
        // (a slow brush, sliding: the pixels follow, nothing is painted)
        if let Some(sl) = self.shape.slide.as_mut() {
            let (k, r) = quickshape::follow(sl.pv, from, (x, y), self.shape.steps);
            sl.to = Some(quickshape::transform(&base, sl.pv, k, r));
            let m = slide_map(sl.pv, sl.k0, sl.r0, k, r);
            self.slide_show(m);
            self.shape.held_due = false;
            return;
        }
        let now = std::time::Instant::now();
        // (again as soon as the last one's cost has gone by, at most every 4 ms: a heavy
        // brush keeps up, a light one follows every move; the tick catches up the last)
        if self
            .shape
            .held_painted
            .is_some_and(|(t, cost)| now.duration_since(t) < cost.max(HELD_GAP))
        {
            self.shape.held_due = true;
            return;
        }
        self.shape.held_due = false;
        let pv = quickshape::pivot(&base);
        let (k, r) = quickshape::follow(pv, from, (x, y), self.shape.steps);
        // (the snap itself was slow to paint: the shape as it snapped slides as pixels from
        // this first move, rather than being painted again first)
        if let Some(cost) = self.shape.snap_cost.take()
            && cost > self.slide_after
            && !self.shape.erasing
            && self.shape.held_painted.is_none()
        {
            self.slide_begin(pv, 1.0, 0.0);
            if let Some(sl) = self.shape.slide.as_mut() {
                sl.to = Some(quickshape::transform(&base, sl.pv, k, r));
                let m = slide_map(sl.pv, sl.k0, sl.r0, k, r);
                self.slide_show(m);
                return;
            }
        }
        let next = quickshape::transform(&base, pv, k, r);
        if self.shape.edit.as_ref() == Some(&next) {
            return;
        }
        let held = self.shape.held.take();
        self.paint_shape(next);
        self.shape.held = held;
        let cost = now.elapsed();
        self.shape.held_painted = Some((now, cost));
        // (too slow to paint at every move: slides as pixels from now on)
        if cost > self.slide_after && !self.shape.erasing {
            self.slide_begin(pv, k, r);
        }
    }

    /// The held shape just painted (at scale `k`, turn `r` about `pv`) lifted as pixels: the
    /// layer without it, it floating over, moved by [`Engine::follow_held`] from now on.
    fn slide_begin(&mut self, pv: (f32, f32), k: f32, r: f32) {
        let _probe = krayumi_probe::span("shape.slide_begin");
        if self.float.is_some() || self.painter.transforming() {
            return;
        }
        // (painted by the GPU: its pixels are read back from there, the painter hasn't them;
        // in a sketchbook the painter takes the stroke over first, and lifts it as it lifts
        // its own)
        if self.painter.stroke_on_gpu() {
            // (a blend stroke too, #960: its buffer is laid over the layer's own source as it
            // goes, which is what's read back)
            // (a styled layer too: what the GPU has of its own pixels is read back, the
            // painter's look of it made again once the stroke's dropped)
            // (a mask too: the mask's own source is read back)
            if self.sketch.is_none() {
                self.slide_begin_gpu(pv, k, r);
                return;
            }
            self.gpu_give_up("a held shape slid in a sketchbook");
        }
        // (where it was painted: the tiles the stroke changed; a sketchbook's page has no
        // edges)
        let (w, h) = if self.sketch.is_some() {
            (i32::MAX, i32::MAX)
        } else {
            (self.painter.width() as i32, self.painter.height() as i32)
        };
        let lo = if self.sketch.is_some() { i32::MIN } else { 0 };
        let keys = self.painter.stroke_keys();
        if keys.is_empty() {
            return;
        }
        let ts = hokusai::TILE_SIZE as i32;
        let x0 = (keys.iter().map(|k| k.0).min().unwrap_or(0) * ts).max(lo);
        let y0 = (keys.iter().map(|k| k.1).min().unwrap_or(0) * ts).max(lo);
        let x1 = ((keys.iter().map(|k| k.0).max().unwrap_or(0) + 1) * ts).min(w);
        let y1 = ((keys.iter().map(|k| k.1).max().unwrap_or(0) + 1) * ts).min(h);
        // (too big to lift: it goes on painting)
        if x0 >= x1 || y0 >= y1 || (x1 - x0) as i64 * (y1 - y0) as i64 > 4096 * 4096 {
            return;
        }
        // (what the stroke paints: the mask while it's edited)
        let layer = self.painter.active_layer();
        let with = self.painter.painted_rgba_box(layer, x0, y0, x1, y1);
        self.painter.cancel_stroke();
        let without = self.painter.painted_rgba_box(layer, x0, y0, x1, y1);
        // (its pixels: what painting it changed, the rest clear)
        let mut crop = vec![0u8; with.len()];
        for ((o, a), b) in crop
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(with.as_chunks::<4>().0)
            .zip(without.as_chunks::<4>().0)
        {
            if a != b {
                *o = *a;
            }
        }
        self.float_pixels(
            crop,
            (x1 - x0) as u32,
            (y1 - y0) as u32,
            (x0 as f32, y0 as f32),
        );
        self.shape.slide = Some(Slide {
            pv,
            k0: k,
            r0: r,
            to: None,
        });
        self.slide_show(IDENTITY);
    }

    /// [`Engine::slide_begin`] for a shape the GPU painted: its tiles read back from the GPU
    /// (the shape) against the painter's (without it), then put back on the GPU as they were.
    fn slide_begin_gpu(&mut self, pv: (f32, f32), k: f32, r: f32) {
        let _probe = krayumi_probe::span("shape.slide_begin_gpu");
        let keys = self.painter.gpu_stroke_keys();
        let Some(link) = self.gpu_link.clone() else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        let layer = self.painter.active_layer();
        // (the mask's own source while it's painted)
        let src = frames::gpu::stroke_source(&self.painter, layer);
        // (what's waiting is painted first, then read)
        self.gpu_send();
        let back = {
            let Ok(mut c) = link.comp.try_borrow_mut() else {
                return;
            };
            let Some(c) = c.as_mut() else {
                return;
            };
            match c.read_tiles(&link.gpu, src, &keys) {
                Ok(b) => b,
                Err(_) => return,
            }
        };
        let ts = hokusai::TILE_SIZE as i32;
        let (w, h) = (self.painter.width() as i32, self.painter.height() as i32);
        let x0 = keys.iter().map(|k| k.0).min().unwrap_or(0) * ts;
        let y0 = keys.iter().map(|k| k.1).min().unwrap_or(0) * ts;
        let x1 = (keys.iter().map(|k| k.0).max().unwrap_or(0) + 1) * ts;
        let y1 = (keys.iter().map(|k| k.1).max().unwrap_or(0) + 1) * ts;
        let [x0, y0, x1, y1] = [x0.max(0), y0.max(0), x1.min(w), y1.min(h)];
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // (a tile the GPU has nothing in: clear there)
        let blank: krayumi_gpu::TilePx = [[[0; 4]; 64]; 64];
        let over: std::collections::HashMap<(i32, i32), &krayumi_gpu::TilePx> = back
            .iter()
            .map(|(k, t)| (*k, t.as_deref().unwrap_or(&blank)))
            .collect();
        let with = self
            .painter
            .painted_rgba_box_over(layer, x0, y0, x1, y1, &over);
        self.painter.cancel_stroke();
        // (without it: after the stroke's dropped, a styled layer's painter having had its
        // tiles read back as it was drawn)
        let without = self.painter.painted_rgba_box(layer, x0, y0, x1, y1);
        if let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        self.gpu_put_back(layer, &keys);
        // (the look the GPU made of it let go: the painter makes it again from its pixels)
        if self.gpu_style.take().is_some() {
            self.painter.set_gpu_styling(false);
            let styled: Vec<(i32, i32)> = self.gpu_styled.drain().collect();
            self.painter.mark_changed(layer, &styled);
        }
        let mut crop = vec![0u8; with.len()];
        for ((o, a), b) in crop
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(with.as_chunks::<4>().0)
            .zip(without.as_chunks::<4>().0)
        {
            if a != b {
                *o = *a;
            }
        }
        self.float_pixels(
            crop,
            (x1 - x0) as u32,
            (y1 - y0) as u32,
            (x0 as f32, y0 as f32),
        );
        self.shape.slide = Some(Slide {
            pv,
            k0: k,
            r0: r,
            to: None,
        });
        self.slide_show(IDENTITY);
    }

    /// The sliding shape's pixels moved by `m` (page → page). A sketchbook's card shows the
    /// page through its view, so there the move is put through the view as well.
    fn slide_show(&mut self, m: [f32; 6]) {
        let m = match &self.sketch {
            Some(sk) => {
                let z = sk.view.zoom.clamp(viewport::ZOOM_MIN, viewport::ZOOM_MAX);
                let (tx, ty) = sk.view.to_screen(0.0, 0.0);
                [
                    m[0] * z,
                    m[1] * z,
                    m[2] * z,
                    m[3] * z,
                    m[4] * z + tx,
                    m[5] * z + ty,
                ]
            }
            None => m,
        };
        self.float_move(m);
    }

    /// A sliding held shape put down: the pixels go, and the shape is painted where they
    /// were taken to (once, with the brush). Whether there was one.
    fn slide_end(&mut self) -> bool {
        let _probe = krayumi_probe::span("shape.slide_end");
        let Some(sl) = self.shape.slide.take() else {
            return false;
        };
        self.float = None;
        if let Some(next) = sl.to.or_else(|| self.shape.edit.clone()) {
            let held = self.shape.held.take();
            self.paint_shape(next);
            self.shape.held = held;
        }
        true
    }

    /// A sliding held shape dropped with its stroke (nothing painted).
    fn slide_drop(&mut self) {
        if self.shape.slide.take().is_some() {
            self.float = None;
        }
    }

    /// A held snapped shape's latest place, painted once its time comes (the tick asks), when
    /// the pen stopped before it was. Whether it painted.
    fn held_catch_up(&mut self) -> bool {
        let _probe = krayumi_probe::span("shape.held_catch_up");
        if !self.shape.held_due {
            return false;
        }
        let Some(at) = self.shape.last else {
            return false;
        };
        let due = self
            .shape
            .held_painted
            .is_none_or(|(t, cost)| t.elapsed() >= cost.max(HELD_GAP));
        if !due {
            return false;
        }
        self.follow_held(at.0, at.1);
        true
    }

    /// Shift pressed or let go (the shell says when it changes, the pen maybe held still):
    /// a stroke snapped to a shape and still held goes perfect, as the current app's. Whether
    /// the picture changed.
    pub fn shift_changed(&mut self, s: &mut State) -> bool {
        // (each press once: told again with no change between, nothing)
        let pressed = s.tooling.shift && !self.shape.shift_was;
        self.shape.shift_was = s.tooling.shift;
        if !pressed || !self.shape.snapped || self.stroking.is_none() {
            return false;
        }
        // (sliding as pixels: put down where it is first)
        self.slide_end();
        let Some(edit) = self.shape.edit.clone() else {
            return false;
        };
        // (perfect already: a second Shift goes back to the shape as it snapped)
        if quickshape::is_perfect(&edit) {
            let Some(loose) = self.shape.loose.take() else {
                return false;
            };
            if let Some((b, _)) = &mut self.shape.held {
                *b = loose.clone();
            }
            let held = self.shape.held.take();
            let done = self.paint_shape(loose);
            self.shape.held = held;
            return done;
        }
        self.shape.loose = Some(edit.clone());
        let perfect = quickshape::perfect(&edit);
        // (the held drag goes on from the perfect form)
        if let Some((b, _)) = &mut self.shape.held {
            *b = quickshape::perfect(b);
        }
        let held = self.shape.held.take();
        let done = perfect != edit && self.paint_shape(perfect);
        self.shape.held = held;
        done
    }

    /// The stroke under way painted again along `edit` (the hand-drawn one, or the shape it
    /// snapped to before, dropped; the others in a session told so), at its pressure.
    fn paint_shape(&mut self, edit: quickshape::EditShape) -> bool {
        // (the stroke as drawn, its held end too, before it's dropped for the shape; the
        // shape's own ends follow the stroke's pressure, so no taper of its own)
        if !self.shape.snapped
            && let Some(b) = self.stroking.clone()
        {
            for (x, y, p, tilt, dt) in self.filter.end() {
                self.taper_point(&b, x, y, p, tilt, dt);
            }
            self.taper_end(&b);
        }
        self.filter = Filter::default();
        self.taper = Taper::default();
        let pressure = quickshape::pressure(&edit);
        // (along the shape with the pen as the stroke went: its pressure, lean and pace)
        let along = self.shape.along.clone().unwrap_or_default();
        let path = quickshape::along_outline(&quickshape::shape_path(&edit), &along, pressure);
        self.shape.edit = Some(edit.clone());
        if let Some(r) = &mut self.lines.recording {
            r.stroke.shape = Some(edit);
        }
        let Some(b) = self.stroking.take() else {
            return false;
        };
        // (the GPU paints the shape where it can, as it paints any stroke: the dropped
        // stroke's tiles are put back on it first, as the painter has them, before the
        // shape's dabs, so neither the frame nor the read when the pen lifts shows the
        // dropped stroke or loses the shape)
        let gpu = self.gpu_paints() && !self.ink_replay_why();
        let dropped = self.painter.gpu_stroke_keys();
        let layer = self.painter.active_layer();
        self.painter.cancel_stroke();
        // (the dropped stroke's tiles still on their way back from the GPU must never land:
        // they'd put pieces of the hand-drawn stroke back under the shape, and its undo
        // would keep them)
        self.gpu_reads_drop();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        let gpu = gpu && self.gpu_put_back(layer, &dropped);
        self.painter.set_gpu_strokes(gpu);
        let again = match &mut self.lines.recording {
            Some(r) => {
                // (the stroke as drawn, the first time it snaps: given back by undo)
                if !self.shape.snapped {
                    self.shape.drawn = std::mem::take(&mut r.stroke.pts);
                }
                r.stroke.pts.clear();
                let seed = r.stroke.seed;
                self.painter.begin_line_stroke(seed)
            }
            None => self.begin_plain(),
        };
        if !again {
            // (nothing to paint on: the stroke is over, as a lift would end it)
            self.lines.recording = None;
            self.strokelog.current = None;
            self.together.live_out.end(true);
            self.together.live_out.on = false;
            return true;
        }
        self.stroke_setup_again();
        self.gpu_stroke_failed = false;
        self.gpu_clip_sent = None;
        self.gpu_sent_any = false;
        if let Some(c) = &mut self.strokelog.current {
            c.points.clear();
        }
        self.stab.reset(None);
        self.tap = None;
        // (exactly along it: the brush's slow tracking off)
        let mut exact = b.clone();
        lines::shaped(&mut exact);
        // Live collaboration: the hand-drawn stroke dropped there too, the shape drawn instead
        // (once it rests: a held shape is painted again with every move of the pen)
        self.together.live_out.reshape(
            path.iter()
                .map(|&(x, y, p, _, dt)| [x as f64, y as f64, p as f64, dt * 1000.0])
                .collect(),
        );
        for (x, y, p, tilt, dt) in path {
            self.stroke_point(&exact, x, y, p, tilt, dt);
        }
        self.stroking = Some(b);
        self.shape.snapped = true;
        true
    }

    /// The pen rested on a stroke: the stroke begun there is dropped (nothing painted, no
    /// step) and the stroke under the pen picked up.
    fn grab_held(&mut self, s: &mut State, h: Hold) -> bool {
        let _probe = krayumi_probe::span("hold.grab");
        if self.stroking.is_none() {
            return false;
        }
        // held still off any stroke: the stroke's first dab dropped, the colour there
        // picked (it goes on picking where the pen moves, and is kept on lift)
        let Some(id) = h.id else {
            // (the dab ended as a step and that step undone: undo puts the paint under it
            // back exactly as it was; only if it made one)
            let steps = self.painter.undo_depth();
            self.up();
            self.painter.flush();
            if self.painter.undo_depth() > steps {
                self.apply(s, &crate::state::Action::Undo);
            }
            tools::start_pick(self, s, h.at);
            return true;
        };
        self.slide_drop();
        self.painter.cancel_stroke();
        self.gpu_reads_drop();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        self.gpu_clone_done();
        self.gpu_origin_done();
        self.gpu_style = None;
        self.gpu_styled.clear();
        self.painter.set_gpu_styling(false);
        self.stroking = None;
        self.tap = None;
        self.lines.recording = None;
        self.strokelog.current = None;
        self.together.live_out.end(true);
        self.together.live_out.on = false;
        self.grabbed = tools::lines_tool::grab(self, s, h.layer, id, h.at);
        true
    }

    /// A snapped shape kept editable is let go: changed later, it would draw its stroke
    /// again on a page that has been cleared since.
    pub(crate) fn forget_shape(&mut self, s: &mut State) {
        self.shape_edit = None;
        self.shape_due = None;
        s.tooling.shape_handles.clear();
        s.tooling.shape_now = None;
        s.tooling.shape_kept = None;
        s.tooling.shape_alts.clear();
        s.tooling.shape_moving = false;
    }

    /// A stroke under way dropped (nothing painted, no step): a second finger made it a
    /// pinch. Whether there was one.
    pub fn abandon_stroke(&mut self) -> bool {
        if self.stroking.is_none() {
            return false;
        }
        self.slide_drop();
        // (a GPU stroke's tiles put back as the painter has them at once, not with the next
        // frame: a stroke drawn again now (Snap to ink, Shift) is the GPU's too, #960)
        let gpu = self.painter.stroke_on_gpu();
        let (layer, dropped) = (self.painter.active_layer(), self.painter.gpu_stroke_keys());
        self.painter.cancel_stroke();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        self.put_back_failed = gpu && !self.gpu_put_back(layer, &dropped);
        self.gpu_clone_done();
        self.gpu_origin_done();
        self.gpu_style = None;
        self.gpu_styled.clear();
        self.painter.set_gpu_styling(false);
        self.stroking = None;
        self.tap = None;
        self.hold = None;
        self.lines.recording = None;
        self.strokelog.current = None;
        self.together.live_out.end(true);
        self.together.live_out.on = false;
        true
    }

    /// A stroke with the brush along `pts` (x, y, pressure: the Pen's path), one undo step,
    /// as a stroke drawn is (on a vector layer, a line).
    pub fn path_stroke(&mut self, s: &State, pts: &[(f32, f32, f32)]) {
        let _probe = krayumi_probe::span("engine.path_stroke");
        let Some(&(x, y, p)) = pts.first() else {
            return;
        };
        let mut st = s.clone();
        st.tool = Tool::Brush;
        self.no_steady = true;
        self.down(&st, x, y, p, (0.0, 0.0), 0);
        self.no_steady = false;
        // (the path is the line: no guide holds it)
        self.keep = Keep::Free;
        for (i, &(x, y, p)) in pts.iter().enumerate().skip(1) {
            self.moved(x, y, p, (0.0, 0.0), i as u32 * 8);
        }
        self.up();
    }

    /// A stroke's points held to a guide, as the current app holds them: started next to the
    /// ruler, along it; on a layer with drawing assist, along the guide direction its first
    /// few pixels go nearest.
    fn keep_for(&self, s: &State, x: f32, y: f32) -> Keep {
        use tools::guides as gd;
        let g = &s.tooling.guides;
        let reach = 24.0 / s.view.zoom.max(1e-3);
        if let Some((origin, u)) = gd::ruler_line(g, [x, y], reach) {
            return Keep::Along { origin, u };
        }
        // (the current app decides once the stroke has gone 20 screen px)
        let after = 20.0 / s.view.zoom.max(1e-3);
        // Shift + drag: straight, in 15° steps (from a grid crossing, grid on)
        if s.tooling.shift && matches!(s.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
            let origin = if g.grid.on {
                gd::snap_to_grid(g, [x, y])
            } else {
                [x, y]
            };
            return Keep::Deciding {
                origin,
                dirs: gd::straight_dirs(),
                choices: Vec::new(),
                // (twice as far before choosing: 15° steps are close together, and a
                // short dip at the start mustn't tip a flat line onto the next step)
                after: after * 2.0,
                held: Vec::new(),
            };
        }
        let layer = self.painter.active_layer();
        if s.tooling.assist.contains(&layer) {
            let dirs = gd::snap_directions(g, [x, y]);
            let choices = tools::assistants::choices_at(&g.assistants, [x, y], reach);
            if !dirs.is_empty() || !choices.is_empty() {
                return Keep::Deciding {
                    origin: [x, y],
                    dirs,
                    choices,
                    after,
                    held: Vec::new(),
                };
            }
        }
        Keep::Free
    }

    /// A point of the stroke held to its guide (None: not yet: still deciding which way).
    fn kept(&mut self, x: f32, y: f32) -> Option<(f32, f32)> {
        use tools::guides as gd;
        match &self.keep {
            Keep::Free => Some((x, y)),
            Keep::Along { origin, u } => {
                let q = gd::project(*origin, *u, [x, y]);
                Some((q[0], q[1]))
            }
            Keep::Follow(c) => {
                let q = tools::assistants::follow(c, [x, y]);
                Some((q[0], q[1]))
            }
            Keep::Deciding { .. } => None,
        }
    }

    /// While deciding: the point held back, and once the stroke has gone far enough the
    /// direction chosen and the held points drawn along it. Whether it's still deciding.
    fn decide(&mut self, x: f32, y: f32, pressure: f32, tilt: (f32, f32), ms: u32) -> bool {
        use tools::guides as gd;
        let Keep::Deciding {
            origin,
            dirs,
            choices,
            after,
            held,
        } = &mut self.keep
        else {
            return false;
        };
        held.push((x, y, pressure, tilt, ms));
        let d = [x - origin[0], y - origin[1]];
        if d[0].hypot(d[1]) <= *after {
            return true;
        }
        let origin = *origin;
        // (which way: the held points of the far half together, so a hand's wobble
        // evens out, and a dip at the start doesn't tip it onto the next of Shift's 15°
        // lines)
        let half = *after * 0.5;
        let way = held
            .iter()
            .map(|p| [p.0 - origin[0], p.1 - origin[1]])
            .filter(|v| v[0].hypot(v[1]) >= half)
            .fold([0.0f32, 0.0], |a, v| [a[0] + v[0], a[1] + v[1]]);
        let u = gd::closest_direction(dirs, way);
        // an assistant when it fits the way the stroke goes better than a guide line
        let c = tools::assistants::choose(choices, d);
        let held = std::mem::take(held);
        let fit = tools::assistants::fit;
        self.keep = match (u, c) {
            (u, Some(c)) if u.is_none_or(|u| fit(c.dir, d) > fit(u, d)) => Keep::Follow(c),
            (Some(u), _) => Keep::Along { origin, u },
            _ => Keep::Free,
        };
        for (x, y, p, t, ms) in held {
            self.moved(x, y, p, t, ms);
        }
        true
    }

    /// The points held back while deciding, drawn as they were (a short stroke).
    fn release_held(&mut self) {
        if let Keep::Deciding { held, .. } = &mut self.keep {
            let held = std::mem::take(held);
            self.keep = Keep::Free;
            for (x, y, p, t, ms) in held {
                self.moved(x, y, p, t, ms);
            }
        }
    }

    /// Where a clone stroke starting at `at` copies from (source − brush), as the current
    /// app's `cloneOffset`; None with no source yet.
    fn clone_offset(&self, s: &State, at: (f32, f32)) -> Option<(f32, f32)> {
        let from = s.tooling.clone_from?;
        if s.tooling.clone_aligned
            && let Some(k) = self.clone_kept
        {
            return Some(k);
        }
        Some((from.0 - at.0, from.1 - at.1))
    }

    /// A stroke begun (the painter's stroke started): steady lines, the first point, the
    /// others told.
    #[allow(clippy::too_many_arguments)]
    fn start_stroke(
        &mut self,
        s: &State,
        b: hokusai::Brush,
        x: f32,
        y: f32,
        pressure: f32,
        tilt: (f32, f32),
        ms: u32,
    ) {
        // (live watercolour: what's wet dries or its flow is kept; a flowing stroke
        // remembers the layer as it was)
        live_paint::stroke_starts(self, s);
        // steady lines: the string's length is set on screen, so it feels the same at any
        // zoom (the current app's)
        let amount = match s.tool {
            _ if self.no_steady => 0.0,
            Tool::Eraser => s.settings.smoothing.eraser,
            Tool::Smudge => s.settings.smoothing.smudge,
            _ => s.settings.smoothing.brush,
        };
        self.stab.length = brushes::stabilizer::string_length(amount) / s.view.zoom.max(0.01);
        self.stab.reset(None);
        // (the line drawn ahead of the pen: the Brush's, painting straight from the pen: not
        // on a string behind it, not mirrored)
        self.predict = s.settings.pen_prediction
            && s.tool == Tool::Brush
            && amount <= 0.0
            && s.tooling.symmetry() == tools::Sym::Off;
        self.pen_hist.clear();
        let sm = &s.settings.smoothing;
        self.stab_preview = match s.tool {
            Tool::Eraser => sm.eraser_preview,
            Tool::Smudge => sm.smudge_preview,
            _ => sm.brush_preview,
        };
        self.painted_ms = Some(ms);
        // the tapers: the brush's (a mouse's when it has none), on screen, for the Brush and
        // the Eraser (none for a straight line the pen didn't draw)
        self.filter = if self.no_steady {
            Filter::default()
        } else {
            Filter::new(s.settings.motion_filter, s.settings.pressure_smoothing)
                .with_steady(s.settings.steady_hands, s.view.zoom)
        };
        self.taper = Taper::new(match s.tool {
            Tool::Brush | Tool::Eraser if !self.no_steady => {
                brushes::taper_of(s) / s.view.zoom.max(0.01)
            }
            _ => 0.0,
        });
        // the stroke log (the Brush's, the Eraser's, Clone's: those a replay can draw)
        if matches!(s.tool, Tool::Brush | Tool::Eraser | Tool::Clone) {
            let layer = self.painter.active_layer();
            let [r, g, bl, _] = self
                .stroke_rgb
                .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            let clone = (s.tool == Tool::Clone).then(|| {
                let (dx, dy) = self.clone_kept.unwrap_or_default();
                (dx, dy, s.tooling.clone_heal, s.tooling.clone_all_layers)
            });
            self.strokelog.begin(strokelog::Logged {
                brush: s.paint_brush().to_string(),
                eraser: s.tool == Tool::Eraser,
                layer,
                drawing: Some(self.painter.layer_drawing(layer)),
                color: lines::hex([r, g, bl]),
                size: tools::paint_scale(s),
                opacity: tools::stroke_opacity(s),
                clone,
                points: Vec::new(),
            });
        }
        if let Some(tip) = self.stab.push(x, y, pressure) {
            self.filtered_point(&b, tip.x, tip.y, tip.p, tilt, 0.0);
        }
        together::stroke_begins(self, s);
        self.together.live_out.point(x, y, pressure, 4.0);
        together::send_live_now(self);
        self.stroking = Some(b);
        self.last_ms = Some(ms);
        self.tap = Some(Tap {
            x,
            y,
            pressure,
            tilt,
            size: s.brush_px(),
            moved: false,
        });
    }

    /// Stroke preview (S19-T18): while a steadied stroke trails the pen, where its line is
    /// (document pixels) and where it's heading (the pen); none when Settings turned it off
    /// for the tool, the stroke isn't steadied, or a shape holds it.
    pub fn steady_trail(&self) -> Option<((f32, f32), (f32, f32))> {
        if self.stroking.is_none() || !self.stab_preview || self.shape.snapped {
            return None;
        }
        let (tip, pen) = self.stab.trail()?;
        Some(((tip.x, tip.y), (pen.x, pen.y)))
    }

    /// The line drawn ahead of the pen (#962): from where the stroke has painted to where
    /// the pen will likely be `ahead_ms` on, guessed from its last samples' speed and turn,
    /// and as thick as the last dab (the last real pressure: the guess never fattens or
    /// thins on its own). Document px: (from, to, radius). Shown only, never painted: the
    /// next frame's real stroke takes its place. None: no guess now (the pen's still, the
    /// stroke isn't one that has it, a smudging brush, an eraser).
    pub fn predicted_tail(&self, ahead_ms: f32) -> Option<Tail> {
        if !self.predict || self.shape.snapped || ahead_ms <= 0.0 {
            return None;
        }
        let b = self.stroking.as_ref()?;
        if b.get(BrushSetting::Smudge).base_value > 0.0
            || b.get(BrushSetting::Eraser).base_value > 0.5
        {
            return None;
        }
        let tip = self.painted.last()?;
        let radius = self.painter.stroke_radius();
        let ahead = predict(&self.pen_hist, ahead_ms)?;
        if radius <= 0.0 {
            return None;
        }
        Some(((tip.x, tip.y), (tip.x + ahead.0, tip.y + ahead.1), radius))
    }

    pub fn moved(&mut self, x: f32, y: f32, pressure: f32, tilt: (f32, f32), ms: u32) {
        let _probe = krayumi_probe::span("engine.moved");
        if self.stroking.is_none() {
            return;
        }
        self.ink.pen = Some((x, y));
        // (moving on: a stroke, not a hold)
        if self
            .hold
            .as_ref()
            .is_some_and(|h| (x - h.at.0).hypot(y - h.at.1) > h.tol)
        {
            self.hold = None;
        }
        // (a Shift+press line: the pen's wobble where it landed paints nothing; moved
        // further, the stroke carries on from the line's end)
        if let Some((lx, ly, r)) = self.ink.line_slop {
            if (x - lx).hypot(y - ly) <= r {
                return;
            }
            self.ink.line_slop = None;
        }
        // (still deciding which way: held back)
        if self.decide(x, y, pressure, tilt, ms) {
            return;
        }
        // (snapped to a shape and still held: dragging turns and grows it about its start
        // or middle, Shift in 15° steps; painted again at most every 30 ms, so a heavy
        // brush keeps up)
        if self.shape.snapped {
            self.follow_held(x, y);
            return;
        }
        let Some((x, y)) = self.kept(x, y) else {
            return;
        };
        let Some(b) = self.stroking.take() else {
            return;
        };
        self.last_ms = Some(ms);
        if self.predict {
            self.pen_hist.push_back((x, y, ms));
            while self.pen_hist.len() > 8 {
                self.pen_hist.pop_front();
            }
        }
        // Snap shapes: the point kept; the pen resting starts the wait again from here
        if self.shape.on {
            if let Some(&(px, py, _)) = self.shape.pts.last() {
                self.shape.gone += (x - px).hypot(y - py);
            }
            self.shape.pts.push((x, y, pressure));
            self.shape.pen.push((x, y, pressure, tilt, ms));
            self.shape_rest(x, y, ms);
        }
        if let Some(t) = &mut self.tap
            && ((x - t.x).abs() > 0.5 || (y - t.y).abs() > 0.5)
        {
            t.moved = true;
        }
        // (the string still slack: nothing painted yet)
        if let Some(tip) = self.stab.push(x, y, pressure) {
            // the time since the last point painted, as the current app counts it
            let dt = self
                .painted_ms
                .map_or(0.0, |l| (ms.wrapping_sub(l) as i32).max(0) as f64 / 1000.0);
            self.painted_ms = Some(ms);
            self.filtered_point(&b, tip.x, tip.y, tip.p, tilt, dt);
            self.together
                .live_out
                .point(tip.x, tip.y, tip.p, dt * 1000.0);
            if self.shape.on {
                self.shape.steady.push((tip.x, tip.y));
            }
        }
        self.stroking = Some(b);
    }

    /// A point of the stroke, kept with a line stroke's (its time as line data keeps it).
    fn stroke_point(
        &mut self,
        b: &hokusai::Brush,
        x: f32,
        y: f32,
        p: f32,
        tilt: (f32, f32),
        dt: f64,
    ) {
        self.painted.push(ink::Painted { x, y, p, tilt, dt });
        self.strokelog.point(x, y, p);
        let mut feel = self.feel;
        feel.barrel = self.twist_now;
        self.painter.set_feel(feel);
        let t0 = std::time::Instant::now();
        match &mut self.lines.recording {
            Some(r) => {
                let dt = dt as f32;
                if let Some(f) = r.stroke.feel.as_mut() {
                    f.twist.push(self.twist_now);
                }
                r.stroke.pts.extend([x, y, p, tilt.0, tilt.1, dt]);
                self.painter
                    .stroke_to(b, x, y, p, tilt.0, tilt.1, dt as f64);
            }
            None => self.painter.stroke_to(b, x, y, p, tilt.0, tilt.1, dt),
        }
        let took = t0.elapsed();
        self.brush_ns += took.as_nanos() as u64;
        if !self.shape.snapped {
            self.shape.paint_cost += took;
        }
        // (to the GPU with the next frame, with every other sample that comes before it)
        self.gpu_due = true;
    }

    /// The GPU stroke's dabs made since the last frame handed to the GPU together, once:
    /// called before each frame's picture is made (and done as a stroke ends).
    pub fn pen_flush(&mut self) {
        if std::mem::take(&mut self.gpu_due) {
            let t0 = std::time::Instant::now();
            self.gpu_send();
            self.flush_ns += t0.elapsed().as_nanos() as u64;
        }
    }

    /// Whether the GPU paints the strokes now: it makes the picture, and has the layer being
    /// painted (`KRAYUMI_CPU_BRUSHES` set: the painter always paints them).
    fn gpu_paints(&mut self) -> bool {
        let why = self.gpu_paints_why().err();
        self.cpu_why = why;
        why.is_none()
    }

    /// A stroke drawn again (to end on ink, or straight) is the painter's only if the one it
    /// replaces couldn't be put back on the GPU at once ([`Engine::abandon_stroke`]): its
    /// paint would still be there (noted as why, #960).
    fn ink_replay_why(&mut self) -> bool {
        let cpu = self.ink.replaying && self.put_back_failed;
        if cpu {
            self.cpu_why = Some("drawn again, the stroke it replaces still on the GPU");
        }
        cpu
    }

    /// [`Engine::gpu_paints`], with why not (#960: said in the stroke's log line).
    fn gpu_paints_why(&mut self) -> Result<(), &'static str> {
        if std::env::var_os("KRAYUMI_CPU_BRUSHES").is_some() {
            return Err("KRAYUMI_CPU_BRUSHES");
        }
        // (a sketchbook: its own window of the page on the GPU, placed as the stroke comes)
        if self.sketch.is_some() {
            return sketch::gpu_link(self)
                .map(|_| ())
                .ok_or("no GPU window for the sketchbook");
        }
        let Some(link) = &self.gpu_link else {
            return Err("no GPU");
        };
        if !self.frames.gpu.on {
            return Err("the picture composited on the CPU");
        }
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return Err("the compositor busy");
        };
        let layer = self.painter.active_layer();
        // (what the stroke paints there: put up now if the frame doesn't show it, as a
        // styled layer's own pixels or its mask)
        let Some(c) = c.as_mut() else {
            return Err("no compositor");
        };
        if (c.width, c.height) != (self.painter.width(), self.painter.height()) {
            return Err("the compositor another size");
        }
        if !frames::gpu::hold_stroke_source(&self.painter, &link.gpu, c, layer) {
            return Err("the layer couldn't go up to the GPU");
        }
        Ok(())
    }

    /// Who paints the stroke in progress, or the last one: "the GPU", or "the CPU (why)"
    /// (#960). For the stroke's log line.
    pub fn painted_by(&self) -> String {
        match self.cpu_why.or(self.painter.cpu_why()) {
            Some(why) => format!("the CPU ({why})"),
            None => "the GPU".into(),
        }
    }

    /// What strokes are painted through on the GPU: the compositor, or in a sketchbook its
    /// own window of the page ([`sketch::gpu_link`]).
    fn stroke_link(&self) -> Option<GpuLink> {
        match &self.sketch {
            Some(sk) => sk.gpu.clone(),
            None => self.gpu_link.clone(),
        }
    }

    /// Layer `layer`'s tiles at `keys` put back on the GPU as the painter has them now (a
    /// dropped GPU stroke's, before another's dabs land there). Whether they all went.
    fn gpu_put_back(&mut self, layer: u32, keys: &[(i32, i32)]) -> bool {
        let Some(link) = self.stroke_link() else {
            return false;
        };
        let src = frames::gpu::stroke_source(&self.painter, layer);
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return false;
        };
        let Some(c) = c.as_mut() else {
            return false;
        };
        let all = keys.iter().all(|&k| {
            c.put_tile(&link.gpu, src, k, self.painter.painted_tile(layer, k))
                .is_ok()
        });
        // (sent up now: not again with the next frame, over what the GPU paints there next)
        if all {
            self.painter.unmark_changed(layer, keys);
        }
        all
    }

    /// What the stroke is held inside (a selection, the shape it began in; or nothing) to the
    /// GPU, once a stroke, before its first dabs. False: the GPU couldn't take it.
    fn gpu_clip(&mut self) -> bool {
        let Some(link) = self.stroke_link() else {
            return false;
        };
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return false;
        };
        let Some(c) = c.as_mut() else {
            return false;
        };
        // (sent, and not put aside since: a line redraw holds nothing in)
        if self.gpu_clip_sent.is_some_and(|m| c.clip_mark() == m) {
            return true;
        }
        let clip = self.painter.stroke_clip();
        self.gpu_clip_sent = c.set_clip(&link.gpu, clip.as_deref()).ok();
        if self.gpu_clip_sent.is_none() {
            return false;
        }
        // (a feathered selection: the stroke painted whole and held in over the layer as
        // it began, as the painter holds it; a blend stroke's dabs go into a buffer of their
        // own first, and are the painter's here)
        let feathered = clip
            .as_deref()
            .is_some_and(|m| m.iter().any(|&v| v != 0 && v != 255));
        if feathered && !self.gpu_origin {
            if self.painter.gpu_blends() {
                return false;
            }
            for id in [ORIGIN_SOURCE, WHOLE_SOURCE] {
                c.forget(id);
                c.start(id);
            }
            if c.set_hold_later(&link.gpu, true).is_err() {
                c.forget(ORIGIN_SOURCE);
                c.forget(WHOLE_SOURCE);
                return false;
            }
            self.gpu_origin = true;
            self.gpu_origin_seen.clear();
        }
        true
    }

    /// Where the stroke's dabs are painted: the drawing's source `src`, or (held in a
    /// feathered selection) the stroke painted whole.
    fn gpu_into(&self, src: u64) -> u64 {
        if self.gpu_origin { WHOLE_SOURCE } else { src }
    }

    /// The layer as the stroke began kept on the GPU where batch `b` reaches (copied there
    /// before its dabs land), for a feathered edge to hold its paint against. True with no
    /// feathered edge; false: the GPU couldn't.
    fn gpu_origin_keep(&mut self, src: u64, b: &brush::gpu_dabs::GpuDabs) -> bool {
        if !self.gpu_origin {
            return true;
        }
        let Some(link) = self.stroke_link() else {
            return false;
        };
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return false;
        };
        let Some(c) = c.as_mut() else {
            return false;
        };
        let keys = first_reached(&mut self.gpu_origin_seen, batch_tiles(b));
        c.snapshot(&link.gpu, src, ORIGIN_SOURCE, &keys).is_ok()
            && c.snapshot(&link.gpu, src, WHOLE_SOURCE, &keys).is_ok()
    }

    /// A feathered selection's stroke held in over the layer as it began, into the drawing's
    /// source `src` at `keys` (after its dabs). True with none; false: the GPU couldn't.
    fn gpu_hold(&self, link: &GpuLink, src: u64, keys: &[(i32, i32)]) -> bool {
        if !self.gpu_origin {
            return true;
        }
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return false;
        };
        c.as_mut().is_some_and(|c| {
            c.hold(&link.gpu, src, WHOLE_SOURCE, ORIGIN_SOURCE, keys)
                .is_ok()
        })
    }

    /// The kept layer let go (the stroke ended, or the painter took it over).
    fn gpu_origin_done(&mut self) {
        self.gpu_origin_seen.clear();
        if !std::mem::take(&mut self.gpu_origin) {
            return;
        }
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            let _ = c.set_hold_later(&link.gpu, false);
            c.forget(ORIGIN_SOURCE);
            c.forget(WHOLE_SOURCE);
        }
    }

    /// A clone stroke's source (the picture as the stroke began) put on the GPU for its
    /// dabs to copy from, once a stroke. True for any other stroke; false: the GPU couldn't
    /// take it.
    fn gpu_clone(&mut self) -> bool {
        if self.gpu_clone_sent {
            return true;
        }
        let Some(tiles) = self.painter.gpu_clone_source() else {
            return true;
        };
        let Some(link) = self.stroke_link() else {
            return false;
        };
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return false;
        };
        let Some(c) = c.as_mut() else {
            return false;
        };
        c.forget(CLONE_SOURCE);
        if !c.room(tiles.len()) {
            return false;
        }
        c.start(CLONE_SOURCE);
        let up = tiles
            .iter()
            .all(|(k, t)| c.put_tile(&link.gpu, CLONE_SOURCE, *k, Some(t)).is_ok());
        if !up || c.set_clone_source(&link.gpu, Some(CLONE_SOURCE)).is_err() {
            c.forget(CLONE_SOURCE);
            return false;
        }
        self.gpu_clone_sent = true;
        true
    }

    /// A clone stroke's source let go on the GPU (its stroke ended).
    fn gpu_clone_done(&mut self) {
        if !std::mem::take(&mut self.gpu_clone_sent) {
            return;
        }
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            let _ = c.set_clone_source(&link.gpu, None);
            c.forget(CLONE_SOURCE);
        }
    }

    /// The GPU stroke's new dabs, to the GPU (painted with the next frame).
    fn gpu_send(&mut self) {
        self.gpu_due = false;
        let Some(b) = self.painter.take_gpu_dabs() else {
            return;
        };
        self.gpu_handoffs += 1;
        if self.gpu_stroke_failed {
            return;
        }
        let src = frames::gpu::stroke_source(&self.painter, b.layer);
        // (a sketchbook: the window placed over the stroke, the tiles it reaches put up)
        let first = !self.gpu_sent_any;
        self.gpu_sent_any = true;
        if first {
            // (reads still asked for a stroke before: not this one's)
            self.gpu_reads_drop();
        }
        let ready = self.sketch.is_none() || sketch::gpu_prepare(self, &b, src, first);
        if ready
            && self.gpu_clip()
            && self.gpu_clone()
            && self.gpu_origin_keep(src, &b)
            && let Some(link) = self.stroke_link()
            && let Ok(keys) = gpu_paint(&link, self.gpu_into(src), &b)
            && self.gpu_hold(&link, src, &keys)
        {
            // (a styled layer's look is the painter's: what the GPU painted comes back to it
            // as it's drawn; otherwise the tiles the brush has left come back a few at a time,
            // so the pen's lift has only the rest to read. Either way they're read with the
            // next frame, never here: the pen doesn't wait for the GPU)
            let live = self.painter.gpu_stroke_live();
            // (a styled layer the GPU styles: its look made again around the new dabs)
            if !live && self.gpu_style.is_some() && !self.gpu_restyle(&link, b.layer, &keys) {
                self.gpu_give_up("the GPU couldn't style it");
                return;
            }
            self.gpu_reads.src = src;
            if live {
                self.gpu_reads.live.extend(keys);
            }
            self.gpu_read_ask(&link, live);
            return;
        }
        // the GPU can't take it (busy, its tiles full, the drawing not on it): the painter
        // paints the stroke from here
        self.gpu_give_up("the GPU couldn't take its dabs (busy or full)");
    }

    /// The GPU stroke's next tiles asked to be read back with the next frame, if none are
    /// being read now (see [`Engine::gpu_read_next`]).
    fn gpu_read_ask(&mut self, link: &GpuLink, live: bool) {
        if self.gpu_reads.waiting {
            return;
        }
        if let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            self.gpu_read_next(&link.gpu, c, live);
        }
    }

    /// The GPU stroke's next tiles asked of `comp` to be read back with its next frame: those
    /// painted since the last read (`live`: a styled layer's or a sketchbook's, whose look or
    /// picture is made from them), or else the tiles the brush has left, a few at a time
    /// ([`brush::Painter::gpu_settled`]).
    fn gpu_read_next(
        &mut self,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
        live: bool,
    ) {
        let keys: Vec<(i32, i32)> = if live {
            self.gpu_reads.live.drain().collect()
        } else {
            self.painter.gpu_settled(TRICKLE_TILES)
        };
        if keys.is_empty() {
            return;
        }
        let r = &mut self.gpu_reads;
        if comp.read_later(gpu, r.src, &keys, r.tag).is_ok() {
            r.waiting = true;
            r.show = live;
            r.at = self.painter.gpu_batches();
        } else if live {
            // (asked again next time; the stroke's end reads whatever wasn't)
            r.live.extend(keys);
        }
    }

    /// The GPU stroke's tiles `comp` read with its last frame put in its layer, and the next
    /// asked for. `flush`: reads no frame took are done now, and waited for (a sketchbook's
    /// compositor makes no frame); otherwise they wait for the next frame.
    fn gpu_reads_take(
        &mut self,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
        flush: bool,
    ) {
        if !self.gpu_reads.waiting {
            return;
        }
        if flush && comp.flush_reads(gpu).is_err() {
            comp.drop_reads();
        }
        match comp.take_reads(self.gpu_reads.tag) {
            Some(back) => {
                let (show, at) = (self.gpu_reads.show, self.gpu_reads.at);
                self.painter.gpu_land_live(back, show, at);
            }
            // (still to go with a frame)
            None if comp.reads_waiting() => return,
            // (lost: the compositor let the stroke's tiles go, or the GPU failed)
            None => {}
        }
        self.gpu_reads.waiting = false;
        // (the next, so a pen held still still gets its look; a stroke over asks nothing)
        if self.painter.stroke_on_gpu() && !self.gpu_stroke_failed {
            let live = self.painter.gpu_stroke_live();
            self.gpu_read_next(gpu, comp, live);
        }
    }

    /// A GPU stroke that ended without waiting ([`Engine::gpu_late`]): its last tiles, read
    /// with a frame, put in its layer. `flush`: read now if no frame has (and waited for):
    /// something wants the painter's pixels as they are.
    fn gpu_late_take(
        &mut self,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
        flush: bool,
    ) {
        if self.gpu_late.is_none() {
            return;
        }
        if flush && let Err(err) = comp.flush_reads(gpu) {
            crate::applog::warn(format!("reading a GPU stroke's last tiles failed: {err}"));
            // (what was read already is kept: only the rest is given up)
            let read = comp.take_reads(GPU_LATE_TAG);
            comp.drop_reads();
            if let Some(tiles) = read {
                self.painter.gpu_land_late(tiles);
                self.gpu_late = None;
                return;
            }
        }
        match comp.take_reads(GPU_LATE_TAG) {
            Some(tiles) => self.painter.gpu_land_late(tiles),
            // (still to go with a frame)
            None if comp.reads_waiting() && !flush => return,
            None => {
                let Some((src, _, keys)) = self.gpu_late.clone() else {
                    return;
                };
                // (nothing was left to read: every tile of the stroke landed as it was drawn)
                if keys.is_empty() {
                    self.painter.gpu_land_late(Vec::new());
                    self.gpu_late = None;
                    return;
                }
                // (the read with the frame lost: the stroke is still on the GPU, as it shows,
                // so its tiles are read from there now, waited for; without that the layer
                // kept its pixels from before the stroke, and the next thing to put the
                // layer's tiles back on the GPU (a stroke snapped to a shape beside it) wiped
                // it off the screen too, #1145)
                match comp.read_tiles(gpu, src, &keys) {
                    Ok(tiles) => {
                        crate::applog::info(format!(
                            "a GPU stroke's last tiles read again after their read was lost (flush {flush}, {} tiles, #1145)",
                            tiles.len()
                        ));
                        self.painter.gpu_land_late(tiles);
                    }
                    // (lost for now: the painter's own stand, and the check a moment later
                    // puts them right from the GPU's copy, which still shows the stroke)
                    Err(why) => {
                        crate::applog::warn(format!(
                            "a GPU stroke's last tiles were lost (flush {flush}, reads waiting {}, \
                             reading them again: {why}): the check puts them right from what \
                             shows (#1145)",
                            comp.reads_waiting()
                        ));
                        self.painter.gpu_late_lost();
                        let layer = self.gpu_late.as_ref().map_or(0, |l| l.1);
                        self.gpu_check_after(layer, src, keys);
                    }
                }
            }
        }
        self.gpu_late = None;
    }

    /// A stroke's tiles to check ([`GpuCheck`]), with any still waiting on the same layer.
    fn gpu_check_after(&mut self, layer: u32, src: u64, keys: Vec<(i32, i32)>) {
        let mut all = match self.gpu_check.take() {
            Some(c) if c.layer == layer && c.src == src => c.keys,
            _ => Vec::new(),
        };
        all.extend(keys);
        all.sort_unstable();
        all.dedup();
        self.gpu_check = Some(GpuCheck {
            layer,
            src,
            keys: all,
            edits: None,
            at: std::time::Instant::now(),
        });
    }

    /// The strokes' tiles waiting to be checked, once things are quiet: the GPU's copy
    /// against the painter's. Where they differ the GPU's is what showed as drawn, so the
    /// painter's is put right from it (and goes to the file and to anyone drawing
    /// together): a stroke whose end the painter lost (#1145) is never kept half.
    fn gpu_check_now(&mut self, now: std::time::Instant) {
        let edits = self.painter.edits();
        let Some(c) = &mut self.gpu_check else {
            return;
        };
        if c.edits.is_none() && self.stroking.is_none() {
            c.edits = Some(edits);
        }
        if now < c.at + GPU_CHECK_AFTER
            || self.stroking.is_some()
            || self.gpu_late.is_some()
            || self.painter.off_canvas_pending()
        {
            return;
        }
        let Some(c) = self.gpu_check.take() else {
            return;
        };
        // (anything else changed since, an undo, another drawing showing: not checked)
        if Some(self.painter.edits()) != c.edits
            || self.sketch.is_some()
            || self.painter.is_editing_mask()
            || frames::gpu::stroke_source(&self.painter, c.layer) != c.src
        {
            return;
        }
        let Some(link) = self.gpu_link.clone() else {
            return;
        };
        let Ok(mut comp) = link.comp.try_borrow_mut() else {
            // (busy: another go next tick)
            self.gpu_check = Some(c);
            return;
        };
        let Some(comp) = comp.as_mut() else {
            return;
        };
        if !comp.has(c.src) || comp.is_parked(c.src) {
            return;
        }
        let keys = &c.keys[..c.keys.len().min(GPU_CHECK_MOST)];
        let Ok(gpu) = comp.read_tiles(&link.gpu, c.src, keys) else {
            return;
        };
        let blank = |px: &krayumi_gpu::TilePx| px.iter().flatten().all(|p| p[3] == 0);
        let differ: brush::GpuTiles = gpu
            .into_iter()
            .filter(|(k, g)| {
                let here = self.painter.layer_tile(c.layer, *k).filter(|p| !blank(p));
                let there = g.as_deref().filter(|p| !blank(p));
                match (here, there) {
                    (None, None) => false,
                    (Some(a), Some(b)) => a != b,
                    _ => true,
                }
            })
            .collect();
        if differ.is_empty() {
            return;
        }
        let n = differ.len();
        if self.painter.mend_from_gpu(c.layer, differ) {
            self.gpu_mended += n as u64;
            crate::applog::warn(format!(
                "{n} of a stroke's tiles were kept differently from how they show: put right from the GPU (#1145)"
            ));
        }
    }

    /// A stroke that ended without waiting: its last tiles put in if a frame has read them
    /// already (never waits).
    fn gpu_late_ready(&mut self) {
        if self.gpu_late.is_none() {
            return;
        }
        let Some(link) = self.gpu_link.clone() else {
            return;
        };
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            return;
        };
        if let Some(c) = c.as_mut() {
            self.gpu_late_take(&link.gpu, c, false);
        }
    }

    /// The painter's pixels made whole before anything reads them: a stroke that ended
    /// without waiting has its last tiles put in now (read now if no frame has yet).
    pub fn gpu_late_now(&mut self) {
        // (a GPU stroke's paint off the canvas, painted aside: in too)
        self.painter.land_off_canvas(true);
        self.gpu_late_tiles_now();
    }

    /// [`Engine::gpu_late_now`] for the GPU's tiles only (what's painted off the canvas
    /// aside left to come: a stroke the GPU paints doesn't reach there before it ends).
    fn gpu_late_tiles_now(&mut self) {
        if self.gpu_late.is_none() {
            return;
        }
        let Some(link) = self.gpu_link.clone() else {
            crate::applog::warn("a GPU stroke's last tiles were lost: no GPU any more (#1145)");
            self.gpu_late = None;
            self.painter.gpu_late_lost();
            return;
        };
        let Ok(mut c) = link.comp.try_borrow_mut() else {
            crate::applog::warn("a GPU stroke's last tiles couldn't land yet: the GPU was busy");
            return;
        };
        if let Some(c) = c.as_mut() {
            self.gpu_late_take(&link.gpu, c, true);
        }
    }

    /// [`Engine::gpu_reads_take`] on the stroke's own compositor (a sketchbook's: done now).
    /// Called as a sketchbook's picture is made, and as a stroke ends.
    pub fn gpu_reads_land(&mut self, flush: bool) {
        if !self.gpu_reads.waiting {
            return;
        }
        let Some(link) = self.stroke_link() else {
            return;
        };
        if let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            self.gpu_reads_take(&link.gpu, c, flush);
        }
    }

    /// [`Engine::gpu_reads_take`] as the frame's picture is made with compositor `comp`
    /// (borrowed already): what the last frame read lands, the next goes with this one.
    pub fn gpu_reads_land_with(
        &mut self,
        gpu: &krayumi_gpu::Gpu,
        comp: &mut krayumi_gpu::Compositor,
    ) {
        // (a stroke ended without waiting: its last tiles, read with the last frame, in; and
        // its paint off the canvas, if it's painted by now)
        self.gpu_late_take(gpu, comp, false);
        self.painter.land_off_canvas(false);
        // (a sketchbook's stroke is on its own compositor)
        if self.sketch.is_none() {
            self.gpu_reads_take(gpu, comp, false);
        }
    }

    /// Reads of the GPU stroke's tiles asked for and not landed dropped (a stroke over, or
    /// the painter taking it over): any still coming are for no stroke.
    fn gpu_reads_drop(&mut self) {
        // (the last stroke's tiles still to come aren't these: they land first, or dropping
        // every read would lose them and its lines, #1145)
        self.gpu_late_tiles_now();
        let r = &mut self.gpu_reads;
        r.tag = r.tag.wrapping_add(1);
        r.waiting = false;
        r.live.clear();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_reads();
        }
    }

    /// The GPU stroke in progress painted by the painter from here, so it still shows as
    /// it's drawn; what the GPU was still to paint of it is dropped (the painter's tiles go
    /// up in its place).
    fn gpu_give_up(&mut self, why: &'static str) {
        if self.cpu_why.is_none() {
            self.cpu_why = Some(why);
        }
        self.gpu_reads_drop();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        self.painter.gpu_stroke_to_cpu();
        self.gpu_stroke_failed = true;
        // (the painter holds the feathered edge in from here)
        self.gpu_origin_done();
        // (the painter styles what it paints)
        self.gpu_style = None;
        self.gpu_styled.clear();
        self.painter.set_gpu_styling(false);
    }

    /// Whether the GPU styles the stroke about to begin as it paints it (`gpu`: the GPU
    /// paints it): its layer is styled with what the GPU makes (a stroke, shadow and glow),
    /// and what the style's made from is on the GPU. The painter's told.
    fn gpu_style_decide(&mut self, gpu: bool) {
        self.gpu_style = None;
        self.gpu_styled.clear();
        let layer = self.painter.active_layer();
        let nums = self
            .painter
            .layers()
            .iter()
            .find(|l| l.id == layer && l.props.adjust.is_none())
            .and_then(|l| l.props.style.gpu());
        if let Some(n) = nums
            && gpu
            && self.sketch.is_none()
            && self.frames.gpu.on
            && let Some(link) = &self.gpu_link
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
            && frames::gpu::hold_style_sources(&self.painter, &link.gpu, c, layer)
        {
            self.gpu_style = Some(krayumi_gpu::GpuStyle {
                pad: n.pad,
                out_w: n.out_w,
                in_w: n.in_w,
                stroke_opacity: n.stroke_opacity,
                stroke_colour: n.stroke_colour,
                shadow: n.shadow,
                glow: n.glow,
            });
        }
        self.painter.set_gpu_styling(self.gpu_style.is_some());
    }

    /// Layer `layer`'s look made again on the GPU around tiles `keys` (as far as its style
    /// reaches). False: the GPU couldn't.
    fn gpu_restyle(&mut self, link: &GpuLink, layer: u32, keys: &[(i32, i32)]) -> bool {
        let Some(st) = self.gpu_style else {
            return true;
        };
        let around = style_box(keys, st.pad);
        let (raw, mask, out) = self.style_sources(layer);
        let ok = link
            .comp
            .try_borrow_mut()
            .ok()
            .and_then(|mut c| {
                c.as_mut()?
                    .style(&link.gpu, raw, mask, out, &around, &st)
                    .ok()
            })
            .is_some();
        self.gpu_styled.extend(around);
        ok
    }

    /// What layer `layer`'s look is made from on the GPU, and made into: its own pixels, its
    /// mask (if any), its styled pixels (what the frame shows).
    fn style_sources(&self, layer: u32) -> (u64, Option<u64>, u64) {
        let d = self.painter.layer_drawing(layer);
        let has_mask = self
            .painter
            .layers()
            .iter()
            .any(|l| l.id == layer && l.has_mask());
        (
            frames::gpu::source_of(d, layer),
            has_mask.then(|| frames::gpu::mask_source(layer)),
            frames::gpu::styled_of(d, layer),
        )
    }

    /// After a GPU stroke the GPU styled: its styled tiles taken by the painter as its own
    /// (or, where it can't, made again by it).
    fn gpu_style_done(&mut self, layer: u32) {
        let Some(_) = self.gpu_style.take() else {
            return;
        };
        self.painter.set_gpu_styling(false);
        let keys: Vec<(i32, i32)> = self.gpu_styled.drain().collect();
        let (_, _, out) = self.style_sources(layer);
        let back = self.gpu_link.as_ref().and_then(|link| {
            link.comp
                .try_borrow_mut()
                .ok()
                .and_then(|mut c| c.as_mut()?.read_tiles(&link.gpu, out, &keys).ok())
        });
        if !back.is_some_and(|b| self.painter.adopt_styled(layer, b)) {
            self.painter.mark_changed(layer, &keys);
        }
    }

    /// On a vector layer with the Brush (no symmetry, not its mask): the brush set up as the
    /// current app replays a line stroke, the stroke begun (seeded), and its record.
    fn line_brush(&mut self, s: &State) -> Option<(hokusai::Brush, lines::Recording)> {
        let eraser = s.tool == Tool::Eraser;
        if !(s.tool == Tool::Brush || eraser) || s.tooling.symmetry() != tools::Sym::Off {
            return None;
        }
        let layer = self.painter.active_layer();
        let pl = self.painter.layers().iter().find(|l| l.id == layer)?;
        // (the eraser makes marks on vector layers only)
        if eraser && !pl.props.lines {
            return None;
        }
        // (a vector layer; or a plain layer's drawing whose strokes are editable, as the
        // current app keeps them there: Settings' "Keep strokes editable", or the file kept
        // them; not alpha-locked, no selection)
        // (an empty cel too: the stroke starts its drawing, which keeps it editable; see
        // `up`)
        let drawing = self.painter.layer_drawing(layer);
        let plain = pl.props.adjust.is_none()
            && (s.settings.editable_strokes > 0 || self.lines.plain.contains(&drawing));
        let editable = pl.props.lines
            || (plain
                && !self.lines.tainted.contains(&drawing)
                && !pl.props.alpha_lock
                && !self.painter.has_selection()
                // (held inside a reference's lines: clipped as a selection clips, pixels)
                && self.inside_of(s).is_none());
        if !editable || pl.props.locked || self.painter.is_editing_mask() {
            return None;
        }
        let pl_lines = pl.props.lines;
        let id = s.paint_brush();
        // (a wash or a stamp: plain pixels, as the current app keeps them; so is a stroke in
        // a blend mode on a plain layer, laid over what was there)
        if brushes::texture(id).pixels_only()
            || (!pl_lines && !eraser && s.panel.paint_blend != brush::Blend::Normal)
            || (!pl_lines && brushes::glazes_now(s))
        {
            return None;
        }
        let src = brush_by_id(id)?;
        let size = tools::paint_scale(s);
        let opacity = tools::stroke_opacity(s);
        let rgb = {
            let [r, g, b, _] = self.stroke_rgb.map(|c| (c * 255.0).round() as u8);
            [r, g, b]
        };
        let mut b = lines::replay_brush(&src, size, opacity, rgb);
        if eraser {
            b.get_mut(BrushSetting::Eraser).base_value = 1.0;
        }
        self.lifts = self.lifts.wrapping_add(1);
        let seed = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos()))
            ^ self.lifts.wrapping_mul(2_654_435_761) as u32;
        if !self.painter.begin_line_stroke(seed) {
            return None;
        }
        if !pl_lines && drawing != 0 {
            self.lines.plain.insert(drawing);
        }
        let mut stroke = lines::new_stroke(
            lines::stroke_id(self.lifts as u32),
            id,
            rgb,
            size,
            opacity,
            brushes::diameter(id, size),
            seed,
        );
        stroke.smudge = src.get(BrushSetting::Smudge).base_value > 0.0;
        // (how far past the path it paints or smudges, as a stroke given a brush keeps it:
        // its redraws take in every tile that far)
        let reach = (brush::paint_reach(&src) * 100.0).round() / 100.0;
        if reach > 2.5 {
            stroke.reach = Some(reach as f64);
        }
        // (its texture with it: drawn again, it's textured as it was painted)
        stroke.texture = if id == s.paint_brush() {
            brushes::texture_now(s)
        } else {
            brushes::texture(id)
        }
        .for_line();
        // (its feel with it: drawn again at the zoom it was drawn at, twisted as the pen
        // was, blended to the same second colour; left out at the end when plain)
        stroke.feel = Some(lines::feel_kept(&self.feel));
        stroke.erase = eraser;
        Some((
            b,
            lines::Recording {
                stroke,
                layer,
                eraser: eraser.then_some(s.tooling.line_erase),
            },
        ))
    }

    pub fn up(&mut self) {
        let _probe = krayumi_probe::span("engine.up");
        self.hold = None;
        self.shape.rest = None;
        // a held snapped shape: where the pen let go, not where it was 30 ms before
        if self.shape.snapped
            && let Some(at) = self.shape.last.take()
        {
            self.shape.held_painted = None;
            self.follow_held(at.0, at.1);
        }
        // (slid as pixels: painted where it was let go, once)
        self.slide_end();
        self.shape.held = None;
        // a snapped editable stroke stays editable: its shape's handles drag it
        self.shape_edit = match (self.shape.edit.take(), &self.lines.recording) {
            (Some(shape), Some(r)) if self.shape.snapped && r.eraser.is_none() => Some(ShapeEdit {
                layer: r.layer,
                id: r.stroke.id.clone(),
                shape,
                dragging: None,
                kept: None,
                loose: None,
                tapped: None,
                step: None,
                steps: 0,
                moving: false,
                grab: None,
                stroke: std::mem::take(&mut self.shape.fitted),
                alts: std::mem::take(&mut self.shape.alts),
                from: None,
                reopened: false,
            }),
            _ => None,
        };
        // (its handles dragged: drawn again with the pen as its stroke went)
        self.tools.lines.shape_pen = self.shape_edit.as_ref().and(self.shape.along.take());
        // (a short stroke that never chose a direction: drawn as it went)
        if self.stroking.is_some() {
            self.release_held();
        }
        // a snapped editable stroke: kept first as it was drawn (a step of its own), then made
        // its shape (another): undo takes the shape and its edits back, then the stroke
        let reshape = match (&self.shape_edit, self.shape.snapped) {
            (Some(ed), true) if !self.shape.drawn.is_empty() && self.stroking.is_some() => {
                Some((ed.layer, ed.id.clone(), ed.shape.clone()))
            }
            _ => None,
        };
        if reshape.is_some() {
            self.redraw_as_drawn();
        }
        if let Some(b) = self.stroking.take() {
            // steady lines: the line carries on to where the pen stopped
            for q in self.stab.catch_up(4.0) {
                self.filtered_point(&b, q.x, q.y, q.p, (0.0, 0.0), 0.004);
                self.together.live_out.point(q.x, q.y, q.p, 4.0);
            }
            // the filter's last points, then the tapered end, now it's known
            for (x, y, p, tilt, dt) in self.filter.end() {
                self.taper_point(&b, x, y, p, tilt, dt);
            }
            self.taper_end(&b);
            // a tap: a dot where it landed (a brush lays down nothing without moving), a
            // little there and back
            if let Some(t) = self.tap
                && !t.moved
            {
                let d = (t.size / 4.0).max(0.6);
                for (dx, dy) in [(d, 0.0), (-d, d * 0.5), (0.0, 0.0)] {
                    self.stroke_point(&b, t.x + dx, t.y + dy, t.pressure, t.tilt, 0.01);
                }
            }
            self.gpu_send();
            // (tiles read with the frames so far, in; reads still to come dropped: the end
            // reads what's left)
            self.gpu_reads_land(false);
            self.gpu_reads_drop();
            // (a sketchbook's compositor makes no frame: dabs it was given since its last
            // picture are painted now, as each batch was when it came, so none are left
            // waiting if the stroke's end is the painter's)
            if self.sketch.is_some()
                && let Some(link) = self.stroke_link()
                && let Ok(mut c) = link.comp.try_borrow_mut()
                && let Some(c) = c.as_mut()
            {
                let _ = c.paint_waiting(&link.gpu);
            }
            let layer = self.painter.active_layer();
            let src = frames::gpu::stroke_source(&self.painter, layer);
            // (a stroke whose dabs all came now: what it's held inside, and a clone stroke's
            // source, go up first)
            let held = self.gpu_stroke_failed || (self.gpu_clip() && self.gpu_clone());
            let link = self
                .stroke_link()
                .filter(|_| held && !self.gpu_stroke_failed);
            // (a sketchbook: the last dabs only where its tiles are up already)
            let put = sketch::gpu_put(self);
            // (a styled layer the GPU styles: its look made around the last dabs too)
            let style = self.gpu_style;
            let (raw, mask, out) = self.style_sources(layer);
            let styled = &mut self.gpu_styled;
            // (held in a feathered selection: the last dabs painted whole, then held in)
            let whole = self.gpu_origin;
            let seen = &mut self.gpu_origin_seen;
            // (the pen's lift doesn't wait for the GPU, #959: the last tiles are read with the
            // next frame, the stroke recorded now; not a stroke whose end needs its pixels or
            // lets go of what its dabs still read: a sketchbook's, a styled layer's, one held
            // in a feathered selection, a clone stroke's, a wash, a stamp)
            let later = link.is_some()
                && put.is_none()
                && style.is_none()
                && !whole
                && !self.gpu_clone_sent
                && !self.painter.gpu_stroke_live()
                && self.painter.gpu_end_can_wait()
                && std::env::var_os("KRAYUMI_PEN_LIFT_WAITS").is_none();
            self.painter.set_gpu_end_later(later);
            let mut asked_later = false;
            let asked = &mut asked_later;
            let mut late_keys: Vec<(i32, i32)> = Vec::new();
            let mut check_keys: Vec<(i32, i32)> = Vec::new();
            let plain = !whole && style.is_none() && !self.painter.is_editing_mask();
            self.painter.end_stroke_gpu(&b, |rest, keys| {
                let link = link?;
                if let Some(put) = &put
                    && !sketch::all_put(&rest, put)
                {
                    return None;
                }
                if whole {
                    let reach = first_reached(seen, batch_tiles(&rest));
                    let mut c = link.comp.try_borrow_mut().ok()?;
                    let c = c.as_mut()?;
                    c.snapshot(&link.gpu, src, ORIGIN_SOURCE, &reach).ok()?;
                    c.snapshot(&link.gpu, src, WHOLE_SOURCE, &reach).ok()?;
                }
                let painted =
                    gpu_paint(&link, if whole { WHOLE_SOURCE } else { src }, &rest).ok()?;
                if whole {
                    let mut c = link.comp.try_borrow_mut().ok()?;
                    c.as_mut()?
                        .hold(&link.gpu, src, WHOLE_SOURCE, ORIGIN_SOURCE, &painted)
                        .ok()?;
                }
                if let Some(st) = style {
                    let around = style_box(&batch_tiles(&rest), st.pad);
                    let mut c = link.comp.try_borrow_mut().ok()?;
                    c.as_mut()?
                        .style(&link.gpu, raw, mask, out, &around, &st)
                        .ok()?;
                    styled.extend(around);
                }
                let mut c = link.comp.try_borrow_mut().ok()?;
                check_keys.extend_from_slice(&keys);
                if later {
                    c.as_mut()?
                        .read_later_kept(&link.gpu, src, &keys, GPU_LATE_TAG)
                        .ok()?;
                    *asked = true;
                    late_keys.extend_from_slice(&keys);
                    return Some(Vec::new());
                }
                c.as_mut()?.read_tiles(&link.gpu, src, &keys).ok()
            });
            if asked_later {
                if self.gpu_late.is_some() {
                    crate::applog::warn(
                        "a GPU stroke ended with the last one's tiles still to come (#1145)",
                    );
                }
                self.gpu_late = Some((src, layer, late_keys));
            }
            // (a moment from now: what shows against what's kept)
            if plain && self.sketch.is_none() && !check_keys.is_empty() {
                self.gpu_check_after(layer, src, check_keys);
            }
            self.gpu_stroke_failed = false;
            self.gpu_clip_sent = None;
            self.gpu_sent_any = false;
            self.gpu_clone_done();
            self.gpu_origin_done();
            self.gpu_style_done(layer);
            // the stroke log: the drawing it went on (a blank frame's started now), its note
            if let Some(c) = &mut self.strokelog.current {
                c.drawing = Some(self.painter.layer_drawing(c.layer));
            }
            let note = self.strokelog.end();
            if note != 0 && self.painter.push_note(note) {
                self.painter.join_last_edits();
            }
            // a line stroke: its record kept with the drawing, its step noted (undo takes it
            // out of the line data)
            if let Some(r) = self
                .lines
                .recording
                .take_if(|r| r.eraser.is_some() && !r.stroke.pts.is_empty())
            {
                tools::lines_tool::erased(self, r.layer, r.stroke, r.eraser.unwrap_or_default());
            } else if let Some(layer) = self.lines.recording.as_ref().map(|r| r.layer) {
                // (a stroke on an empty cel started its drawing just now: its strokes are
                // kept editable as any plain drawing's)
                let d = self.painter.layer_drawing(layer);
                if d != 0
                    && !self
                        .painter
                        .layers()
                        .iter()
                        .any(|l| l.id == layer && l.props.lines)
                {
                    self.lines.plain.insert(d);
                }
                let note = self.lines.finish(d);
                if note != 0 && self.painter.push_note(note) {
                    self.painter.join_last_edits();
                }
            }
            // (what reads the stroke's pixels now: the last tiles in first, #959)
            if reshape.is_some() || self.live_stroke.is_some() || self.together.live() {
                self.gpu_late_now();
            }
            self.together.live_out.end(false);
            self.together.live_out.on = false;
            together::stroke_ended(self);
        }
        self.tap = None;
        // (made its shape at the next tick, once a frame the stroke began has been noted as
        // the timeline's step: that one's the stroke's, not the shape's)
        self.shape_due = reshape;
        self.shape.drawn.clear();
        // (a flowing stroke's paint becomes wet paint)
        live_paint::stroke_ended(self);
    }

    /// QuickShape after the fact (S18-T08): the active layer's last stroke snapped to the shape
    /// it was trying to be, without a hold, drawn with its own pressure, lean and pace; open to
    /// edit, one undo step back to it as drawn. Whether it snapped.
    fn snap_last(&mut self, s: &mut State) -> bool {
        if self.stroking.is_some() {
            return false;
        }
        self.put_shape_down();
        let layer = self.painter.active_layer();
        let list = tools::lines_tool::strokes_of(self, layer);
        let Some(last) = list.last().filter(|x| x.shape.is_none() && !x.erase) else {
            return false;
        };
        let pen: Vec<quickshape::PenSample> = {
            let mut ms = 0f64;
            last.pts
                .as_chunks::<6>()
                .0
                .iter()
                .map(|c| {
                    ms += c[5] as f64 * 1000.0;
                    (c[0], c[1], c[2], (c[3], c[4]), ms as u32)
                })
                .collect()
        };
        let pts: Vec<(f32, f32)> = pen.iter().map(|p| (p.0, p.1)).collect();
        let hook = quickshape::END_HOOK_PX / s.view.zoom.max(1e-3);
        let mut found = quickshape::candidates_with(&pts, hook, s.settings.shape_curve);
        if found.is_empty() {
            return false;
        }
        let shape = found.remove(0);
        let pressure = pen.iter().map(|p| p.2).sum::<f32>() / pen.len().max(1) as f32;
        let edit = quickshape::editable(&shape, pressure);
        let id = last.id.clone();
        self.tools.lines.shape_pen = Some(quickshape::Along::of(&pen));
        tools::lines_tool::reshape_now_once(self, layer, &id, &edit, tools::lines_tool::Back::Keep);
        tools::lines_tool::reshape_end(self);
        let depth = self.undo_depth();
        self.shape_edit = Some(ShapeEdit {
            layer,
            id,
            shape: edit,
            dragging: None,
            kept: None,
            loose: None,
            tapped: None,
            step: Some(depth),
            steps: 0,
            moving: false,
            grab: None,
            stroke: pts,
            alts: found.iter().map(|c| c.kind).collect(),
            from: None,
            reopened: false,
        });
        true
    }

    /// A snapped shape picked again with the Brush (held on and let go): its Edit shape bar
    /// and handles come back, as just after it snapped, while it stays picked. The bar's choices that need only the
    /// shape itself (Straight / Corners / Curved, Perfect, Move); not the other kinds the stroke
    /// as first drawn could be, which isn't kept. Every choice is a step of its own. Whether it
    /// opened.
    fn reopen_shape(&mut self, s: &mut State) -> bool {
        if s.tool != Tool::Brush || self.shape_edit.is_some() || self.tools.lines.drag.is_some() {
            return false;
        }
        let Some(layer) = s.tooling.line_sel.as_ref().map(|x| x.layer) else {
            return false;
        };
        let picked = tools::lines_tool::selected(self, s);
        let [one] = picked.as_slice() else {
            return false;
        };
        let Some(shape) = one.shape.clone() else {
            return false;
        };
        if one.erase {
            return false;
        }
        // (the stroke as it's drawn now, along the shape: what Straight / Curved fit again,
        // and the pen along it when it's drawn again)
        let pen: Vec<quickshape::PenSample> = {
            let mut ms = 0f64;
            one.pts
                .as_chunks::<6>()
                .0
                .iter()
                .map(|c| {
                    ms += c[5] as f64 * 1000.0;
                    (c[0], c[1], c[2], (c[3], c[4]), ms as u32)
                })
                .collect()
        };
        if pen.len() < 2 {
            return false;
        }
        let stroke = pen.iter().map(|p| (p.0, p.1)).collect();
        // (it stays picked too: a press on it off the handles moves it, as before, and the
        // bar comes back when it's let go)
        self.tools.lines.shape_pen = Some(quickshape::Along::of(&pen));
        let depth = self.undo_depth();
        self.shape_edit = Some(ShapeEdit {
            layer,
            id: one.id.clone(),
            shape,
            dragging: None,
            kept: None,
            loose: None,
            tapped: None,
            step: Some(depth),
            steps: 0,
            moving: false,
            grab: None,
            stroke,
            alts: Vec::new(),
            from: None,
            reopened: true,
        });
        self.mirror_shape(s);
        crate::shell::tour::did(s, format!("act:{}", quickshape::REOPENED));
        true
    }

    /// The snapped stroke kept as drawn when the pen lifted made its shape: a step of its own
    /// ([`Engine::up`]).
    fn shape_now_due(&mut self) -> bool {
        let _probe = krayumi_probe::span("shape.now_due");
        let Some((layer, id, shape)) = self.shape_due.take() else {
            return false;
        };
        let back = tools::lines_tool::Back::Keep;
        tools::lines_tool::reshape_now_once(self, layer, &id, &shape, back);
        tools::lines_tool::reshape_end(self);
        let depth = self.undo_depth();
        if let Some(ed) = &mut self.shape_edit {
            ed.step = Some(depth);
        }
        true
    }

    /// A point of the stroke through the motion filter and pressure smoothing, then the tapers.
    fn filtered_point(
        &mut self,
        b: &hokusai::Brush,
        x: f32,
        y: f32,
        p: f32,
        tilt: (f32, f32),
        dt: f64,
    ) {
        for (x, y, p, tilt, dt) in self.filter.push(x, y, p, tilt, dt) {
            self.taper_point(b, x, y, p, tilt, dt);
        }
    }

    /// A point of the stroke, its start tapered in; held back while it may be in the end's
    /// taper (see [`Taper`]).
    #[allow(clippy::too_many_arguments)]
    fn taper_point(
        &mut self,
        b: &hokusai::Brush,
        x: f32,
        y: f32,
        p: f32,
        tilt: (f32, f32),
        dt: f64,
    ) {
        if self.taper.len <= 0.0 {
            self.stroke_point(b, x, y, p, tilt, dt);
            return;
        }
        if let Some(l) = self.taper.last {
            self.taper.gone += (x - l.0).hypot(y - l.1);
        }
        self.taper.last = Some((x, y));
        let p = p * self.taper.ease(self.taper.gone);
        let gone = self.taper.gone;
        self.taper.held.push_back((x, y, p, tilt, dt, gone));
        while let Some(&(hx, hy, hp, ht, hd, at)) = self.taper.held.front() {
            if at > gone - self.taper.len {
                break;
            }
            self.taper.held.pop_front();
            self.stroke_point(b, hx, hy, hp, ht, hd);
        }
    }

    /// The stroke's end: the points held back, their pressure eased out toward the last.
    fn taper_end(&mut self, b: &hokusai::Brush) {
        let end = self.taper.gone;
        while let Some((x, y, p, tilt, dt, at)) = self.taper.held.pop_front() {
            let p = p * self.taper.ease(end - at);
            self.stroke_point(b, x, y, p, tilt, dt);
        }
    }

    /// The stroke under way, snapped to a shape, painted again as it was drawn (its points
    /// as they came, through the brush as it was): the pen lifts on that, and the shape is made
    /// of it as a step after.
    fn redraw_as_drawn(&mut self) {
        let Some(b) = self.stroking.take() else {
            return;
        };
        let drawn = std::mem::take(&mut self.shape.drawn);
        // (as for the shape, `paint_shape`: the shape's tiles put back on the GPU as the
        // painter has them before the drawn stroke's dabs land there, and its reads still
        // coming dropped. Without that the shape's paint stayed on the GPU under the
        // stroke as drawn, and undo gave back both (double lines); and its tiles marked to
        // go up again could land over what the GPU painted there since, wiping lines
        // beside the shape)
        let gpu = self.gpu_paints() && !self.ink_replay_why();
        let dropped = self.painter.gpu_stroke_keys();
        let layer = self.painter.active_layer();
        self.painter.cancel_stroke();
        self.gpu_reads_drop();
        if let Some(link) = self.stroke_link()
            && let Ok(mut c) = link.comp.try_borrow_mut()
            && let Some(c) = c.as_mut()
        {
            c.drop_dabs();
        }
        let gpu = gpu && self.gpu_put_back(layer, &dropped);
        self.painter.set_gpu_strokes(gpu);
        self.gpu_stroke_failed = false;
        self.gpu_clip_sent = None;
        self.gpu_sent_any = false;
        let again = match &mut self.lines.recording {
            Some(r) => {
                r.stroke.pts.clear();
                r.stroke.shape = None;
                let seed = r.stroke.seed;
                self.painter.begin_line_stroke(seed)
            }
            None => false,
        };
        if !again {
            self.stroking = Some(b);
            return;
        }
        self.stroke_setup_again();
        if let Some(c) = &mut self.strokelog.current {
            c.points.clear();
        }
        self.stab.reset(None);
        self.tap = None;
        for c in drawn.as_chunks::<6>().0 {
            self.stroke_point(&b, c[0], c[1], c[2], (c[3], c[4]), c[5] as f64);
        }
        self.stroking = Some(b);
    }

    /// How many steps undo can take back now.
    fn undo_depth(&self) -> usize {
        self.painter.history_steps().0.len()
    }

    /// After a step of the shape being edited (`before`: the undo depth before it): counted,
    /// while nothing else has made a step between.
    fn join_shape_step(&mut self, before: usize) {
        let now = self.undo_depth();
        let Some(ed) = &mut self.shape_edit else {
            return;
        };
        if now <= before {
            return;
        }
        ed.steps = if ed.step == Some(before) {
            ed.steps + (now - before) as u32
        } else {
            0
        };
        ed.step = Some(now);
    }

    /// The shape put down (the pen pressed elsewhere, another tool): its edits join the snap's
    /// step, when nothing else has made one since.
    fn put_shape_down(&mut self) {
        let Some(ed) = self.shape_edit.take() else {
            return;
        };
        if !ed.reopened && ed.step == Some(self.undo_depth()) {
            for _ in 0..ed.steps {
                self.painter.join_last_edits();
            }
        }
    }
}

/// The compositor's scratch source: line redraws painted on the GPU ([`Engine::gpu_redraw`]).
const REDRAW_SOURCE: u64 = 9 << 32;
/// The GPU's copy of what a clone stroke copies from (the picture as the stroke began).
const CLONE_SOURCE: u64 = 10 << 32;
/// Of `keys`, the tiles a feathered selection's stroke reaches for the first time (they're
/// noted in `seen`): only those are copied as the layer was before it. A tile that was
/// empty then has no copy; reached again, its own tile holds the stroke's held paint by
/// then, which mustn't be taken for the layer as it was.
fn first_reached(
    seen: &mut std::collections::HashSet<(i32, i32)>,
    keys: Vec<(i32, i32)>,
) -> Vec<(i32, i32)> {
    keys.into_iter().filter(|&k| seen.insert(k)).collect()
}
/// The tag of a stroke's last tiles read after it ended ([`Engine::gpu_late`]).
const GPU_LATE_TAG: u64 = u64::MAX - 1;

/// A feathered selection's stroke: the layer as it began, and the stroke painted whole over
/// it, where it reaches (held in into the layer: [`Engine::gpu_hold`]).
const ORIGIN_SOURCE: u64 = 14 << 32;
const WHOLE_SOURCE: u64 = 15 << 32;
/// A blend stroke's (a brush blend mode, a glaze, a dual brush) on the GPU: its buffer, the
/// layer as it was before it, and a dual brush's mask.
const BLEND_BUFFER: u64 = 11 << 32;
const BLEND_BEFORE: u64 = 12 << 32;
const BLEND_DUAL: u64 = 13 << 32;
/// A GPU stroke's tiles read back with the frames as it's drawn ([`Engine::gpu_read_ask`]).
#[derive(Default)]
struct GpuReads {
    /// the stroke's reads (a new stroke's, or one the painter takes over: another)
    tag: u64,
    /// a read is asked for and hasn't landed
    waiting: bool,
    /// it's of tiles painted (shown as they land), not tiles the brush left
    show: bool,
    /// the batch of dabs it was asked after
    at: u32,
    /// the source it reads
    src: u64,
    /// tiles painted since the last read, to read next (a styled layer, a sketchbook)
    live: std::collections::HashSet<(i32, i32)>,
}

/// The line drawn ahead of the pen ([`Engine::predicted_tail`]): from, to (document px) and
/// its radius.
pub type Tail = ((f32, f32), (f32, f32), f32);

/// How far the pen will likely move in the next `ahead_ms`, from its last samples (x, y,
/// ms, oldest first): its speed over the last ~8 ms or more, bent by how that speed was
/// changing (the bend at most half the straight part, so a sharp turn doesn't fling it).
/// None: too few samples, the pen still or paused, or too little to show.
fn predict(
    hist: &std::collections::VecDeque<(f32, f32, u32)>,
    ahead_ms: f32,
) -> Option<(f32, f32)> {
    const SPAN_MS: u32 = 8;
    const STALE_MS: u32 = 40;
    let &(x2, y2, t2) = hist.back()?;
    // (the newest sample at least SPAN_MS before the last; and one as far before that)
    let i1 = hist
        .iter()
        .rposition(|&(_, _, t)| t2.wrapping_sub(t) >= SPAN_MS && t2.wrapping_sub(t) <= STALE_MS)?;
    let (x1, y1, t1) = hist[i1];
    let dt2 = t2.wrapping_sub(t1) as f32;
    let (vx, vy) = ((x2 - x1) / dt2, (y2 - y1) / dt2);
    // (barely moving: nothing to guess)
    if vx.hypot(vy) < 0.02 {
        return None;
    }
    let (mut dx, mut dy) = (vx * ahead_ms, vy * ahead_ms);
    if let Some(i0) = hist
        .iter()
        .take(i1)
        .rposition(|&(_, _, t)| t1.wrapping_sub(t) >= SPAN_MS && t1.wrapping_sub(t) <= STALE_MS)
    {
        let (x0, y0, t0) = hist[i0];
        let dt1 = t1.wrapping_sub(t0) as f32;
        let (ux, uy) = ((x1 - x0) / dt1, (y1 - y0) / dt1);
        let k = 2.0 / (dt1 + dt2);
        let (ax, ay) = ((vx - ux) * k, (vy - uy) * k);
        let (mut bx, mut by) = (
            0.5 * ax * ahead_ms * ahead_ms,
            0.5 * ay * ahead_ms * ahead_ms,
        );
        let (bend, straight) = (bx.hypot(by), dx.hypot(dy));
        if bend > 0.5 * straight {
            let s = 0.5 * straight / bend;
            (bx, by) = (bx * s, by * s);
        }
        (dx, dy) = (dx + bx, dy + by);
    }
    Some((dx, dy))
}

/// The most tiles of a GPU stroke read back with each batch of its dabs, from those the
/// brush has left (2 MB; read as it goes, the pen's lift doesn't wait for a whole big stroke).
const TRICKLE_TILES: usize = 64;

/// A line redraw's tiles as it starts from them, by position.
type StartTiles = std::collections::HashMap<(i32, i32), Box<hokusai::TilePixels>>;

impl Engine {
    /// Strokes drawn again (moved, picked up, put down: [`tools::lines_tool`]) painted on
    /// the GPU: the tiles the redraw starts from go up into a scratch source, its dabs are
    /// painted there, and the tiles come back. None when the GPU doesn't make the picture.
    #[allow(clippy::type_complexity)]
    pub fn gpu_redraw(
        &self,
    ) -> Option<
        impl FnMut(&StartTiles, brush::gpu_dabs::GpuDabs, &[(i32, i32)]) -> Option<brush::GpuTiles>
        + use<>,
    > {
        if !self.frames.gpu.on || std::env::var_os("KRAYUMI_CPU_BRUSHES").is_some() {
            return None;
        }
        let link = self.gpu_link.clone()?;
        let (w, h) = (self.painter.width(), self.painter.height());
        let (tw, th) = (w.div_ceil(64) as i32, h.div_ceil(64) as i32);
        Some(
            move |start: &StartTiles, dabs: brush::gpu_dabs::GpuDabs, keys: &[(i32, i32)]| {
                // (tiles off the canvas aren't the GPU's: the painter does it all)
                if keys
                    .iter()
                    .any(|&(x, y)| x < 0 || y < 0 || x >= tw || y >= th)
                {
                    return None;
                }
                {
                    let mut c = link.comp.try_borrow_mut().ok()?;
                    let comp = c.as_mut().filter(|c| (c.width, c.height) == (w, h))?;
                    // (line redraws aren't held in: the selection doesn't clip line strokes)
                    comp.set_clip(&link.gpu, None).ok()?;
                    comp.forget(REDRAW_SOURCE);
                    comp.start(REDRAW_SOURCE);
                    for k in keys {
                        if let Some(t) = start.get(k) {
                            comp.put_tile(&link.gpu, REDRAW_SOURCE, *k, Some(t)).ok()?;
                        }
                    }
                }
                let painted = gpu_paint(&link, REDRAW_SOURCE, &dabs);
                let mut c = link.comp.try_borrow_mut().ok()?;
                let comp = c.as_mut()?;
                let out = painted
                    .ok()
                    .and_then(|_| comp.read_tiles(&link.gpu, REDRAW_SOURCE, keys).ok());
                comp.drop_dabs();
                comp.forget(REDRAW_SOURCE);
                out
            },
        )
    }
}

/// Dabs painted into source `src` on the GPU (with the next frame, or a read of its tiles).
/// A GPU stroke's dabs to the GPU, painted into source `src` with the next frame (or a read):
/// the tiles they may paint.
fn gpu_paint(
    link: &GpuLink,
    src: u64,
    b: &brush::gpu_dabs::GpuDabs,
) -> Result<Vec<(i32, i32)>, krayumi_gpu::Error> {
    let mut c = link
        .comp
        .try_borrow_mut()
        .map_err(|_| krayumi_gpu::Error::Missing("the compositor (busy)"))?;
    let comp = c
        .as_mut()
        .ok_or(krayumi_gpu::Error::Missing("the compositor"))?;
    let Some(bl) = &b.blend else {
        return gpu_paint_dabs(comp, &link.gpu, src, b);
    };
    // a blend stroke: its dabs into its buffer (a dual brush's second brush onto its mask),
    // then laid over the layer as it was before the stroke
    if bl.first {
        for id in [BLEND_BUFFER, BLEND_BEFORE, BLEND_DUAL] {
            comp.forget(id);
            comp.start(id);
        }
    }
    // (wanted now, so room isn't made by letting them go; gone, the painter takes over)
    for id in [BLEND_BUFFER, BLEND_BEFORE, BLEND_DUAL] {
        if !comp.has(id) {
            return Err(krayumi_gpu::Error::Missing(
                "a blend stroke's buffers on the GPU",
            ));
        }
    }
    for (k, px) in &bl.before {
        comp.put_tile(&link.gpu, BLEND_BEFORE, *k, px.as_deref())?;
    }
    gpu_paint_dabs(comp, &link.gpu, BLEND_BUFFER, b)?;
    if let Some((_, dual)) = &bl.dual {
        gpu_paint_dabs(comp, &link.gpu, BLEND_DUAL, dual)?;
    }
    comp.lay(
        &link.gpu,
        src,
        BLEND_BUFFER,
        BLEND_BEFORE,
        bl.dual.as_ref().map(|(m, _)| (BLEND_DUAL, *m)),
        &bl.keys,
        bl.mode,
        bl.cap,
        bl.keep_alpha,
    )?;
    Ok(bl.keys.clone())
}

/// The tiles a batch of dabs reaches (a blend stroke's: the tiles it lays).
fn batch_tiles(b: &brush::gpu_dabs::GpuDabs) -> Vec<(i32, i32)> {
    if let Some(bl) = &b.blend {
        return bl.keys.clone();
    }
    let mut out: Vec<(i32, i32)> = Vec::new();
    for w in &b.words {
        let (x0, y0, x1, y1) = krayumi_gpu::dab_tiles(w);
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                if !out.contains(&(tx, ty)) {
                    out.push((tx, ty));
                }
            }
        }
    }
    out
}

/// Every tile in the box around `keys`, `pad` px (in whole tiles) further out: where a style
/// reaching `pad` px changes when those tiles do.
fn style_box(keys: &[(i32, i32)], pad: i32) -> Vec<(i32, i32)> {
    if keys.is_empty() {
        return Vec::new();
    }
    let r = (pad.max(0) + 63) / 64;
    let (x0, y0) = (
        keys.iter().map(|k| k.0).min().unwrap_or(0) - r,
        keys.iter().map(|k| k.1).min().unwrap_or(0) - r,
    );
    let (x1, y1) = (
        keys.iter().map(|k| k.0).max().unwrap_or(0) + r,
        keys.iter().map(|k| k.1).max().unwrap_or(0) + r,
    );
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .collect()
}

/// A batch of dabs painted into source `src` (their pictures put up first).
fn gpu_paint_dabs(
    comp: &mut krayumi_gpu::Compositor,
    gpu: &krayumi_gpu::Gpu,
    src: u64,
    b: &brush::gpu_dabs::GpuDabs,
) -> Result<Vec<(i32, i32)>, krayumi_gpu::Error> {
    // (a batch with no dabs paints nothing: not even its drawing need be up yet. A
    // sketchbook puts the drawing up as the first dabs reach it, #960)
    if b.words.is_empty() && b.smudge.is_empty() {
        return Ok(Vec::new());
    }
    let numbers = b
        .pictures
        .iter()
        .map(|p| comp.picture(gpu, p.id, p.tex.w, p.tex.h, &p.tex.px))
        .collect::<Result<Vec<u32>, _>>()?;
    let words: Vec<[u32; krayumi_gpu::DAB_WORDS]> = (0..b.words.len())
        .map(|i| b.with_pictures(i, &numbers))
        .collect();
    comp.paint(gpu, src, &words, &b.stamps, &b.smudge, &b.samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{State, Tool};

    fn stroke(e: &mut Engine, s: &State, y: f32) {
        e.down(s, 20.0, y, 0.9, (0.0, 0.0), 0);
        for i in 1..60 {
            e.moved(20.0 + i as f32 * 3.0, y, 0.9, (0.0, 0.0), i * 4);
        }
        e.up();
        e.painter.flush();
    }

    /// pixels darker than the paper in a row band
    fn ink(e: &Engine, y0: u32, y1: u32) -> usize {
        let w = e.painter.width();
        e.painter.rgba()[(y0 * w * 4) as usize..(y1 * w * 4) as usize]
            .chunks(4)
            .filter(|p| p[0] < 200)
            .count()
    }

    #[test]
    fn strokes_paint_erase_and_undo() {
        let mut s = State::demo();
        let mut e = Engine::new(240, 80);
        stroke(&mut e, &s, 30.0);
        let painted = ink(&e, 20, 40);
        assert!(painted > 100, "the stroke painted ({painted} px)");
        // the colour: the demo's ink (22, 22, 26), not coral
        let w = e.painter.width();
        let px = &e.painter.rgba()[((30 * w + 100) * 4) as usize..][..3];
        // (the pencil is grainy and see-through: ink over paper is a neutral grey, no colour cast)
        assert!(
            px[0] < 200
                && (px[0] as i32 - px[2] as i32).abs() < 12
                && (px[0] as i32 - px[1] as i32).abs() < 12,
            "ink, not another colour: {px:?}"
        );
        // the eraser takes it away
        s.tool = Tool::Eraser;
        s.set_brush_px(20.0);
        stroke(&mut e, &s, 30.0);
        let left = ink(&e, 20, 40);
        assert!(left < painted / 4, "the eraser removed it ({left} px left)");
        // undo brings it back
        assert!(e.painter.undo());
        e.painter.flush();
        assert!(
            ink(&e, 20, 40) > painted * 3 / 4,
            "undo brought the stroke back"
        );
        // a bigger brush paints a wider line
        s.tool = Tool::Brush;
        s.set_brush_px(4.0);
        stroke(&mut e, &s, 60.0);
        let thin = ink(&e, 45, 75);
        s.set_brush_px(16.0);
        let mut e2 = Engine::new(240, 80);
        stroke(&mut e2, &s, 60.0);
        assert!(ink(&e2, 45, 75) > thin * 2, "16 px paints wider than 4 px");
    }

    /// Moving a large painted area (the owner's freeze in today's app): lifting it once,
    /// then each step of the drag only changes a matrix; the pixels land where it ends.
    #[test]
    fn moving_a_large_area_costs_nothing_per_step() {
        use std::time::Instant;
        let mut e = Engine::new(1920, 1080);
        let (w, h) = (1920usize, 1080usize);
        // 1200 × 800 of solid paint from (300, 100)
        let mut cov = vec![0u8; w * h];
        for y in 100..900 {
            cov[y * w + 300..y * w + 1500].fill(255);
        }
        assert!(e.painter.fill_mask(&cov, [200, 30, 30], 1.0));
        e.painter.flush();
        let red = |e: &Engine, x: usize, y: usize| {
            let p = &e.painter.rgba()[(y * w + x) * 4..][..3];
            p[0] > 150 && p[1] < 80
        };
        assert!(red(&e, 305, 105));

        let t = Instant::now();
        assert_eq!(e.lift(), vec![300.0, 100.0, 1500.0, 900.0]);
        let lift = t.elapsed();
        let f = e.float.as_ref().unwrap();
        assert_eq!((f.w, f.h, f.at), (1200, 800, (300.0, 100.0)));
        e.painter.flush();
        assert!(
            !red(&e, 305, 105),
            "while moving, the layer shows without the lifted paint"
        );

        // a drag: 200 steps
        let t = Instant::now();
        for i in 0..200 {
            let k = i as f32 * 0.5;
            e.float_move([1.0, 0.0, 0.0, 1.0, k, k / 2.0]);
            e.painter.flush();
        }
        let per_step = t.elapsed() / 200;

        let t = Instant::now();
        e.float_move([1.0, 0.0, 0.0, 1.0, 100.0, 50.0]);
        assert!(e.float_end(true));
        e.painter.flush();
        let commit = t.elapsed();
        assert!(e.float.is_none());
        assert!(red(&e, 405, 155), "the paint is where the drag left it");
        assert!(!red(&e, 305, 105), "and not where it was");
        assert!(
            red(&e, 1595, 945) && !red(&e, 1605, 955),
            "its far corner moved too"
        );
        // one undo puts it back
        assert!(e.painter.undo());
        e.painter.flush();
        assert!(red(&e, 305, 105) && !red(&e, 1550, 920));
        // a move by a fraction of a pixel (any zoom but 100 %) resamples every pixel
        e.painter.redo();
        e.painter.flush();
        assert!(!e.lift().is_empty());
        let t = Instant::now();
        e.float_move([1.0, 0.0, 0.0, 1.0, 93.3, 46.65]);
        assert!(e.float_end(true));
        e.painter.flush();
        let commit_fraction = t.elapsed();
        eprintln!(
            "1200×800 move: lift {lift:?}, each drag step {per_step:?}, commit {commit:?}, \
             commit after a fractional move {commit_fraction:?}"
        );
        assert!(per_step.as_micros() < 1000, "a drag step: {per_step:?}");
    }

    /// A stroke started while pixels are still being moved (a key and a pen press in the same
    /// batch of input): the move is kept and the stroke paints.
    #[test]
    fn a_stroke_while_pixels_float_keeps_both() {
        let mut s = State::demo();
        let mut e = Engine::new(240, 120);
        let (w, h) = (240usize, 120usize);
        let mut cov = vec![0u8; w * h];
        for y in 10..30 {
            cov[y * w + 10..y * w + 30].fill(255);
        }
        assert!(e.painter.fill_mask(&cov, [200, 30, 30], 1.0));
        e.painter.flush();
        assert!(!e.lift().is_empty());
        e.float_move([1.0, 0.0, 0.0, 1.0, 100.0, 0.0]);
        // the brush, before the interface turned the tool change into a commit
        s.tool = Tool::Brush;
        let at = |x: f32, ms: u32| Sample {
            x,
            y: 80.0,
            pressure: 0.9,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(&mut s, Phase::Down, at(20.0, 0));
        for i in 1..60 {
            e.pointer(&mut s, Phase::Move, at(20.0 + i as f32 * 3.0, i * 4));
        }
        e.pointer(&mut s, Phase::Up, at(200.0, 240));
        e.painter.flush();
        assert!(e.float.is_none() && !e.painter.transforming());
        let red = |e: &Engine, x: usize, y: usize| {
            let p = &e.painter.rgba()[(y * w + x) * 4..][..3];
            p[0] > 150 && p[1] < 80
        };
        assert!(red(&e, 120, 20) && !red(&e, 20, 20), "the move was kept");
        assert!(ink(&e, 70, 90) > 100, "and the stroke painted");
    }

    /// A tap (press and release without moving) paints a dot there, about the brush's size.
    #[test]
    fn a_tap_paints_a_dot() {
        let mut s = State::demo();
        for size in [4.0, 12.0, 40.0] {
            s.set_brush_px(size);
            let mut e = Engine::new(200, 200);
            e.down(&s, 100.0, 100.0, 0.8, (0.0, 0.0), 0);
            e.up();
            e.painter.flush();
            let w = 200usize;
            let inked: Vec<(usize, usize)> = (0..200 * 200)
                .filter(|i| e.painter.rgba()[i * 4] < 200)
                .map(|i| (i % w, i / w))
                .collect();
            assert!(!inked.is_empty(), "{size} px: the tap painted nothing");
            let far = inked
                .iter()
                .map(|&(x, y)| ((x as f32 - 100.0).powi(2) + (y as f32 - 100.0).powi(2)).sqrt())
                .fold(0.0, f32::max);
            assert!(
                far <= size,
                "{size} px: a dot, not a line (reaches {far} px)"
            );
            // one undo takes it
            assert!(e.painter.undo());
        }
    }
}

#[cfg(test)]
mod stroke_end_timing {
    use super::*;
    use crate::state::{State, Workspace};
    use std::time::Instant;

    /// What a stroke's start and end cost the frame they land in (tick and picture).
    #[test]
    #[ignore = "timing: cargo test --release -- --ignored stroke_end --nocapture"]
    fn stroke_end_costs() {
        let mut s = State::demo();
        s.workspace = Workspace::Draw;
        let mut e = Engine::new(1920, 1080);
        e.tick(&mut s, Instant::now());
        let _ = e.picture(&s);
        let at = |x: f32, ms: u32| Sample {
            x,
            y: 500.0,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        };
        for round in 0..5 {
            let t = Instant::now();
            e.pointer(&mut s, Phase::Down, at(300.0, 0));
            let down = t.elapsed();
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            let _ = e.picture(&s);
            let down_frame = t.elapsed();
            let mut mid = std::time::Duration::ZERO;
            for i in 1..60 {
                e.pointer(&mut s, Phase::Move, at(300.0 + i as f32 * 8.0, i * 4));
                let t = Instant::now();
                e.tick(&mut s, Instant::now());
                let _ = e.picture(&s);
                mid = mid.max(t.elapsed());
            }
            let t = Instant::now();
            e.pointer(&mut s, Phase::Up, at(780.0, 240));
            let up = t.elapsed();
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            let tick = t.elapsed();
            let t = Instant::now();
            let _ = e.picture(&s);
            let pic = t.elapsed();
            eprintln!(
                "round {round}: down {down:?}, its frame {down_frame:?}, slowest mid frame {mid:?}, up {up:?}, tick after {tick:?}, picture after {pic:?}"
            );
        }
    }

    /// A stroke's start doesn't parse its brush again (it did, at every stroke).
    #[test]
    fn a_brush_is_parsed_once() {
        let s = State::demo();
        let t = std::time::Instant::now();
        let _ = hokusai::myb::from_str(brushes::brushes()[0].myb).unwrap();
        let parse = t.elapsed();
        let _ = Engine::brush(&s).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..10 {
            let _ = Engine::brush(&s).unwrap();
        }
        let cached = t.elapsed() / 10;
        eprintln!("parsing the brush {parse:?}, from the cache {cached:?}");
        assert!(cached < parse, "{cached:?} vs {parse:?}");
    }
}

#[cfg(test)]
mod lift_with_selection {
    use super::*;
    use std::time::Instant;

    #[test]
    #[ignore = "timing: cargo test --release -- --ignored lift_with_a_selection --nocapture"]
    fn lift_with_a_selection() {
        let mut e = Engine::new(1920, 1080);
        let (w, h) = (1920usize, 1080usize);
        let mut cov = vec![0u8; w * h];
        for y in 100..900 {
            cov[y * w + 300..y * w + 1500].fill(255);
        }
        assert!(e.painter.fill_mask(&cov, [200, 30, 30], 1.0));
        e.painter.flush();
        let mut sel = vec![0u8; w * h];
        for y in 80..920 {
            sel[y * w + 280..y * w + 1520].fill(255);
        }
        e.painter.set_selection(&sel, 0);
        let mut st = crate::state::State::demo();
        st.tool = crate::state::Tool::Transform;
        for _ in 0..3 {
            let t = Instant::now();
            assert!(e.apply(&mut st, &Action::Other("Transform".into())));
            let whole = t.elapsed();
            let t = Instant::now();
            e.painter.flush();
            eprintln!("the Transform action: {whole:?}, flush {:?}", t.elapsed());
            e.apply(&mut st, &Action::Other("Transform: cancel".into()));
            e.painter.flush();
        }
        for _ in 0..3 {
            let t = Instant::now();
            assert!(!e.lift().is_empty());
            let lift = t.elapsed();
            let t = Instant::now();
            e.painter.flush();
            let flush = t.elapsed();
            eprintln!("with a selection: lift {lift:?}, flush {flush:?}");
            e.float_end(false);
            e.painter.flush();
        }
    }
}

/// The shape's handles, and a 3D form's depth handle last (on the back: where the first
/// front corner went back to).
fn edit_handles(ed: &ShapeEdit) -> Vec<(f32, f32)> {
    solid::handles(&ed.shape)
}

/// The 3D form's other strokes: drawn from the shape itself when it's a solid (see
/// [`tools::lines_tool::reshape_live`]); none when it's flat.
fn back_of(_ed: &ShapeEdit) -> tools::lines_tool::Back {
    tools::lines_tool::Back::Remove
}

#[cfg(test)]
mod predict_tests {
    use super::*;
    use crate::state::{State, Tool};
    use std::collections::VecDeque;

    fn hist(pts: &[(f32, f32, u32)]) -> VecDeque<(f32, f32, u32)> {
        pts.iter().copied().collect()
    }

    #[test]
    fn a_steady_pen_is_guessed_straight_on() {
        // 0.5 px/ms to the right
        let h = hist(&[
            (0.0, 0.0, 0),
            (4.0, 0.0, 8),
            (8.0, 0.0, 16),
            (12.0, 0.0, 24),
        ]);
        let (dx, dy) = predict(&h, 10.0).unwrap();
        assert!((dx - 5.0).abs() < 0.01 && dy.abs() < 0.01, "{dx} {dy}");
    }

    #[test]
    fn a_still_or_paused_pen_isnt_guessed() {
        assert_eq!(
            predict(
                &hist(&[(5.0, 5.0, 0), (5.0, 5.0, 10), (5.0, 5.0, 20)]),
                10.0
            ),
            None
        );
        // (its samples too far apart: a pause, not a speed)
        assert_eq!(
            predict(&hist(&[(0.0, 0.0, 0), (30.0, 0.0, 200)]), 10.0),
            None
        );
        assert_eq!(predict(&hist(&[(0.0, 0.0, 0)]), 10.0), None);
    }

    #[test]
    fn a_turn_bends_the_guess_but_never_flings_it() {
        // moving right, then turning sharply down
        let h = hist(&[(0.0, 0.0, 0), (8.0, 0.0, 8), (8.0, 8.0, 16)]);
        let (dx, dy) = predict(&h, 16.0).unwrap();
        // (the straight part: 1 px/ms down for 16 ms; the bend at most half of that)
        let straight = 16.0f32;
        let off = (dx - 0.0).hypot(dy - straight);
        assert!(off <= 0.5 * straight + 0.01, "bend {off} from ({dx}, {dy})");
        assert!(dy > 0.0, "still heading down: ({dx}, {dy})");
    }

    fn drawing() -> (Engine, State) {
        let mut s = State::demo();
        s.tool = Tool::Brush;
        s.settings.smoothing.brush = 0.0;
        s.settings.pen_prediction = true;
        (Engine::new(400, 120), s)
    }

    #[test]
    fn the_brush_has_a_tail_from_where_it_painted() {
        let (mut e, s) = drawing();
        e.down(&s, 20.0, 60.0, 0.9, (0.0, 0.0), 0);
        for i in 1..30 {
            e.moved(20.0 + i as f32 * 4.0, 60.0, 0.9, (0.0, 0.0), i * 4);
        }
        let (from, to, r) = e.predicted_tail(16.0).expect("a tail while drawing");
        let tip = e.painted.last().unwrap();
        assert_eq!(
            from,
            (tip.x, tip.y),
            "it starts where the stroke has painted"
        );
        // (the pen moves 1 px/ms right: about 16 px ahead)
        assert!(
            (to.0 - from.0 - 16.0).abs() < 1.0 && (to.1 - from.1).abs() < 0.5,
            "{to:?}"
        );
        assert!(r > 0.0);
        e.up();
        assert_eq!(e.predicted_tail(16.0), None, "none once the pen lifts");
    }

    #[test]
    fn no_tail_when_its_off_or_for_the_eraser_or_a_steady_line() {
        let run = |f: &dyn Fn(&mut State)| {
            let (mut e, mut s) = drawing();
            f(&mut s);
            e.down(&s, 20.0, 60.0, 0.9, (0.0, 0.0), 0);
            for i in 1..30 {
                e.moved(20.0 + i as f32 * 4.0, 60.0, 0.9, (0.0, 0.0), i * 4);
            }
            e.predicted_tail(16.0)
        };
        assert!(run(&|_| {}).is_some());
        assert_eq!(run(&|s| s.settings.pen_prediction = false), None);
        assert_eq!(run(&|s| s.tool = Tool::Eraser), None);
        assert_eq!(run(&|s| s.settings.smoothing.brush = 0.6), None);
    }
}
