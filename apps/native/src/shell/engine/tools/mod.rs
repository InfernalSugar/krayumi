//! The canvas tools other than the Brush and the Eraser (Fill, Lasso, Select, Transform,
//! Eyedropper, Shape, Text), the selection's and the canvas's menus, and the clipboard.
//!
//! - this file: the tools on the canvas ([`pointer`]), what the menus and keys ask for
//!   ([`apply`]), and how the brush follows the brush settings ([`tune_brush`]);
//! - [`overlay`]: what's drawn over the drawing (the selection's edge, the transform's box
//!   and handles, the lasso, a shape being drawn, the text's caret, the grid and the
//!   symmetry lines), the selection's menu, the tools' keys and the brush settings pop-up;
//! - [`geom`]: maps, polygons and outlines; [`text`]: text drawn into pixels.
//!
//! Positions are the document's pixels. The interface ([`overlay`]) never touches the
//! engine: it changes [`ToolsUi`] and pushes [`Action::Other`]s, carried out here.

pub mod assistants;
pub mod colour;
pub mod compose;
pub mod geom;
pub mod guides;
pub mod lines_tool;
pub mod overlay;
pub mod pen;
pub mod perspective_find;
pub mod text;
pub mod vertical;
pub mod warps;

use crate::shell::view::MoveShape;
use brush::{Symmetry, SymmetryMode};
use hokusai::{BrushInput, BrushSetting};

use super::{Engine, Phase, Sample};
use crate::state::{Action, State, Tool, Workspace};
use geom::Affine;

/// How near (screen pixels) a point snaps to the grid.
const SNAP_PX: f32 = 8.0;
/// Handles: how near (screen pixels) a press must be to take one; the turning handle's
/// distance above the box (screen pixels).
pub const HANDLE_REACH: f32 = 12.0;
/// How near a press takes the ruler's end with Move guides off (screen px: its handle).
pub const RULER_END_REACH: f32 = 6.0;
pub const ROTATE_ARM: f32 = 28.0;

/// A shape the Shape tool draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeKind {
    #[default]
    Line,
    Rectangle,
    Ellipse,
    /// a regular polygon in the box dragged out ([`Tooling::shape_sides`] sides)
    Polygon,
}

impl ShapeKind {
    pub fn name(self) -> &'static str {
        match self {
            ShapeKind::Line => "Line",
            ShapeKind::Rectangle => "Rectangle",
            ShapeKind::Ellipse => "Ellipse",
            ShapeKind::Polygon => "Polygon",
        }
    }
    pub fn next(self) -> ShapeKind {
        match self {
            ShapeKind::Line => ShapeKind::Rectangle,
            ShapeKind::Rectangle => ShapeKind::Ellipse,
            ShapeKind::Ellipse => ShapeKind::Polygon,
            ShapeKind::Polygon => ShapeKind::Line,
        }
    }
}

/// Symmetry, as the canvas menu offers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sym {
    #[default]
    Off,
    Vertical,
    Horizontal,
    Both,
    /// N copies turned evenly round the centre
    Radial,
}

impl Sym {
    pub const ALL: [Sym; 5] = [
        Sym::Off,
        Sym::Vertical,
        Sym::Horizontal,
        Sym::Both,
        Sym::Radial,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Sym::Off => "Off",
            Sym::Vertical => "Vertical",
            Sym::Horizontal => "Horizontal",
            Sym::Both => "Both",
            Sym::Radial => "Radial",
        }
    }
    pub fn next(self) -> Sym {
        Sym::ALL[(Sym::ALL.iter().position(|s| *s == self).unwrap_or(0) + 1) % Sym::ALL.len()]
    }
    /// The guides' mode for it (the current app's names).
    pub fn mode(self) -> &'static str {
        match self {
            Sym::Off => "off",
            Sym::Vertical => "vertical",
            Sym::Horizontal => "horizontal",
            Sym::Both => "quadrant",
            Sym::Radial => "radial",
        }
    }
    pub fn of_mode(mode: &str) -> Sym {
        Sym::ALL
            .into_iter()
            .find(|s| s.mode() == mode)
            .unwrap_or(Sym::Off)
    }
}

/// A transform in progress: the box lifted (x0, y0, x1, y1) and where it's taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XfBox {
    pub rect: [f32; 4],
    pub m: Affine,
    /// distorted (its corners anywhere) or warped (a 4×4 grid), instead of `m`
    pub shape: MoveShape,
}

impl XfBox {
    /// The box's point at (u, v) ∈ {−1, 0, 1}² (corners, edges' middles, centre), placed.
    pub fn point(&self, u: i32, v: i32) -> (f32, f32) {
        let (x, y) = self.local(u, v);
        geom::apply(self.m, x, y)
    }
    fn local(&self, u: i32, v: i32) -> (f32, f32) {
        let [x0, y0, x1, y1] = self.rect;
        let pick = |a: f32, b: f32, t: i32| match t {
            -1 => a,
            1 => b,
            _ => (a + b) / 2.0,
        };
        (pick(x0, x1, u), pick(y0, y1, v))
    }
    /// The corners, placed: top left, top right, bottom right, bottom left.
    pub fn corners(&self) -> [(f32, f32); 4] {
        [
            self.point(-1, -1),
            self.point(1, -1),
            self.point(1, 1),
            self.point(-1, 1),
        ]
    }
    /// The turning handle, `arm` document pixels out from the top edge's middle.
    pub fn rotate_handle(&self, arm: f32) -> (f32, f32) {
        let top = self.point(0, -1);
        let mid = self.point(0, 0);
        let (dx, dy) = (top.0 - mid.0, top.1 - mid.1);
        let len = dx.hypot(dy);
        // a box squashed flat: straight up
        let (ux, uy) = if len < 1e-3 {
            (0.0, -1.0)
        } else {
            (dx / len, dy / len)
        };
        (top.0 + ux * arm, top.1 + uy * arm)
    }
}

/// Text being typed on its text layer, as the current app's: what's typed (the interface
/// types into `text`), how it looks and where (`spec`; its `text` follows), its layer and
/// whether the layer was made for it (an empty one goes again); its box and the caret's
/// place from the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct TextUi {
    pub text: String,
    pub spec: text::TextSpec,
    pub layer: u32,
    pub made: bool,
    /// the box (before turning): w, h; its corners on the canvas (turned)
    pub size: (f32, f32),
    pub corners: [(f32, f32); 4],
    /// after the last character, in the box: x, top, height
    pub caret: (f32, f32, f32),
}

/// What the interface shows of these tools (in [`State::tooling`]): the selection's outline,
/// a transform's box, a shape being drawn… in document pixels; and the canvas menu's
/// settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolsUi {
    /// the brush the steady-lines preset was last put in place for (`brushes::steady`)
    pub steady_for: String,
    /// the selection's edge, as closed loops, and its bounding box (x0, y0, x1, y1)
    pub outline: Vec<Vec<(f32, f32)>>,
    pub selection: Option<[f32; 4]>,
    /// a rectangle being dragged out (x0, y0, x1, y1), a lasso being drawn
    pub marquee: Option<[f32; 4]>,
    pub lasso: Vec<(f32, f32)>,
    pub transform: Option<XfBox>,
    /// the layers a transform carries (S18-T38: picked together, or the group picked in the
    /// panel); empty: the active layer only (moved on the GPU)
    pub transform_layers: Vec<u32>,
    /// the transform's own undo (S18-T38): the box as it was before each change (a drag, a
    /// typed size, Fit…), and the ones undone; Undo while transforming steps through these
    pub xf_past: Vec<XfBox>,
    pub xf_next: Vec<XfBox>,
    /// the box as a press on it found it (a drag's change is kept when it lets go)
    pub xf_down: Option<XfBox>,
    /// Transform's pixels kept sharp (the nearest, no smoothing) rather than smooth
    pub xf_nearest: bool,
    /// a mesh, puppet or perspective warp being made (`warps`)
    pub warp: Option<warps::WarpEdit>,
    /// Transform's typed width, height and angle (as typed)
    pub xf_typed: [String; 3],
    /// what a transform's box snaps to besides the canvas: the other layers' boxes
    pub snap_boxes: Vec<[f32; 4]>,
    /// a shape being dragged out (from, to), and the kind the Shape tool draws
    pub shape: Option<[(f32, f32); 2]>,
    pub shape_kind: ShapeKind,
    /// the Shape tool makes shape layers (kept editable) instead of painting the shape
    pub shape_layer: bool,
    /// a polygon's sides (3–64)
    pub shape_sides: u32,
    pub text: Option<TextUi>,
    /// how the next text looks (the Text settings while none is typed)
    pub text_style: text::TextSpec,
    /// a change of the text's look goes from where it's typed on (a styled run), not to
    /// all of it
    pub text_from_here: bool,
    /// the fonts the Text settings offer (the engine's: generic, installed, imported)
    pub fonts: Vec<String>,
    /// the drawing guides (grid, perspective, ruler, symmetry, composition: the current
    /// app's), for a document this size; Move guides (a press on a guide's point drags it);
    /// the layers whose strokes keep to the guides' directions (drawing assist), by id
    pub guides: guides::Guides,
    pub guides_for: (u32, u32),
    pub move_guides: bool,
    pub assist: Vec<u32>,
    /// strokes and points snap to the grid's crossings when it shows
    pub snap: bool,
    /// (only remembered for now: nothing records yet)
    pub timelapse: bool,
    /// something is on the clipboard
    pub has_clip: bool,
    /// Shift and Alt held (set by the shell before each press): Shift adds to the
    /// selection, keeps a shape square and a scale even, turns in 15° steps, moves along
    /// one axis; Alt takes away from the selection
    pub shift: bool,
    /// the on-screen Shift (#1163, no keyboard): held as the key is, for the next stroke
    /// or shape (`touch_shift_locked`: until it's tapped again)
    pub touch_shift: bool,
    pub touch_shift_locked: bool,
    /// the stroke's drawn with a pen (else a mouse or a finger: no pressure of its own)
    pub pen_input: bool,
    /// a colour being picked (S18-T28): the loupe the canvas shows under the pointer
    pub loupe: Option<Loupe>,
    /// the pen's twist now (degrees; 0 for a mouse, or a pen that reads none)
    pub twist: f32,
    /// the pen is over the canvas, not touching (the outline then shows the next dab: its
    /// size at the pressure the pen's been drawing with lately, `usual_pressure`)
    pub hovering: bool,
    pub usual_pressure: f32,
    pub alt: bool,
    /// Ctrl held at the press (a transform's corner dragged on its own: Distort)
    pub ctrl: bool,
    /// Liquify's reach (document px) and how hard it pushes (0.1–1), as the current app's
    pub liquify_size: f32,
    /// where a Liquify drag is (document px): its circle follows it (the window doesn't
    /// move the interface's pointer during a drag)
    pub liquify_at: Option<(f32, f32)>,
    pub liquify_strength: f32,
    /// liquify's mode (of [`LIQUIFY_MODES`]), its distortion and momentum (0–1), and
    /// whether pen pressure sets the strength
    pub liquify_mode: usize,
    pub liquify_distortion: f32,
    pub liquify_momentum: f32,
    pub liquify_pressure: bool,
    /// Smudge's strength (0–1: a short soft blend to dragging paint a long way)
    pub smudge_strength: f32,
    /// Clone: where it copies from (None: not set yet), the next press sets it ("Set
    /// source"), aligned (later strokes keep the first stroke's offset), what you see or
    /// this layer, heal (blends the copy's tone into the place)
    pub clone_from: Option<(f32, f32)>,
    pub clone_setting: bool,
    pub clone_aligned: bool,
    pub clone_all_layers: bool,
    pub clone_heal: bool,
    /// Clone's mode (of `heal::MODES`): copy from a source, spot heal, patch; and the
    /// spot-heal stroke or patch drag under way
    pub clone_mode: usize,
    pub heal_drag: Option<crate::shell::engine::heal::Drag>,
    /// a brush engine Help's live previews try on the brush (`brush::engines::Engine`'s
    /// spec; never saved to it)
    pub engine_try: Option<String>,
    /// Gradient: its shape; its end in the colour (`gradient_end`, sRGB) or see-through
    /// (None), as the current app's, unless it has its own colours (`gradient_ramp`, made
    /// in its window: `gradient_ui`); dithered or not
    pub gradient_shape: brush::gradient::Shape,
    pub gradient_end: Option<[f32; 3]>,
    pub gradient_ramp: Option<brush::gradient::Ramp>,
    pub gradient_dither: bool,
    /// the Pen's path being made, and whether its stroke tapers at the ends
    pub pen: pen::PenPath,
    pub pen_taper: bool,
    /// the last line measured (from, to; document px)
    pub measure: Option<[(f32, f32); 2]>,
    /// the interface's own memory (see `overlay`)
    pub memo: overlay::Memo,
    /// the selection tools' settings, as the current app's (`tool-options`): the mode
    /// (0 new, 1 add, 2 take away, 3 intersect), the Select tool's ellipse, the magic wand's
    /// tolerance (0–0.6), joined-up area or every similar colour, what you see or this layer;
    /// feather and grow by (px)
    pub select_mode: u8,
    pub ellipse: bool,
    pub wand_tolerance: f32,
    pub wand_contiguous: bool,
    pub wand_all_layers: bool,
    /// the wand's area from the reference's lines (the Fill's Lines from), its gaps closed
    /// as the Fill's
    pub wand_lines_ref: bool,
    pub feather_px: f32,
    pub grow_px: f32,
    /// the lasso clicked point by point (each click a corner; the first point or Enter
    /// closes it)
    pub poly: bool,
    /// which of the lasso's points are corners (clicked: straight edges meet there)
    pub lasso_corner: Vec<bool>,
    /// the lasso fill: cut the shape out instead (Alt flips it), smoothing of its freehand
    /// parts (0–1), hard edges
    pub lasso_erase: bool,
    pub lasso_smoothing: f32,
    pub lasso_hard: bool,
    /// the lasso snaps its freehand points to edges in the picture (Photoshop's magnetic
    /// lasso)
    pub lasso_magnet: bool,
    /// the Fill: tolerance (0–0.6), what you see or this layer, the lines from another
    /// layer (0: none), carried on through the next frames
    pub fill_tolerance: f32,
    pub fill_all_layers: bool,
    pub fill_ref: u32,
    /// Colour lines from flats: how far the lines go to the darkened flat colour, 0–1
    pub line_colour_strength: f32,
    /// the reference layer (a layer's menu, as Procreate's): fills take its lines, and brush
    /// strokes on other layers stay inside the shape of its lines they start in (0: none)
    pub paint_inside: u32,
    pub fill_across: bool,
    /// Set up colour layers' tones: the Shadow's (on Multiply), the Highlight's, and whether
    /// the Highlight adds its light (Add) rather than screening it
    pub shade_tone: [u8; 3],
    pub light_tone: [u8; 3],
    pub light_add: bool,
    /// colour fill: each selection fills with the colour as it's made
    pub select_fill: bool,
    /// the crop frame, while it's up (`engine::crop`)
    pub crop: Option<super::crop::CropFrame>,
    /// the last colour fill can still change (its colour, opacity)
    pub fill_live: Option<([u8; 3], f32)>,
    /// a colour dropped on the drawing, its spread still adjustable; "Continue filling":
    /// presses fill with it (while the tool it began with stays)
    pub dropped: Option<colour::Dropped>,
    pub drop_continue: Option<([f32; 4], Tool)>,
    /// the Spread slider's value while it's dragged
    pub drop_spread: Option<f32>,
    /// Vector select: the picked strokes, the box being dragged out; the eraser on a line
    /// layer takes whole lines (else it stays as an erase mark)
    pub line_sel: Option<lines_tool::LineSel>,
    pub line_marquee: Option<[f32; 4]>,
    /// what the eraser does on a vector layer (an erase mark, a cut, whole lines); Smudge
    /// on a vector layer bends the strokes instead of smudging
    pub line_erase: lines_tool::LineErase,
    pub line_bend: bool,
    /// Vector select: the correction sliders (smooth, simplify, taper) and the width brush
    pub line_fix: super::line_fix::Fix,
    pub line_width: super::line_fix::Width,
    /// what the canvas draws for the picked strokes (the engine's)
    pub line_view: Option<lines_tool::LineView>,
    /// a stamp being dragged out: where each lands (x, y, radius, angle in degrees; its
    /// symmetry copies too), painted once when the pen lifts
    pub stamp_view: Vec<[f32; 4]>,
    /// Edit Shape: the last snapped shape's handles (its corners, or a circle's middle and
    /// axes), to drag
    pub shape_handles: Vec<(f32, f32)>,
    /// the active layer's speed or focus lines, for their handles (`engine::fill`)
    pub lines: Option<crate::shell::engine::fill::FillSet>,
    /// Edit Shape: the last snapped shape itself (its bar offers its other forms)
    pub shape_now: Option<super::quickshape::EditShape>,
    /// the curve a snapped stroke was before the bar's Straight made it a line
    pub shape_kept: Option<super::quickshape::EditShape>,
    /// the other kinds it could be (the bar offers them, fitted again to the stroke)
    pub shape_alts: Vec<super::quickshape::Kind>,
    /// the shape's Edit is on (the bar's): drags move and turn it
    pub shape_moving: bool,
    /// the last snapped shape made 3D (the bar shows Flat and its 3D form picked)
    pub shape_solid: bool,
    /// Snap to ink: where a stroke would join ink now (a small ring shows there)
    pub ink_mark: Option<(f32, f32)>,
    /// Shift held between strokes: the straight line a click would draw from the last
    /// stroke's end (x0, y0, x1, y1)
    pub line_hover: Option<[f32; 4]>,
    /// the project's reference pictures and how the one showing is viewed
    pub refs: crate::shell::refs::Refs,
    /// the history, oldest first (each step's name), and how many are done (the rest are
    /// undone, redo brings them back)
    pub history: Vec<String>,
    pub history_done: usize,
    /// the History panel's tab: 0 the steps, 1 the strokes (change the past)
    pub history_tab: usize,
    pub past: super::past::PastView,
    /// strokes changed there (for practice)
    pub past_changes: u32,
    /// a text (or line) layer something was about to paint on: asked whether to make it
    /// plain pixels first (its id)
    pub rasterize_ask: Option<u32>,
}

impl Default for ToolsUi {
    fn default() -> Self {
        ToolsUi {
            steady_for: String::new(),
            outline: Vec::new(),
            stamp_view: Vec::new(),
            shape_handles: Vec::new(),
            lines: None,
            shape_solid: false,
            shape_now: None,
            shape_kept: None,
            shape_alts: Vec::new(),
            shape_moving: false,
            ink_mark: None,
            line_hover: None,
            refs: Default::default(),
            history: Vec::new(),
            history_done: 0,
            history_tab: 0,
            past: Default::default(),
            past_changes: 0,
            selection: None,
            marquee: None,
            lasso: Vec::new(),
            transform: None,
            transform_layers: Vec::new(),
            xf_past: Vec::new(),
            xf_next: Vec::new(),
            xf_down: None,
            xf_nearest: false,
            warp: None,
            xf_typed: Default::default(),
            snap_boxes: Vec::new(),
            shape: None,
            shape_kind: ShapeKind::default(),
            shape_layer: false,
            shape_sides: 6,
            text: None,
            text_style: text::TextSpec::default(),
            text_from_here: false,
            fonts: text::GENERIC_FONTS.iter().map(|f| f.to_string()).collect(),
            guides: guides::default_guides(1920.0, 1080.0),
            guides_for: (0, 0),
            move_guides: false,
            assist: Vec::new(),
            snap: true,
            // (the current app records it always)
            timelapse: true,
            has_clip: false,
            shift: false,
            touch_shift: false,
            touch_shift_locked: false,
            pen_input: false,
            loupe: None,
            twist: 0.0,
            hovering: false,
            usual_pressure: 0.5,
            ctrl: false,
            liquify_size: 60.0,
            liquify_at: None,
            liquify_strength: 0.6,
            liquify_mode: 0,
            liquify_distortion: 0.5,
            liquify_momentum: 0.0,
            liquify_pressure: true,
            smudge_strength: 0.6,
            clone_from: None,
            clone_setting: false,
            clone_aligned: true,
            clone_all_layers: false,
            clone_heal: false,
            clone_mode: 0,
            heal_drag: None,
            engine_try: None,
            gradient_shape: brush::gradient::Shape::Linear,
            gradient_end: None,
            gradient_ramp: None,
            gradient_dither: true,
            pen: pen::PenPath::default(),
            pen_taper: true,
            measure: None,
            select_mode: 0,
            ellipse: false,
            wand_tolerance: 0.15,
            wand_contiguous: true,
            wand_all_layers: true,
            wand_lines_ref: false,
            feather_px: 16.0,
            grow_px: 4.0,
            poly: false,
            lasso_corner: Vec::new(),
            lasso_erase: false,
            lasso_smoothing: 0.0,
            lasso_hard: false,
            lasso_magnet: false,
            fill_tolerance: 0.12,
            fill_all_layers: true,
            fill_ref: 0,
            line_colour_strength: 0.7,
            paint_inside: 0,
            fill_across: false,
            shade_tone: colour::SHADOW_TONES[0].1,
            light_tone: colour::HIGHLIGHT_TONES[0].1,
            light_add: false,
            select_fill: false,
            crop: None,
            fill_live: None,
            dropped: None,
            drop_continue: None,
            drop_spread: None,
            line_sel: None,
            line_marquee: None,
            line_erase: lines_tool::LineErase::Mark,
            line_bend: false,
            line_fix: Default::default(),
            line_width: Default::default(),
            line_view: None,
            rasterize_ask: None,
            alt: false,
            memo: overlay::Memo::default(),
        }
    }
}

impl ToolsUi {
    /// The hint the canvas menu shows beside `item` (its state), if it has one.
    /// Symmetry as the canvas menu names it.
    pub fn symmetry(&self) -> Sym {
        Sym::of_mode(&self.guides.symmetry.mode)
    }

    /// Whether the grid shows.
    pub fn grid(&self) -> bool {
        self.guides.grid.on
    }

    pub fn menu_hint(&self, item: &str) -> Option<String> {
        Some(match item {
            "Guides" => {
                let g = &self.guides;
                let on: Vec<String> = [
                    g.grid.on.then(|| {
                        if g.grid.kind == "isometric" {
                            "Isometric grid".to_string()
                        } else {
                            "Grid".to_string()
                        }
                    }),
                    (g.perspective.points > 0).then(|| format!("{}-point", g.perspective.points)),
                    g.ruler.on.then(|| "Ruler".to_string()),
                    guides::composition_on(g).then(|| "Composition".to_string()),
                    g.lighting.showing().then(|| "Lights".to_string()),
                ]
                .into_iter()
                .flatten()
                .collect();
                format!(
                    "{} ›",
                    if on.is_empty() {
                        "Off".into()
                    } else {
                        on.join(" · ")
                    }
                )
            }
            "Symmetry" => format!("{} ›", self.symmetry().name()),
            "Grid" => if self.guides.grid.on { "✓" } else { "" }.into(),
            "Snap to guides" => if self.snap { "✓" } else { "" }.into(),
            "Record timelapse" => if self.timelapse { "● on" } else { "●" }.into(),
            _ => return None,
        })
    }
}

/// What the pixels copied are.
#[derive(Debug, Clone)]
struct Clip {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    /// straight RGBA8
    rgba: Vec<u8>,
}

/// What a press on the canvas is doing.
#[derive(Debug, Clone, Copy, Default)]
enum Drag {
    #[default]
    None,
    Marquee {
        from: (f32, f32),
        op: u8,
        /// Shift with no selection yet: kept square (round)
        square: bool,
    },
    Lasso {
        op: u8,
    },
    /// a freehand run dragged while a lasso is placed point by point
    LassoRun,
    /// liquifying: where the pointer was
    Liquify {
        last: (f32, f32),
        /// the pen's pressure (a mouse: None), and when the last dab went down
        pressure: Option<f32>,
        at: std::time::Instant,
    },
    /// a line being measured
    Measure,
    /// a guide's point dragged (Move guides)
    Guide(GuideHandle),
    /// the text being typed moved (from where it was)
    TextMove {
        start: (f32, f32),
        from: (f32, f32),
    },
    /// a pen path's anchor or handle dragged
    Pen {
        index: usize,
        part: pen::Part,
        broken: bool,
    },
    /// a gradient dragged from here
    Gradient {
        from: (f32, f32),
        moved: bool,
    },
    Xf {
        grab: Grab,
        from: (f32, f32),
        m0: Affine,
        shape0: MoveShape,
    },
    Shape {
        from: (f32, f32),
        pressure: f32,
    },
    Pick,
}

/// Which part of the transform's box a press took.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    Move,
    /// a corner or an edge's middle: (u, v) ∈ {−1, 0, 1}²
    Scale(i32, i32),
    Rotate,
    /// distorting: a corner on its own (0–3); warping: a grid point (0–15); either: the
    /// whole shape moved
    Corner(usize),
    Point(usize),
    Whole,
}

/// What's copied, as another project's tools take it over (tabs).
#[derive(Debug, Clone, Default)]
pub struct Copied(Option<Clip>);

impl Tools {
    /// What's copied (for another tab: copying goes with you).
    pub fn clip_copy(&self) -> Copied {
        Copied(self.clip.clone())
    }

    /// Takes over what another tab copied (nothing copied there: what's here stays).
    pub fn set_clip(&mut self, c: Copied) {
        if c.0.is_some() {
            self.clip = c.0;
        }
    }
}

/// What these tools keep between events (a lasso's points, a transform in progress…).
#[derive(Default)]
pub struct Tools {
    drag: Drag,
    /// the picture's brightness while a magnetic lasso is drawn (width, height, values)
    magnet: Option<(usize, usize, Vec<f32>)>,
    clip: Option<Clip>,
    pub typesetter: Option<text::Typesetter>,
    /// font files imported (family, file name as kept in the project, bytes)
    pub fonts: Vec<(String, String, Vec<u8>)>,
    /// installed fonts already looked for to keep with the project (S23-T18), by family
    pub kept_system: std::collections::HashSet<String>,
    /// the floating pixels are a paste (on no layer until kept), not lifted
    pasting: bool,
    /// a press taken by "Continue filling" (its moves and letting go are too)
    pub drop_press: bool,
    /// the Vector select tool's press, a live change, the strokes copied
    pub lines: lines_tool::LineTool,
    /// a fill being carried through the next frames
    pub carry: Option<colour::Carry>,
}

impl std::fmt::Debug for Tools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tools")
            .field("drag", &self.drag)
            .field("clip", &self.clip.as_ref().map(|c| (c.x, c.y, c.w, c.h)))
            .finish_non_exhaustive()
    }
}

/// The selection op, as the current app's `opOf`: Shift+Alt intersect, Shift add, Alt take
/// away, else the mode the settings say.
fn op(s: &State) -> u8 {
    match (s.tooling.shift, s.tooling.alt) {
        (true, true) => 3,
        (true, false) => 1,
        (false, true) => 2,
        _ => s.tooling.select_mode.min(3),
    }
}

/// A box from `from` to `to`, square when `square` (the longer side, towards `to`).
fn boxed(from: (f32, f32), to: (f32, f32), square: bool) -> [f32; 4] {
    if !square {
        return [from.0, from.1, to.0, to.1];
    }
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = dx.abs().max(dy.abs());
    [
        from.0,
        from.1,
        from.0 + d.copysign(dx),
        from.1 + d.copysign(dy),
    ]
}

/// What a measured line reads, as the current app's: its length in pixels and its angle
/// (0–180°, counter-clockwise from the right, as a protractor reads).
pub fn measure_text(m: [(f32, f32); 2]) -> String {
    let [(ax, ay), (bx, by)] = m;
    let len = (bx - ax).hypot(by - ay);
    let deg = ((-(by - ay)).atan2(bx - ax).to_degrees() % 180.0 + 180.0) % 180.0;
    format!("{} px · {}°", len.round(), deg.round() as i32 % 180)
}

/// Shift's angle step for every tool (lines, strokes, gradients, turns): 15°.
pub const SNAP_DEG: f32 = 15.0;

/// `to` turned onto the nearest `deg`-degree step round `from`.
pub(crate) fn snap_angle(from: (f32, f32), to: (f32, f32), deg: f32) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let step = deg.to_radians();
    let a = (dy.atan2(dx) / step).round() * step;
    let d = dx.hypot(dy);
    (from.0 + d * a.cos(), from.1 + d * a.sin())
}

/// An ellipse inside a box, as a polygon fine enough to fill smoothly.
fn ellipse_points(r: [f32; 4]) -> Vec<(f32, f32)> {
    let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    let (rx, ry) = (((r[2] - r[0]) / 2.0).abs(), ((r[3] - r[1]) / 2.0).abs());
    let n = ((rx + ry) * 0.6).clamp(24.0, 720.0) as usize;
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// The colour as the painter takes it.
pub(super) fn rgb(s: &State) -> [u8; 3] {
    // (a greyscale project: its grey, whatever set the colour just now)
    let c = if s.grey.on {
        super::greyscale::grey(s.colour)
    } else {
        s.colour
    };
    let [r, g, b, _] = c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    [r, g, b]
}

/// The opacity strokes paint with now (0–1), as others' apps are told it.
pub fn stroke_opacity(s: &State) -> f32 {
    opacity(s)
}

pub(crate) fn opacity(s: &State) -> f32 {
    (s.panel.opacity / 100.0).clamp(super::brushes::OPACITY_MIN, 1.0)
}

/// A point snapped to the grid's crossings (when the grid shows and snapping is on), each
/// way on its own for a square grid.
fn snap(s: &State, p: (f32, f32)) -> (f32, f32) {
    let g = &s.tooling.guides;
    if !(g.grid.on && s.tooling.snap) {
        return p;
    }
    let reach = SNAP_PX / s.view.zoom.max(1e-3);
    let c = guides::snap_to_grid(g, [p.0, p.1]);
    if g.grid.kind == "square" {
        let one = |v: f32, gv: f32| if (gv - v).abs() <= reach { gv } else { v };
        return (one(p.0, c[0]), one(p.1, c[1]));
    }
    if (c[0] - p.0).hypot(c[1] - p.1) <= reach {
        (c[0], c[1])
    } else {
        p
    }
}

/// Keeps the tools' state in step with the painter (an undo while transforming or
/// typing cancels those).
/// The guides are the document's size (a new one: the ones last on, in its middle; an
/// opened one has its own), and the painter's symmetry follows them (before any stroke).
pub fn sync_guides(e: &mut Engine, s: &mut State) {
    let size = (e.painter.width(), e.painter.height());
    if s.tooling.guides_for != size {
        s.tooling.guides = guides::centred(&s.tooling.guides, size.0 as f32, size.1 as f32);
        s.tooling.guides_for = size;
    }
    painter_symmetry(e, s);
}

fn sync(e: &mut Engine, s: &mut State) {
    sync_guides(e, s);
    if s.tooling.transform.is_some() && !e.painter.transforming() && !e.tools.pasting {
        e.float = None;
        e.tools.drag = Drag::None;
        s.tooling.transform = None;
        refresh_selection(e, s);
    }
    xf_forget(s);
    if s.tooling.text.is_some() && e.painter.text_layer() == 0 {
        s.tooling.text = None;
    }
}

/// A pointer on the canvas with one of these tools.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    sync(e, s);
    let at = (p.x, p.y);
    if phase == Phase::Down {
        // a press with another tool ends the typing and the transform
        if s.tool != Tool::Text {
            text_commit(e, s);
        }
        if s.tool != Tool::Transform {
            xf_commit(e, s);
        }
    }
    match (s.tool, phase) {
        (Tool::Fill, Phase::Down) => {
            let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
            if at.0 < 0.0 || at.1 < 0.0 || at.0 >= w || at.1 >= h {
                return;
            }
            let on_lines = e
                .painter
                .layers()
                .iter()
                .any(|l| l.id == e.painter.active_layer() && l.props.lines)
                && !e.painter.is_editing_mask();
            let xy = (at.0 as u32, at.1 as u32);
            if on_lines {
                colour::fill_under_lines(e, s, xy);
            } else if fill_at(e, s, at) && s.tooling.fill_ref != 0 {
                // (a drawing the fill started on a blank frame joins the sheet first: the
                // colour drawing is it)
                super::frames::sync(e, s);
                colour::carry(e, s, xy);
            }
        }
        (Tool::Eyedropper, Phase::Down) => {
            e.tools.drag = Drag::Pick;
            pick(e, s, at);
        }
        (Tool::Eyedropper, Phase::Move) if matches!(e.tools.drag, Drag::Pick) => pick(e, s, at),
        (Tool::Eyedropper, Phase::Up) => {
            e.tools.drag = Drag::None;
            pick_done(s);
        }
        (Tool::Select, Phase::Down) => {
            let from = snap(s, at);
            // (Shift at the press adds to a selection; with none yet, it just shapes the box)
            let square = s.tooling.shift && !s.tooling.alt && s.tooling.selection.is_none();
            let op = if square {
                s.tooling.select_mode.min(3)
            } else {
                op(s)
            };
            e.tools.drag = Drag::Marquee { from, op, square };
            s.tooling.marquee = Some([from.0, from.1, from.0, from.1]);
        }
        (Tool::Select, Phase::Move) => {
            if let Drag::Marquee { from, square, .. } = e.tools.drag {
                s.tooling.marquee = Some(boxed(from, snap(s, at), square));
            }
        }
        (Tool::Select, Phase::Up) => {
            if let Drag::Marquee { from, op, square } = std::mem::take(&mut e.tools.drag) {
                let r = boxed(from, snap(s, at), square);
                s.tooling.marquee = None;
                if s.tooling.ellipse && (r[2] - r[0]).abs() >= 1.0 && (r[3] - r[1]).abs() >= 1.0 {
                    select_polygon(e, s, &ellipse_points(r), op);
                } else {
                    select_rect(e, s, r, op);
                }
            }
        }
        (Tool::Wand, Phase::Down) => {
            if at.0 >= 0.0 && at.1 >= 0.0 {
                let (x, y) = (at.0 as u32, at.1 as u32);
                let t = &s.tooling;
                let (tol, all, op) = (t.wand_tolerance, t.wand_all_layers, op(s));
                let joined = t.wand_contiguous;
                // its lines from the reference: the one area they close round (the Fill's
                // gaps), whatever colour is there
                let lines = wand_lines(e, s);
                let done = if let Some(refs) = &lines {
                    let gap = if s.panel.close_gaps {
                        s.settings.fill_gap_engine()
                    } else {
                        0
                    };
                    e.painter.select_wand_from(x, y, tol, gap, refs, op)
                } else if joined {
                    e.painter.select_wand(x, y, tol, all, op)
                } else {
                    e.painter.select_colour_range(x, y, tol, all, op)
                };
                if done {
                    if lines.is_some() {
                        s.wand_line_picks += 1;
                    }
                    selected(e, s, op);
                }
            }
        }
        // point by point: each click a corner; the first point again closes it
        (Tool::Lasso, Phase::Down) if s.tooling.poly => {
            let near = 10.0 / s.view.zoom.max(1e-3);
            let first = s.tooling.lasso.first().copied().unwrap_or(at);
            // (a double-click closes it too)
            let twice = p.ms.saturating_sub(s.tooling.memo.lasso_click) < 400
                && s.tooling
                    .lasso
                    .last()
                    .is_some_and(|l| (at.0 - l.0).hypot(at.1 - l.1) <= near);
            s.tooling.memo.lasso_click = p.ms;
            if (s.tooling.lasso.len() >= 3 && (at.0 - first.0).hypot(at.1 - first.1) <= near)
                || (twice && s.tooling.lasso.len() >= 3)
            {
                lasso_close(e, s);
            } else {
                s.tooling.lasso.push(at);
                s.tooling.lasso_corner.push(true);
                e.tools.drag = Drag::LassoRun;
            }
        }
        // a drag while placing it: a freehand run, its end a corner
        (Tool::Lasso, Phase::Move) if s.tooling.poly => {
            if matches!(e.tools.drag, Drag::LassoRun) {
                let last = s.tooling.lasso.last().copied().unwrap_or(at);
                let step = (1.0 / s.view.zoom.max(1e-3)).max(1.0);
                if (at.0 - last.0).hypot(at.1 - last.1) >= step.max(4.0 / s.view.zoom.max(1e-3)) {
                    s.tooling.lasso.push(at);
                    s.tooling.lasso_corner.push(false);
                }
            }
        }
        (Tool::Lasso, Phase::Up) if s.tooling.poly => {
            if matches!(std::mem::take(&mut e.tools.drag), Drag::LassoRun)
                && let Some(c) = s.tooling.lasso_corner.last_mut()
            {
                *c = true;
            }
        }
        (Tool::Lasso, Phase::Down) => {
            e.tools.drag = Drag::Lasso { op: op(s) };
            // the magnetic lasso reads the picture as it shows, once a drag
            e.tools.magnet = s.tooling.lasso_magnet.then(|| {
                let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
                (
                    w,
                    h,
                    geom::brightness(&e.painter.render_frame(&[], 1, &[]), w, h),
                )
            });
            let at = magnetic(e, s, at);
            s.tooling.lasso = vec![at];
            s.tooling.lasso_corner = vec![false];
            s.tooling.memo.lasso_alt = s.tooling.alt;
            s.tooling.memo.lasso_click = p.ms;
        }
        (Tool::Lasso, Phase::Move) => {
            if matches!(e.tools.drag, Drag::Lasso { .. }) {
                let last = s.tooling.lasso.last().copied().unwrap_or(at);
                // a point a document pixel or a screen pixel on, whichever is more
                let step = (1.0 / s.view.zoom.max(1e-3)).max(1.0);
                if (at.0 - last.0).hypot(at.1 - last.1) >= step {
                    let at = magnetic(e, s, at);
                    s.tooling.lasso.push(at);
                    s.tooling.lasso_corner.push(false);
                }
            }
        }
        (Tool::Lasso, Phase::Up) => {
            e.tools.magnet = None;
            if let Drag::Lasso { op } = std::mem::take(&mut e.tools.drag) {
                // a click, not a drag: the lasso goes point by point from here
                let first = s.tooling.lasso.first().copied().unwrap_or(at);
                let still = 3.0 / s.view.zoom.max(1e-3);
                if s.tooling.lasso.len() <= 2 && (at.0 - first.0).hypot(at.1 - first.1) <= still {
                    s.tooling.lasso = vec![first];
                    s.tooling.lasso_corner = vec![true];
                    s.tooling.poly = true;
                    s.tooling.memo.poly_op = op;
                    return;
                }
                s.tooling.lasso.push(at);
                s.tooling.lasso_corner.push(false);
                let pts = std::mem::take(&mut s.tooling.lasso);
                lasso_done(e, s, &pts, op);
            }
        }
        // a warp being made: its points, handles, pins or planes
        (Tool::Transform, _) if s.tooling.warp.is_some() => warps::pointer(e, s, phase, at),
        (Tool::Transform, Phase::Down) => {
            if !xf_begin(e, s) {
                return;
            }
            let Some(mut b) = s.tooling.transform else {
                return;
            };
            s.tooling.xf_down = Some(b);
            let reach = HANDLE_REACH / s.view.zoom.max(1e-3);
            let near = |q: (f32, f32)| (q.0 - at.0).hypot(q.1 - at.1) <= reach;
            // Ctrl+drag a corner: distorting from here (as the current app's)
            if b.shape == MoveShape::Plain && s.tooling.ctrl && b.corners().iter().any(|c| near(*c))
            {
                b.shape = MoveShape::Distort(b.corners());
                xf_set_shape(e, s, b.shape);
            }
            let grab = match b.shape {
                MoveShape::Plain => grab_at(&b, at, s.view.zoom),
                MoveShape::Distort(q) => (0..4)
                    .find(|&k| near(q[k]))
                    .map_or(Grab::Whole, Grab::Corner),
                MoveShape::Warp(g) => (0..16)
                    .min_by(|&a, &c| {
                        let d = |p: (f32, f32)| (p.0 - at.0).hypot(p.1 - at.1);
                        d(g[a]).total_cmp(&d(g[c]))
                    })
                    .filter(|&k| near(g[k]))
                    .map_or(Grab::Whole, Grab::Point),
                // (a warp's own points: `warps::pointer`)
                MoveShape::Grid(_) => Grab::Whole,
            };
            e.tools.drag = Drag::Xf {
                grab,
                from: at,
                m0: b.m,
                shape0: b.shape,
            };
        }
        (Tool::Transform, Phase::Move | Phase::Up) => {
            if let Drag::Xf {
                grab,
                from,
                m0,
                shape0,
            } = e.tools.drag
            {
                let (dx, dy) = (at.0 - from.0, at.1 - from.1);
                let moved = |p: (f32, f32)| (p.0 + dx, p.1 + dy);
                match (grab, shape0) {
                    (Grab::Corner(k), MoveShape::Distort(mut q)) => {
                        q[k] = moved(q[k]);
                        if geom::usable_quad(&q) {
                            xf_set_shape(e, s, MoveShape::Distort(q));
                        }
                    }
                    (Grab::Point(k), MoveShape::Warp(mut g)) => {
                        g[k] = moved(g[k]);
                        xf_set_shape(e, s, MoveShape::Warp(g));
                    }
                    (Grab::Whole, MoveShape::Distort(q)) => {
                        xf_set_shape(e, s, MoveShape::Distort(q.map(moved)));
                    }
                    (Grab::Whole, MoveShape::Warp(g)) => {
                        xf_set_shape(e, s, MoveShape::Warp(g.map(moved)));
                    }
                    _ => {
                        let m = snapped(s, grab, drag_map(s, grab, from, m0, at));
                        xf_set(e, s, m);
                    }
                }
            }
            if phase == Phase::Up {
                e.tools.drag = Drag::None;
                if let Some(before) = s.tooling.xf_down.take() {
                    xf_changed(s, before);
                }
            }
        }
        // Liquify: each move pushes the pixels by how far the pointer went (one undo step a
        // drag, as the current app's)
        (Tool::Liquify, Phase::Down) => {
            liquify_set_mode(e, s);
            if e.painter.liquify_begin() {
                e.tools.drag = Drag::Liquify {
                    last: at,
                    pressure: pen_pressure(p),
                    at: std::time::Instant::now(),
                };
                s.tooling.liquify_at = Some(at);
            }
        }
        (Tool::Liquify, Phase::Move | Phase::Up) => {
            if let Drag::Liquify { last, .. } = e.tools.drag {
                let pressure = pen_pressure(p);
                let (r, k) = (s.tooling.liquify_size, liquify_strength(s, pressure));
                if at != last {
                    e.painter
                        .liquify_push(last.0, last.1, at.0 - last.0, at.1 - last.1, r, k);
                }
                e.tools.drag = Drag::Liquify {
                    last: at,
                    pressure,
                    at: std::time::Instant::now(),
                };
                s.tooling.liquify_at = Some(at);
                if phase == Phase::Up {
                    e.painter.liquify_end();
                    e.tools.drag = Drag::None;
                    s.tooling.liquify_at = None;
                }
            }
        }
        // Gradient: a drag lays it, previewed as it goes (Shift: in 15° steps); one undo
        // step, as the current app's
        (Tool::Gradient, Phase::Down) => {
            xf_commit(e, s);
            if e.painter.adjust_begin() {
                e.tools.drag = Drag::Gradient {
                    from: at,
                    moved: false,
                };
            }
        }
        (Tool::Gradient, Phase::Move | Phase::Up) => {
            if let Drag::Gradient { from, moved } = e.tools.drag {
                let mut to = at;
                if s.tooling.shift {
                    to = snap_angle(from, to, SNAP_DEG);
                }
                let moved = moved || (to.0 - from.0).hypot(to.1 - from.1) >= 1.0;
                if moved {
                    e.painter.gradient_preview(brush::adjust::Gradient {
                        shape: s.tooling.gradient_shape,
                        from,
                        to,
                        ramp: super::gradients::tool_ramp(s),
                        dither: s.tooling.gradient_dither,
                    });
                }
                e.tools.drag = Drag::Gradient { from, moved };
                if phase == Phase::Up {
                    e.tools.drag = Drag::None;
                    if moved {
                        e.painter.adjust_commit();
                    } else {
                        e.painter.adjust_cancel();
                    }
                }
            }
        }
        // the Pen: a press on a point or handle drags it (the first point again closes the
        // path); elsewhere a new corner, its handles pulled out by dragging
        (Tool::Pen, Phase::Down) => {
            let r = 10.0 / s.view.zoom.max(1e-3);
            let (shift, alt) = (s.tooling.shift, s.tooling.alt);
            let path = &mut s.tooling.pen;
            if let Some((index, part)) = pen::hit_path(path, at, r) {
                if index == 0 && part == pen::Part::P && !path.closed && path.anchors.len() > 2 {
                    path.closed = true;
                    e.tools.drag = Drag::Pen {
                        index: 0,
                        part: pen::Part::Out,
                        broken: false,
                    };
                } else {
                    e.tools.drag = Drag::Pen {
                        index,
                        part,
                        broken: alt,
                    };
                }
                return;
            }
            if path.closed {
                *path = pen::PenPath::default();
            }
            // Shift: in 15° steps from the point before
            let p = match path.anchors.last() {
                Some(l) if shift => snap_angle(l.p, at, SNAP_DEG),
                _ => at,
            };
            path.anchors.push(pen::corner(p));
            e.tools.drag = Drag::Pen {
                index: path.anchors.len() - 1,
                part: pen::Part::Out,
                broken: false,
            };
        }
        (Tool::Pen, Phase::Move | Phase::Up) => {
            if let Drag::Pen {
                index,
                part,
                broken,
            } = e.tools.drag
            {
                let shift = s.tooling.shift;
                let path = &mut s.tooling.pen;
                // (a click: the new point stays a corner)
                let p0 = path.anchors.get(index).map(|a| a.p).unwrap_or(at);
                if part != pen::Part::Out || (at.0 - p0.0).hypot(at.1 - p0.1) >= 2.0 {
                    let to = if shift && part != pen::Part::P {
                        snap_angle(p0, at, SNAP_DEG)
                    } else {
                        at
                    };
                    pen::drag_part(path, index, part, to, broken);
                }
                if phase == Phase::Up {
                    e.tools.drag = Drag::None;
                }
            }
        }
        // Measure: a drag's length and angle (Shift: in 15° steps), kept until the next
        (Tool::Lines, _) => lines_tool::pointer(e, s, phase, at),
        (Tool::Measure, Phase::Down) => {
            s.tooling.measure = Some([at, at]);
            e.tools.drag = Drag::Measure;
        }
        (Tool::Measure, Phase::Move | Phase::Up) => {
            if matches!(e.tools.drag, Drag::Measure)
                && let Some([from, _]) = s.tooling.measure
            {
                let to = if s.tooling.shift {
                    snap_angle(from, at, SNAP_DEG)
                } else {
                    at
                };
                s.tooling.measure = Some([from, to]);
                if phase == Phase::Up {
                    e.tools.drag = Drag::None;
                }
            }
        }
        (Tool::Shape, Phase::Down) => {
            let from = snap(s, at);
            e.tools.drag = Drag::Shape {
                from,
                pressure: p.pressure,
            };
            s.tooling.shape = Some([from, from]);
        }
        (Tool::Shape, Phase::Move) => {
            if let Drag::Shape { from, .. } = e.tools.drag {
                s.tooling.shape = Some([from, shape_end(s, from, snap(s, at))]);
            }
        }
        (Tool::Shape, Phase::Up) => {
            if let Drag::Shape { from, pressure } = std::mem::take(&mut e.tools.drag) {
                let to = shape_end(s, from, snap(s, at));
                s.tooling.shape = None;
                if s.tooling.shape_layer {
                    let kind = match s.tooling.shape_kind {
                        ShapeKind::Rectangle => 0,
                        ShapeKind::Ellipse => 1,
                        ShapeKind::Line => 2,
                        ShapeKind::Polygon => super::shapes::POLYGON,
                    };
                    if (to.0 - from.0).hypot(to.1 - from.1) >= 1.0 {
                        super::shapes::make(e, s, kind, from, to);
                    }
                } else {
                    draw_shape(e, s, s.tooling.shape_kind, from, to, pressure);
                }
            }
        }
        (Tool::Text, Phase::Down) => {
            // a press on the text being typed moves it; anywhere else it's kept, and a
            // text there is opened, or a new one starts (the current app's)
            if let Some(t) = &s.tooling.text {
                let pad = 8.0 / s.view.zoom.max(1e-3);
                if text::in_box(&t.spec, t.size.0, t.size.1, at.0, at.1, pad) {
                    e.tools.drag = Drag::TextMove {
                        start: at,
                        from: (t.spec.x, t.spec.y),
                    };
                    return;
                }
                text_commit(e, s);
            }
            match text_at(e, s, at) {
                0 => text_start(e, s, at),
                id => text_open(e, s, id),
            }
        }
        (Tool::Text, Phase::Move) => {
            if let Drag::TextMove { start, from } = e.tools.drag
                && let Some(t) = &mut s.tooling.text
            {
                t.spec.x = (from.0 + at.0 - start.0).round();
                t.spec.y = (from.1 + at.1 - start.1).round();
                text_update(e, s);
            }
        }
        (_, Phase::Up) => e.tools.drag = Drag::None,
        _ => {}
    }
}

/// An action these tools carry out. Returns whether it was theirs and the picture may have
/// changed.
pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    sync(e, s);
    // (a change to the box made here, a typed size or Fit…, is one transform undo step)
    let before = s.tooling.transform;
    let done = apply_named(e, s, a);
    if let Some(b) = before {
        xf_changed(s, b);
    }
    xf_forget(s);
    done
}

/// The transform's box changed from `before` (if it did, and it's still up): one step
/// its own Undo takes back.
fn xf_changed(s: &mut State, before: XfBox) {
    // (a warp's changes aren't the box's own steps: Cancel puts the whole warp back)
    if s.tooling.warp.is_some() {
        return;
    }
    if s.tooling.transform.is_some_and(|b| b != before) {
        s.tooling.xf_past.push(before);
        s.tooling.xf_next.clear();
    }
}

/// No transform up: its own undo steps go with it.
fn xf_forget(s: &mut State) {
    if s.tooling.transform.is_none() {
        s.tooling.xf_past.clear();
        s.tooling.xf_next.clear();
        s.tooling.xf_down = None;
    }
}

/// Undo (or Redo, `back` false) while transforming: the box as it was before its last
/// change (or again after it). Whether there was one: with none, Undo goes on to the
/// painter (which puts the transform away).
pub fn xf_step(e: &mut Engine, s: &mut State, back: bool) -> bool {
    // a warp under way: Undo puts the whole warp back (Redo has nothing to do)
    if s.tooling.warp.is_some() {
        if back && matches!(e.tools.drag, Drag::None) {
            xf_cancel(e, s);
        }
        return true;
    }
    let Some(now) = s.tooling.transform else {
        return false;
    };
    if !matches!(e.tools.drag, Drag::None) {
        return true;
    }
    let to = if back {
        s.tooling.xf_past.pop()
    } else {
        s.tooling.xf_next.pop()
    };
    let Some(b) = to else {
        return false;
    };
    if back {
        s.tooling.xf_next.push(now);
    } else {
        s.tooling.xf_past.push(now);
    }
    match b.shape {
        MoveShape::Plain => {
            xf_set_shape(e, s, MoveShape::Plain);
            xf_set(e, s, b.m);
        }
        shape => {
            xf_set(e, s, b.m);
            xf_set_shape(e, s, shape);
        }
    }
    if let Some(x) = &mut s.tooling.transform {
        *x = b;
    }
    true
}

fn apply_named(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    let Action::Other(name) = a else {
        return false;
    };
    // (the interface's own, asked for after it had looked this pass: it opens in the next)
    if overlay::opens_settings(name) {
        s.tooling.memo.settings_late = Some(name.clone());
        return true;
    }
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    match name.as_str() {
        "Select all" => {
            xf_commit(e, s);
            e.painter.select_all();
            refresh_selection(e, s);
        }
        "Deselect" => {
            xf_commit(e, s);
            e.painter.deselect();
            refresh_selection(e, s);
        }
        RESELECT => {
            xf_commit(e, s);
            if e.painter.reselect() {
                refresh_selection(e, s);
            }
        }
        // the selection kept with the project, or a kept one made the selection again
        n if n == super::saved_sel::SAVE => {
            xf_commit(e, s);
            super::saved_sel::save(e, s);
        }
        n if n.starts_with(super::saved_sel::LOAD) => {
            xf_commit(e, s);
            if super::saved_sel::load(e, s, &n[super::saved_sel::LOAD.len()..]) {
                refresh_selection(e, s);
            }
        }
        n if n == super::saved_sel::FORGET => {
            s.selections.clear();
            s.project.unsaved = true;
        }
        "Invert selection" => {
            xf_commit(e, s);
            e.painter.invert_selection();
            refresh_selection(e, s);
        }
        // the selection's edge softened, or the selection bigger or smaller all round (by
        // the settings' amounts)
        "Feather selection" => {
            xf_commit(e, s);
            if e.painter.feather_selection(s.tooling.feather_px) {
                refresh_selection(e, s);
            }
        }
        "Grow selection" | "Shrink selection" => {
            xf_commit(e, s);
            let px = s.tooling.grow_px.round() as i32;
            e.painter
                .grow_selection(if name == "Grow selection" { px } else { -px });
            refresh_selection(e, s);
        }
        // what's on the active layer (or on layer n of the sheet, from Layers' Ctrl+click)
        n if n == "Select layer contents" || n.starts_with("Select layer contents: ") => {
            xf_commit(e, s);
            let id = n
                .strip_prefix("Select layer contents: ")
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| s.sheet.tracks.get(i))
                .map_or(e.painter.active_layer(), |t| t.layer);
            if e.painter.select_layer(id, op(s)) {
                refresh_selection(e, s);
            }
        }
        // the colour wherever it is (the wand's tolerance and layers)
        "Select colour" => {
            xf_commit(e, s);
            let (tol, all) = (s.tooling.wand_tolerance, s.tooling.wand_all_layers);
            if e.painter.select_colour(rgb(s), tol, all, op(s)) {
                refresh_selection(e, s);
            }
        }
        // the point-by-point lasso closed (Enter)
        "Lasso: close" => lasso_close(e, s),
        "Set up colour layers" => colour::setup_colour(e, s),
        super::line_colour::OP => {
            xf_commit(e, s);
            text_commit(e, s);
            super::line_colour::run(e, s);
        }
        n if (n.starts_with("Steady preset")
            || n.starts_with(super::brushes::steady::HANDS_OP))
            && super::brushes::steady::act(s, n) => {}
        "Fill all regions" => {
            xf_commit(e, s);
            colour::fill_all(e, s);
        }
        n if n == colour::COLOUR_CUT => {
            xf_commit(e, s);
            colour::colour_cut(e, s);
        }
        "Add shadow layer" => colour::add_shade(e, s, false),
        "Add highlight layer" => colour::add_shade(e, s, true),
        "Lip-sync: start" => super::lipsync::start(e, s),
        "Film: cancel" => super::film::cancel(e),
        "Film: close" => {
            super::film::cancel(e);
            s.film = None;
        }
        "Lip-sync: cancel" => super::lipsync::cancel(e, s),
        "Lip-sync: close" => {
            super::lipsync::cancel(e, s);
            s.lipsync = None;
        }
        super::beats::PLACE => super::beats::place(e, s),
        super::beats::REMOVE => super::beats::remove(s),
        super::beats::CLOSE => {
            super::beats::cancel(e);
            s.beats = None;
        }
        n if n.starts_with(super::beats::OPEN) => {
            if let Ok(i) = n[super::beats::OPEN.len()..].parse::<usize>() {
                super::beats::open(e, s, i);
            }
        }
        n if n.starts_with("Lip-sync: open ") => {
            if let Ok(i) = n["Lip-sync: open ".len()..].parse::<usize>() {
                super::lipsync::open(e, s, i);
            }
        }
        // ink over the rough (and put it back)
        n @ (super::ink_over::OP | super::ink_over::OFF_OP) => {
            text_commit(e, s);
            super::ink_over::act(e, s, n);
        }
        // a new vector layer above the active one, made the active one (one undo step)
        "Layer: new vector layer" => {
            text_commit(e, s);
            let n = e.painter.layers().len() + 1;
            let id = e.painter.add_line_layer(&format!("Vector layer {n}"));
            if id != 0 {
                colour::activate(e, s, id);
            }
        }
        // a new layer above the active one with a screentone on, the Screentone window open
        crate::shell::tone_ui::NEW_OP => {
            text_commit(e, s);
            let n = e.painter.layers().len() + 1;
            let name = format!("Screentone {n}");
            let id = e.painter.add_layer(&name);
            if id != 0 {
                colour::activate(e, s, id);
                s.dialogs.style.show_tone(id, &name);
                s.dialogs.style.made = true;
            }
        }
        // the active layer's screentone set (its settings' text, `brush::tone::Tone::spec`)
        // or taken off ("off"), one undo step
        n if n.starts_with(crate::shell::tone_ui::SET) => {
            let spec = &n[crate::shell::tone_ui::SET.len()..];
            let id = e.painter.active_layer();
            if let Some(before) = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.props.clone())
            {
                let tone = if spec.trim() == "off" {
                    None
                } else {
                    brush::tone::Tone::parse(spec)
                };
                if tone.is_some() || spec.trim() == "off" {
                    let mut p = before.clone();
                    p.style.tone = tone;
                    if p != before {
                        e.painter.set_layer_props(id, p, false);
                        e.painter.commit_layer_props(id, before);
                        super::frames::sync(e, s);
                    }
                }
            }
        }
        // speed or focus lines: the active layer's set, or a new layer with them
        n if n.starts_with(super::fill::LINES_OP) => {
            text_commit(e, s);
            super::fill::act(e, s, &n[super::fill::LINES_OP.len()..]);
        }
        "Rasterize: no" => s.tooling.rasterize_ask = None,
        "Rasterize: yes" => {
            if let Some(id) = s.tooling.rasterize_ask.take() {
                text_commit(e, s);
                if !e.painter.rasterize_text(id) {
                    e.painter.rasterize_lines(id);
                }
                super::frames::sync(e, s);
            }
        }
        // the active layer keeps its pixels as they are now, so transforms of all of it are
        // drawn from them (not blurred again each time); a smart layer is static (one
        // drawing all cut long), so an animated layer can't be one
        // a layer above the active one showing its pixels as they are now, following each
        // change; static (one drawing all cut long), so its source must hold one drawing
        "Layer: live copy" => {
            text_commit(e, s);
            xf_commit(e, s);
            let i = s.active_layer;
            let drawings = s.sheet.tracks.get(i).map_or(0, |t| t.drawings().len());
            if drawings > 1 {
                s.project.note = "A live copy follows one drawing: this layer has several.".into();
            } else {
                let id = e.painter.add_live_copy(e.painter.active_layer());
                if id == 0 {
                    s.project.note = "This layer can't have a live copy.".into();
                } else {
                    colour::activate(e, s, id);
                    super::frames::adopt(e, s, id);
                }
            }
        }
        "Layer: make smart" => {
            text_commit(e, s);
            xf_commit(e, s);
            let i = s.active_layer;
            let drawings = s.sheet.tracks.get(i).map_or(0, |t| t.drawings().len());
            if drawings > 1 {
                s.project.note = "A smart layer holds one drawing: this layer has several.".into();
            } else if e.painter.make_smart(e.painter.active_layer()) {
                if let Some(l) = s.layers.get_mut(i) {
                    l.kind = 'S';
                }
                super::frames::sync(e, s);
                super::frames::history::record(e, s, true);
                s.project.note = "Smart layer: transforms of all of it stay sharp.".into();
            } else {
                s.project.note = "This layer can't be made a smart layer.".into();
            }
        }
        // the active text or vector layer becomes plain pixels (one undo step)
        "Layer: to pixels" => {
            text_commit(e, s);
            let id = e.painter.active_layer();
            if !e.painter.rasterize_text(id)
                && !e.painter.rasterize_fill(id)
                && !e.painter.rasterize_smart(id)
                && !e.painter.unlink_copy(id)
                && !e.painter.unlink_picture(id)
                && !e.painter.rasterize_shape(id)
            {
                e.painter.rasterize_lines(id);
            }
            s.tooling.line_sel = None;
            super::frames::sync(e, s);
        }
        n if n.starts_with("Comps: ") => {
            crate::shell::engine::comps::act(e, s, n);
        }
        n if n.starts_with("Lines: ") => {
            lines_tool::apply(e, s, n);
        }
        n if n.starts_with("Colour drop: ") => {
            colour::drop_action(e, s, n);
        }
        "Lasso: back" => {
            let t = &mut s.tooling;
            geom::lasso_back(&mut t.lasso, &mut t.lasso_corner);
            if t.lasso.len() <= 1 && t.lasso_corner.first() != Some(&true) {
                t.lasso.clear();
            }
            if t.lasso.is_empty() {
                t.poly = false;
                t.lasso_corner.clear();
            }
        }
        // the Pen's path drawn with the brush (one stroke, one undo step), filled with the
        // colour, a point taken back, or let go
        "Pen: stroke" => {
            let path = s.tooling.pen.clone();
            if path.anchors.len() < 2 {
                return true;
            }
            let pts = pen::sample_path(&path, 2.0);
            let n = pts.len();
            let samples: Vec<(f32, f32, f32)> = pts
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    (
                        p.0,
                        p.1,
                        pen::pressure_at(i, n, s.tooling.pen_taper, path.closed),
                    )
                })
                .collect();
            e.path_stroke(s, &samples);
            s.tooling.pen = pen::PenPath::default();
        }
        "Pen: fill" => {
            let path = s.tooling.pen.clone();
            if path.anchors.len() < 3 {
                return true;
            }
            let pts = pen::sample_path(
                &pen::PenPath {
                    closed: true,
                    ..path
                },
                1.5,
            );
            let (mask, any) = geom::fill_polygon(&pts, w, h);
            if any {
                e.painter.fill_mask(&mask, rgb(s), opacity(s));
            }
            s.tooling.pen = pen::PenPath::default();
        }
        // wrap-around on or off: a seamless tile (the canvas shows 3 × 3)
        WRAP => {
            s.tooling.guides.wrap = !s.tooling.guides.wrap;
            painter_symmetry(e, s);
            s.project.unsaved = true;
            s.project.note = if s.tooling.guides.wrap {
                "Wrap-around: paint off one edge comes in at the other.".into()
            } else {
                String::new()
            };
        }
        // the path (closed) made the selection, combined by the selection mode
        "Pen: select" => {
            let path = s.tooling.pen.clone();
            if path.anchors.len() < 3 {
                return true;
            }
            let pts = pen::sample_path(
                &pen::PenPath {
                    closed: true,
                    ..path
                },
                1.0,
            );
            let op = s.tooling.select_mode;
            select_polygon(e, s, &pts, op);
            s.tooling.pen = pen::PenPath::default();
        }
        n if n.starts_with("Guides: ") && super::guide_sets::act(e, s, n) => {}
        n if n.starts_with("Artboards: ") && super::artboards::act(e, s, n) => {}
        n if n.starts_with("Mannequin: ") && super::mannequin::act(e, s, n) => {}
        n if n.starts_with("3D: ") && super::paint3d::act(e, s, n) => {}
        "Pen: back" => {
            let path = &mut s.tooling.pen;
            if path.closed {
                path.closed = false;
            } else {
                path.anchors.pop();
            }
        }
        "Pen: clear" => s.tooling.pen = pen::PenPath::default(),
        // the path kept editable as a shape layer (closed: filled; open: outlined)
        "Pen: shape" => {
            let path = std::mem::take(&mut s.tooling.pen);
            if super::shapes::make_path(e, s, &path) == 0 {
                s.tooling.pen = path;
            }
        }
        // strokes picked with Vector select: copied (cut) as strokes
        "Copy" | "Cut" if s.tooling.line_sel.is_some() => {
            lines_tool::apply(
                e,
                s,
                if name == "Copy" {
                    "Lines: copy"
                } else {
                    "Lines: cut"
                },
            );
        }
        // strokes copied, on a vector layer with Vector select: pasted as strokes
        "Paste"
            if s.tool == Tool::Lines
                && !e.tools.lines.copied.is_empty()
                && lines_tool::is_line_layer(e, e.painter.active_layer()) =>
        {
            lines_tool::apply(e, s, "Lines: paste");
        }
        "Copy" => {
            xf_commit(e, s);
            copy(e, s);
        }
        COPY_CANVAS => {
            xf_commit(e, s);
            copy_canvas(e, s);
        }
        "Cut" => {
            xf_commit(e, s);
            if copy(e, s) {
                e.painter.erase_mask(&vec![255; w * h]);
            }
        }
        "Clear" => {
            xf_commit(e, s);
            e.painter.erase_mask(&vec![255; w * h]);
        }
        // Paste: a new layer ("Pasted"), the copy floating on it where it was copied from,
        // ready to move (the current app's `pasteCopied`); Paste in place puts it straight
        // into the active layer
        "Paste" => {
            if e.tools.clip.is_some() {
                xf_commit(e, s);
                text_commit(e, s);
                new_named_layer(e, s, "Pasted");
                if paste_floating(e, s) {
                    s.tool = Tool::Transform;
                    s.tooling.memo.transform_asked = true;
                    put_down_for_others(e, s);
                }
            }
        }
        // Ctrl+J: what's selected (or the whole layer) copied to a new layer, ready to move
        "Copy to a new layer" => {
            xf_commit(e, s);
            if copy(e, s) {
                s.tooling.has_clip = true;
                new_named_layer(e, s, "Pasted");
                if paste_floating(e, s) {
                    s.tool = Tool::Transform;
                    s.tooling.memo.transform_asked = true;
                    put_down_for_others(e, s);
                }
            }
        }
        "Paste in place" => {
            paste(e, s);
        }
        "Fill selection" => {
            xf_commit(e, s);
            e.painter.fill_selection(rgb(s), opacity(s));
        }
        "Flip horizontally" | "Flip vertically" => flip(e, s, name == "Flip horizontally"),
        "Transform" => {
            s.tool = Tool::Transform;
            xf_show(e, s);
        }
        "Transform: commit" => xf_commit(e, s),
        // a quarter turn about the middle (the current app's Turn 90°)
        "Transform: turn 90" => {
            if !xf_begin(e, s) {
                return true;
            }
            let Some(b) = s.tooling.transform else {
                return true;
            };
            let turn = |c: (f32, f32), p: (f32, f32)| (c.0 - (p.1 - c.1), c.1 + (p.0 - c.0));
            match b.shape {
                // (a warp under way isn't turned: Done first)
                MoveShape::Grid(_) => {}
                MoveShape::Plain => {
                    let c = b.point(0, 0);
                    let m = geom::compose(
                        geom::rotate_about(c.0, c.1, std::f32::consts::FRAC_PI_2),
                        b.m,
                    );
                    xf_set(e, s, m);
                }
                MoveShape::Distort(q) => {
                    let c = (
                        q.iter().map(|p| p.0).sum::<f32>() / 4.0,
                        q.iter().map(|p| p.1).sum::<f32>() / 4.0,
                    );
                    xf_set_shape(e, s, MoveShape::Distort(q.map(|p| turn(c, p))));
                }
                MoveShape::Warp(g) => {
                    let c = (
                        g.iter().map(|p| p.0).sum::<f32>() / 16.0,
                        g.iter().map(|p| p.1).sum::<f32>() / 16.0,
                    );
                    xf_set_shape(e, s, MoveShape::Warp(g.map(|p| turn(c, p))));
                }
            }
        }
        // back to where it was lifted, as it was (the current app's Reset)
        // the box fitted to the canvas (upright, as big as fits, in the middle)
        XF_FIT => {
            if xf_begin(e, s)
                && let Some(b) = s.tooling.transform
            {
                let [x0, y0, x1, y1] = b.rect;
                let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
                let (cw, ch) = (e.painter.width() as f32, e.painter.height() as f32);
                let k = (cw / bw).min(ch / bh);
                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                xf_set(e, s, [k, 0.0, 0.0, k, cw / 2.0 - k * cx, ch / 2.0 - k * cy]);
            }
        }
        // a typed size ("W H", px) or angle (degrees): the rest as it is
        n if n.starts_with(XF_SIZE) || n.starts_with(XF_ANGLE) => {
            if xf_begin(e, s)
                && let Some(b) = s.tooling.transform
            {
                let (sx, sy, ang) = decompose(b.m);
                let [x0, y0, x1, y1] = b.rect;
                let (rw, rh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
                let (mut kx, mut ky, mut a) = (sx, sy, ang);
                if let Some(rest) = n.strip_prefix(XF_SIZE) {
                    let v: Vec<f32> = rest
                        .split_whitespace()
                        .filter_map(|x| x.parse().ok())
                        .collect();
                    if let [w, h] = v[..]
                        && w > 0.0
                        && h > 0.0
                    {
                        (kx, ky) = (w / rw * sx.signum(), h / rh * sy.signum());
                    }
                } else if let Ok(d) = n[XF_ANGLE.len()..]
                    .trim()
                    .trim_end_matches('°')
                    .parse::<f32>()
                {
                    a = d.to_radians();
                }
                let c = b.point(0, 0);
                let (rcx, rcy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let m = geom::compose(
                    geom::translate(c.0, c.1),
                    geom::compose(
                        geom::rotate_about(0.0, 0.0, a),
                        geom::compose(
                            geom::scale_about(0.0, 0.0, kx, ky),
                            geom::translate(-rcx, -rcy),
                        ),
                    ),
                );
                xf_set(e, s, m);
            }
        }
        XF_SHARP => s.tooling.xf_nearest = !s.tooling.xf_nearest,
        warps::MESH
        | warps::PUPPET
        | warps::PERSPECTIVE
        | warps::CHANGED
        | warps::REMOVE_PIN
        | warps::PULL
        | warps::LAY_OUT => {
            warps::apply(e, s, name);
        }
        // (a warp: back to its start)
        "Transform: reset" if s.tooling.warp.is_some() => warps::reset(e, s),
        "Transform: reset" => {
            if s.tooling.transform.is_some() {
                xf_set(e, s, geom::IDENTITY);
                xf_set_shape(e, s, MoveShape::Plain);
            }
        }
        // its corners on their own, or a 4×4 grid bending it (each from how it's placed now)
        "Transform: distort" | "Transform: warp" => {
            // (a mesh, puppet or perspective warp under way: kept first)
            if s.tooling.warp.is_some() {
                xf_commit(e, s);
            }
            if !xf_begin(e, s) {
                return true;
            }
            let Some(b) = s.tooling.transform else {
                return true;
            };
            let corners = match b.shape {
                MoveShape::Plain | MoveShape::Grid(_) => b.corners(),
                MoveShape::Distort(q) => q,
                MoveShape::Warp(g) => [g[0], g[3], g[15], g[12]],
            };
            let shape = if name == "Transform: distort" {
                MoveShape::Distort(corners)
            } else {
                match b.shape {
                    MoveShape::Warp(g) => MoveShape::Warp(g),
                    _ => {
                        // an even grid over the (distorted) box
                        let h = geom::box_to_quad(b.rect, corners);
                        let mut g = geom::even_grid(b.rect, geom::IDENTITY);
                        for p in &mut g {
                            *p = geom::h_apply(h, p.0, p.1).unwrap_or(*p);
                        }
                        MoveShape::Warp(g)
                    }
                }
            };
            xf_set_shape(e, s, shape);
        }
        "Transform: cancel" => xf_cancel(e, s),
        "Grid" => s.tooling.guides.grid.on = !s.tooling.guides.grid.on,
        // the guides put back in the middle (which are on kept)
        "Guides: centre" => {
            let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
            s.tooling.guides = guides::centred(&s.tooling.guides, w, h);
        }
        // the perspective guides set from the picture's straight edges (S15-T15)
        "Guides: find perspective" => find_perspective(e, s),
        "Snap to guides" => s.tooling.snap = !s.tooling.snap,
        // the break reminder shown now (S15-T18: the help's preview, and checks)
        "Break reminder" => s.breaks.showing = true,
        // words done as if heard by voice commands (the help's preview, and checks)
        n if n.starts_with(crate::shell::voice_ui::SAY) => {
            crate::shell::voice_ui::apply(s, n);
        }
        "Record timelapse" => s.tooling.timelapse = !s.tooling.timelapse,
        // the drawing being made, picture by picture
        "Watch the timelapse…" => {
            s.player = Some(crate::shell::player_ui::PlayerUi::new(e.timelapse.len()));
        }
        "Symmetry" => set_symmetry(e, s, s.tooling.symmetry().next()),
        // the canvas menu's choice: a kind ("Symmetry: vertical"), radial with its copies
        n if n.starts_with("Symmetry: ") => {
            let c = &n["Symmetry: ".len()..];
            if let Some(k) = c.strip_prefix("radial ") {
                if let Ok(k) = k.trim().parse::<f32>() {
                    s.tooling.guides.symmetry.n = k.clamp(2.0, guides::MOST_PARTS);
                }
                set_symmetry(e, s, Sym::Radial);
            } else if let Some(k) = c.strip_prefix("kaleidoscope ") {
                // (radial, its parts mirrored in between)
                if let Ok(k) = k.trim().parse::<f32>() {
                    s.tooling.guides.symmetry.n = k.clamp(2.0, guides::MOST_PARTS);
                }
                s.tooling.guides.symmetry.mirror = true;
                set_symmetry(e, s, Sym::Radial);
            } else if let Some(d) = c.strip_prefix("axis ") {
                // (the axis turned, degrees)
                if let Ok(d) = d.trim().parse::<f32>() {
                    s.tooling.guides.symmetry.angle = (d + 180.0).rem_euclid(360.0) - 180.0;
                }
            } else if let Some(x) = Sym::ALL.iter().find(|x| x.name().eq_ignore_ascii_case(c)) {
                set_symmetry(e, s, *x);
            }
        }
        // the grid's unit ("Grid unit: mm"), its size in it ("Grid size: 10 mm"), on or off
        n if n.starts_with("Grid unit: ") => {
            let u = n["Grid unit: ".len()..].trim();
            if guides::GRID_UNITS.iter().any(|x| x.0 == u) {
                s.tooling.guides.grid.unit = u.into();
            }
        }
        n if n.starts_with("Grid size: ") => {
            let rest = n["Grid size: ".len()..].trim();
            let (v, unit) = rest.split_once(' ').unwrap_or((rest, "px"));
            if let Ok(v) = v.parse::<f32>()
                && guides::GRID_UNITS.iter().any(|x| x.0 == unit)
            {
                s.tooling.guides.grid.unit = unit.into();
                s.tooling.guides.grid.size = guides::to_px(v, unit, s.dpi() as f32).max(8.0);
                s.tooling.guides.grid.on = true;
            }
        }
        "Shape: next" => s.tooling.shape_kind = s.tooling.shape_kind.next(),
        "Shape: layer" => s.tooling.shape_layer = !s.tooling.shape_layer,
        // a polygon's sides, one more or fewer
        "Shape: more sides" => s.tooling.shape_sides = (s.tooling.shape_sides + 1).min(64),
        "Shape: fewer sides" => {
            s.tooling.shape_sides = s.tooling.shape_sides.saturating_sub(1).max(3)
        }
        "Text: changed" => text_update(e, s),
        // a change from what's typed next on, or for all of it; a size (a demo's, a key's)
        "Text: from here on" => s.tooling.text_from_here = true,
        "Text: whole text" => s.tooling.text_from_here = false,
        n if n.starts_with("Text: size ") => {
            if let Ok(v) = n["Text: size ".len()..].trim().parse::<f32>() {
                let v = v.clamp(text::SIZE_MIN, text::SIZE_MAX);
                let here = s.tooling.text_from_here;
                match &mut s.tooling.text {
                    Some(t) if here && !t.text.is_empty() => {
                        t.spec.text = t.text.clone();
                        t.spec.style_from_end(|r| r.size = Some(v));
                        crate::shell::tour::did(s, "text:run");
                    }
                    Some(t) => t.spec.size = v,
                    None => s.tooling.text_style.size = v,
                }
                text_update(e, s);
            }
        }
        // manga's vertical text, on or off (S19-T17)
        v @ ("Text: vertical on" | "Text: vertical off") => {
            let on = v.ends_with("on");
            match &mut s.tooling.text {
                Some(t) => t.spec.vertical = on,
                None => s.tooling.text_style.vertical = on,
            }
            text_update(e, s);
        }
        // warped into an arc, or stood on a shape's outline (#403)
        n if n.starts_with(text::ARC) => {
            if let Ok(v) = n[text::ARC.len()..].trim().parse::<f32>() {
                let v = v.clamp(-text::ARC_MAX, text::ARC_MAX);
                match &mut s.tooling.text {
                    Some(t) => t.spec.arc = v,
                    None => s.tooling.text_style.arc = v,
                }
                crate::shell::tour::did(s, "text:warped");
                text_update(e, s);
            }
        }
        // text styles (#403): the look saved, given to the text, forgotten
        v @ (text::SAVE_CHARACTER | text::SAVE_PARAGRAPH) => {
            let paragraph = v == text::SAVE_PARAGRAPH;
            let spec = match &s.tooling.text {
                Some(t) => text::TextSpec {
                    text: t.text.clone(),
                    ..t.spec.clone()
                },
                None => s.tooling.text_style.clone(),
            };
            if s.settings.text_styles.len() >= text::STYLES_MAX {
                s.project.note = format!(
                    "There are {} text styles: forget one first.",
                    text::STYLES_MAX
                );
            } else {
                let saved = text::SavedStyle::of(&spec, paragraph, &s.settings.text_styles);
                s.project.note = format!("Saved the style “{}”", saved.name);
                s.settings.text_styles.push(saved);
                crate::shell::tour::did(s, "text:style-saved");
            }
        }
        n if n.starts_with(text::USE_STYLE) => {
            if let Some(st) = n[text::USE_STYLE.len()..]
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|i| s.settings.text_styles.get(i).cloned())
            {
                let here = s.tooling.text_from_here;
                match &mut s.tooling.text {
                    Some(t) if here && !st.paragraph && !t.text.is_empty() => {
                        t.spec.text = t.text.clone();
                        st.apply_from_end(&mut t.spec);
                    }
                    Some(t) => st.apply_whole(&mut t.spec),
                    None => st.apply_whole(&mut s.tooling.text_style),
                }
                crate::shell::tour::did(s, "text:style");
                text_update(e, s);
            }
        }
        n if n.starts_with(text::FORGET_STYLE) => {
            if let Ok(i) = n[text::FORGET_STYLE.len()..].trim().parse::<usize>()
                && i < s.settings.text_styles.len()
            {
                s.settings.text_styles.remove(i);
            }
        }
        // the flag's wave and the bulge (#403)
        n if n.starts_with(text::FLAG) || n.starts_with(text::BULGE) => {
            let flag = n.starts_with(text::FLAG);
            let rest = &n[if flag {
                text::FLAG.len()
            } else {
                text::BULGE.len()
            }..];
            if let Ok(v) = rest.trim().parse::<f32>() {
                let v = v.clamp(-text::WARP_MAX, text::WARP_MAX);
                let st = match &mut s.tooling.text {
                    Some(t) => &mut t.spec,
                    None => &mut s.tooling.text_style,
                };
                if flag {
                    st.flag = v;
                } else {
                    st.bulge = v;
                }
                crate::shell::tour::did(s, "text:warp");
                text_update(e, s);
            }
        }
        n if n == text::ALONG => {
            // the topmost shape layer that shows: its outline, the letters' line
            let line = e
                .painter
                .layers()
                .iter()
                .rev()
                .filter(|l| l.props.visible)
                .find_map(|l| super::shapes::ShapeSpec::parse(&l.props.shape))
                .map(|sh| sh.baseline());
            match (line, &mut s.tooling.text) {
                (Some(line), Some(t)) if line.len() >= 2 => {
                    t.spec.path = line
                        .into_iter()
                        .take(text::PATH_POINTS_MAX)
                        .map(|p| [p.0, p.1])
                        .collect();
                    t.spec.vertical = false;
                    crate::shell::tour::did(s, "text:warped");
                    text_update(e, s);
                }
                (Some(_), None) => {
                    s.project.note = "Click on the canvas with the Text tool first, then Along a shape.".into()
                }
                _ => {
                    s.project.note =
                        "Draw a shape layer first (Shape tool, Shape layer on): the text follows its outline.".into()
                }
            }
        }
        "Text: commit" => text_commit(e, s),
        "Text: cancel" => text_cancel(e, s),
        // Escape: what's in progress stops; else the selection goes
        // the selection painted as red (Q again keeps it; Escape leaves it as it was)
        n if n == overlay::QUICK_MASK => {
            quick_mask(e, s);
        }
        // a colour being picked: the pick's let go, the colour as it was
        "Escape" if s.tooling.loupe.is_some() => {
            s.tooling.loupe = None;
            e.tools.drag = Drag::None;
        }
        "Escape" if e.painter.quick_mask_layer() != 0 => {
            quick_mask_end(e, s, false);
        }
        "Escape" => {
            if s.tooling.transform.is_some() {
                xf_cancel(e, s);
            } else if s.tooling.text.is_some() {
                text_cancel(e, s);
            } else {
                e.tools.drag = Drag::None;
                s.tooling.marquee = None;
                s.tooling.lasso.clear();
                // (a lasso being clicked point by point: only it goes)
                if std::mem::take(&mut s.tooling.poly) {
                    return true;
                }
                s.tooling.shape = None;
                e.painter.deselect();
                refresh_selection(e, s);
            }
        }
        other => {
            let Some(sym) = other
                .strip_prefix("Symmetry: ")
                .and_then(|n| Sym::ALL.into_iter().find(|s| s.name() == n))
            else {
                return false;
            };
            set_symmetry(e, s, sym);
        }
    }
    true
}

// ---- brush settings ----

/// A mapping's value at `x` (its points, piecewise straight, held flat past the ends).
fn mapping_at(points: &[(f32, f32)], x: f32) -> f32 {
    match points {
        [] => 0.0,
        [p] => p.1,
        _ => {
            if x <= points[0].0 {
                return points[0].1;
            }
            for w in points.windows(2) {
                let (a, b) = (w[0], w[1]);
                if x <= b.0 {
                    let t = if b.0 > a.0 {
                        (x - a.0) / (b.0 - a.0)
                    } else {
                        1.0
                    };
                    return a.1 + (b.1 - a.1) * t;
                }
            }
            points[points.len() - 1].1
        }
    }
}

/// Makes the pen's pressure stop changing `setting`: its pressure mappings become their
/// value at full pressure.
fn drop_pressure(b: &mut hokusai::Brush, setting: BrushSetting) {
    let v = b.get_mut(setting);
    let mut add = 0.0;
    v.inputs.retain(|m| {
        if m.input == BrushInput::Pressure {
            add += mapping_at(&m.points, 1.0);
            false
        } else {
            true
        }
    });
    v.base_value += add;
}

/// What the pen's pressure changes, put into brush `b` for the current tool (the size and
/// opacity toggles: off, the brush ignores the pressure there). [`Engine::brush`] calls it
/// on the brush it sets up.
pub fn tune_brush(b: &mut hokusai::Brush, s: &State) {
    if !s.tools.pressure_size.contains(&s.tool) {
        drop_pressure(b, BrushSetting::Radius);
    }
    if !s.tools.pressure_opacity.contains(&s.tool) {
        drop_pressure(b, BrushSetting::Opaque);
        drop_pressure(b, BrushSetting::OpaqueMultiply);
    }
}

/// The size the brush paints at: as picked, no bigger than Settings' largest (the current
/// app's `paintSize`).
pub fn paint_scale(s: &State) -> f32 {
    let k = s.brush_scale.clamp(
        super::brushes::SIZE_MIN,
        s.settings.max_brush_size.max(super::brushes::SIZE_MIN),
    );
    // (Settings' brush follows zoom: the same size on screen, as at the fitting zoom)
    if s.settings.brush_follows_zoom && s.view.zoom > 0.0 && s.view.fit > 0.0 {
        k * s.view.fit / s.view.zoom
    } else {
        k
    }
}

// ---- fill and eyedropper ----

pub(super) fn fill_at(e: &mut Engine, s: &State, at: (f32, f32)) -> bool {
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    if at.0 < 0.0 || at.1 < 0.0 || at.0 >= w || at.1 >= h {
        return false;
    }
    // gaps closed as Settings say (small, medium, large or your own); "fill under the
    // lines" tucks the paint 2 px under them
    let gap = if s.panel.close_gaps {
        s.settings.fill_gap_engine()
    } else {
        0
    };
    let grow = if s.panel.fill_under { 2 } else { 0 };
    let t = &s.tooling;
    // (a reference layer that's gone stops counting)
    let mut reference: Vec<u32> = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == t.fill_ref)
        .then_some(t.fill_ref)
        .into_iter()
        .collect();
    // on a shade layer, the tone lines above the reference stop it too (the current app's
    // `fillAlso`)
    if let Some(&r) = reference.first() {
        let active = e.painter.active_layer();
        reference.extend(colour::tone_layers(e, s, active, r));
    }
    e.painter.fill_from(
        at.0 as u32,
        at.1 as u32,
        rgb(s),
        opacity(s),
        t.fill_tolerance,
        t.fill_all_layers,
        grow,
        gap,
        &reference,
    )
}

/// The magic wand's lines with "Lines from reference" on: the Fill's Lines from layer (or
/// else the reference layer) and, on a shade layer, its tone lines. None: off, or no
/// reference (then it's the usual wand, and the note says why).
fn wand_lines(e: &Engine, s: &mut State) -> Option<Vec<u32>> {
    if !s.tooling.wand_lines_ref {
        return None;
    }
    let there = |id: u32| id != 0 && e.painter.layers().iter().any(|l| l.id == id);
    let r = [s.tooling.fill_ref, s.tooling.paint_inside]
        .into_iter()
        .find(|&r| there(r));
    let Some(r) = r else {
        s.project.note = "Lines from reference needs a reference: right-click your vector layer › Reference, or pick it in the Fill's Lines from.".into();
        return None;
    };
    let mut refs = vec![r];
    refs.extend(colour::tone_layers(e, s, e.painter.active_layer(), r));
    Some(refs)
}

/// A pick begun as Alt+click's (#1162: the pen held still on the canvas): the loupe under
/// `at`, on with the pen's moves ([`alt_pick`]), the colour kept on lift.
pub(crate) fn start_pick(e: &mut Engine, s: &mut State, at: (f32, f32)) {
    e.tools.drag = Drag::Pick;
    pick(e, s, at);
}

/// The colour under `at` (document px) picked (as Alt+click: a finger held still, checks).
pub(crate) fn pick_at(e: &mut Engine, s: &mut State, at: (f32, f32)) {
    pick(e, s, at);
    pick_done(s);
}

/// The loupe shown while a colour is picked: the colour under the pointer (`new`), the one
/// painted with until the pick ends (`old`), and the pixels round it ([`LOUPE_CELLS`] a
/// side, row by row) to magnify.
#[derive(Debug, Clone, PartialEq)]
pub struct Loupe {
    pub new: [f32; 4],
    pub old: [f32; 4],
    pub cells: Vec<[u8; 3]>,
}

/// The loupe's magnified pixels, a side (odd: the one picked in the middle).
pub const LOUPE_CELLS: usize = 11;

/// A pick goes on: the loupe shows the colour under `at` (the colour is set when it ends:
/// [`pick_done`]).
fn pick(e: &mut Engine, s: &mut State, at: (f32, f32)) {
    let Some((new, cells)) = sample(e, at) else {
        return;
    };
    let old = s.tooling.loupe.as_ref().map_or(s.colour, |l| l.old);
    s.tooling.loupe = Some(Loupe { new, old, cells });
}

/// The pick ends (the pen lifted): the colour the loupe shows is the one painted with.
fn pick_done(s: &mut State) {
    if let Some(l) = s.tooling.loupe.take() {
        s.colour = l.new;
        s.colour_name = "Picked".into();
    }
}

/// The colour under `at` and the pixels round it (white off the canvas).
fn sample(e: &mut Engine, at: (f32, f32)) -> Option<([f32; 4], Vec<[u8; 3]>)> {
    let n = LOUPE_CELLS as i64;
    let (x, y) = (at.0.floor() as i64, at.1.floor() as i64);
    let around = |get: &dyn Fn(i64, i64) -> [u8; 3]| -> Vec<[u8; 3]> {
        let mut v = Vec::with_capacity((n * n) as usize);
        for dy in -n / 2..=n / 2 {
            for dx in -n / 2..=n / 2 {
                v.push(get(x + dx, y + dy));
            }
        }
        v
    };
    let colour = |px: [u8; 3]| {
        [
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
            1.0,
        ]
    };
    // a sketchbook: the colour as its page shows it there, wherever that is
    if e.sketch.is_some() {
        e.painter.flush();
        let ts = viewport::TILE as i64;
        let painter = &e.painter;
        let get = |x: i64, y: i64| {
            let key = (x.div_euclid(ts) as i32, y.div_euclid(ts) as i32);
            painter.tile_picture(key).map_or([255, 255, 255], |t| {
                let i = ((y.rem_euclid(ts) * ts + x.rem_euclid(ts)) * 4) as usize;
                [t[i], t[i + 1], t[i + 2]]
            })
        };
        return Some((colour(get(x, y)), around(&get)));
    }
    let (w, h) = (e.painter.width() as i64, e.painter.height() as i64);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    e.painter.flush();
    let rgba = e.painter.rgba();
    let get = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w || y >= h {
            return [255, 255, 255];
        }
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    Some((colour(get(x, y)), around(&get)))
}

// ---- the selection ----

/// A selection made with a selection tool (`op` as made): with colour fill on, it fills
/// (added to, taken from or crossed with the last fill's selection: that fill changes).
fn selected(e: &mut Engine, s: &mut State, op: u8) {
    refresh_selection(e, s);
    if !s.tooling.select_fill {
        return;
    }
    let (c, o) = (rgb(s), opacity(s));
    if op != 0 && s.tooling.fill_live.is_some() && e.painter.selection_fill_live() {
        e.painter.refill_selection(c, o);
        s.tooling.fill_live = Some((c, o));
    } else if e.painter.fill_selection(c, o) {
        s.tooling.fill_live = Some((c, o));
    }
}

/// Each frame: another colour while the colour fill can still change changes it too;
/// colour fill off, or another tool, keeps the fill as it is.
pub fn keep_fill(e: &mut Engine, s: &mut State) {
    let Some(was) = s.tooling.fill_live else {
        return;
    };
    let selecting = matches!(s.tool, Tool::Select | Tool::Wand | Tool::Eyedropper)
        || (s.tool == Tool::Lasso && s.workspace != Workspace::Colour);
    if !s.tooling.select_fill || !selecting || !e.painter.selection_fill_live() {
        s.tooling.fill_live = None;
        return;
    }
    let now = (rgb(s), opacity(s));
    if now != was && e.painter.refill_selection(now.0, now.1) {
        s.tooling.fill_live = Some(now);
    }
}

/// A press about to paint on a text layer (or with a tool that paints pixels, on a line
/// layer): asked first whether to make it plain pixels, as the current app asks. Whether
/// the press was held back.
pub fn ask_rasterize(e: &Engine, s: &mut State) -> bool {
    let id = e.painter.active_layer();
    let Some(l) = e.painter.layers().iter().find(|l| l.id == id) else {
        return false;
    };
    let paints = matches!(
        s.tool,
        Tool::Brush
            | Tool::Eraser
            | Tool::Smudge
            | Tool::Clone
            | Tool::Fill
            | Tool::Gradient
            | Tool::Liquify
            | Tool::Shape
    ) || (s.tool == Tool::Lasso && s.workspace == Workspace::Colour);
    let text = !l.props.text.is_empty() && paints && s.tooling.text.is_none();
    // (the Brush and Eraser make line strokes there, and the Fill goes under the lines)
    let lines = l.props.lines
        && matches!(
            s.tool,
            Tool::Smudge | Tool::Clone | Tool::Gradient | Tool::Liquify | Tool::Shape
        );
    if text || lines {
        s.tooling.rasterize_ask = Some(id);
        return true;
    }
    false
}

/// Alt+click with a painting tool (or the Fill) picks the colour, as the current app's;
/// a drag goes on picking. Whether the pointer was taken.
pub fn alt_pick(e: &mut Engine, s: &mut State, phase: Phase, at: (f32, f32)) -> bool {
    let picking = matches!(e.tools.drag, Drag::Pick) && s.tool != Tool::Eyedropper;
    match phase {
        Phase::Down
            if s.tooling.alt
                // (not the Eraser: a colour picked there would be the paper's white, and the
                // brush would paint with it after)
                && matches!(
                    s.tool,
                    Tool::Brush | Tool::Fill | Tool::Smudge | Tool::Gradient
                ) =>
        {
            e.tools.drag = Drag::Pick;
            pick(e, s, at);
            true
        }
        Phase::Move if picking => {
            pick(e, s, at);
            true
        }
        Phase::Up if picking => {
            e.tools.drag = Drag::None;
            pick_done(s);
            true
        }
        _ => false,
    }
}

/// Reselect (Ctrl+Shift+D): the last selection let go of, back.
pub const RESELECT: &str = "Reselect";

/// The outline and box the interface shows follow the painter's selection.
pub(crate) fn refresh_selection(e: &Engine, s: &mut State) {
    let mask = e.painter.selection_mask();
    if mask.is_empty() {
        s.tooling.outline.clear();
        s.tooling.selection = None;
        return;
    }
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let loops = geom::outline(&mask, w, h);
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in loops.iter().flatten() {
        b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
    }
    s.tooling.selection = (!loops.is_empty()).then_some(b);
    s.tooling.outline = loops;
}

fn select_rect(e: &mut Engine, s: &mut State, r: [f32; 4], op: u8) {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    // a click (no rectangle) clears the selection (adding or taking away nothing: keeps it)
    let (mask, any) = geom::fill_rect(r, w, h);
    if !any && op != 0 {
        return;
    }
    e.painter.set_selection(&mask, op);
    selected(e, s, op);
}

/// A polygon (an ellipse's) made the selection, by `op`.
fn select_polygon(e: &mut Engine, s: &mut State, pts: &[(f32, f32)], op: u8) {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let (mask, any) = geom::fill_polygon(pts, w, h);
    if !any && op != 0 {
        return;
    }
    e.painter.set_selection(&mask, op);
    selected(e, s, op);
}

/// The Refine edge window, each tick: the selection as it was when it opened, refined with
/// the settings as they are (when they change); put back with Cancel.
pub fn refine_tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.refine;
    if w.open {
        if w.original.is_none() {
            let m = e.painter.selection_mask();
            if m.is_empty() {
                w.open = false;
                s.project.note = "Select something first.".into();
                return;
            }
            w.original = Some(m);
        }
        let now = w.settings();
        if w.shown == Some(now) {
            return;
        }
        w.shown = Some(now);
        if let Some(o) = &w.original {
            e.painter.restore_selection(o);
        }
        let [smooth, shift, feather, contrast] = now;
        e.painter.refine_selection(smooth, shift, feather, contrast);
        refresh_selection(e, s);
        return;
    }
    let Some(o) = w.original.take() else {
        return;
    };
    if std::mem::take(&mut w.cancelled) {
        e.painter.restore_selection(&o);
    }
    w.shown = None;
    refresh_selection(e, s);
}

/// A freehand lasso point, snapped to the nearest clear edge when the lasso is magnetic
/// (within 12 screen px).
fn magnetic(e: &Engine, s: &State, at: (f32, f32)) -> (f32, f32) {
    match &e.tools.magnet {
        Some((w, h, lum)) => geom::magnet(lum, *w, *h, at, 12.0 / s.view.zoom.max(1e-3)),
        None => at,
    }
}

/// Quick mask on, or (on) off keeping what was painted as the selection.
fn quick_mask(e: &mut Engine, s: &mut State) {
    if e.painter.quick_mask_layer() != 0 {
        quick_mask_end(e, s, true);
        return;
    }
    if e.together.live() {
        s.project.note = "Quick mask isn't available while drawing together.".into();
        return;
    }
    text_commit(e, s);
    xf_commit(e, s);
    let id = e.painter.quick_mask_begin();
    if id == 0 {
        s.project.note = "Quick mask can't start now.".into();
        return;
    }
    // (the project's never: no drawings, no exposures, not saved)
    e.frames.previews.insert(id);
    super::frames::sync(e, s);
    refresh_selection(e, s);
    if !matches!(s.tool, Tool::Brush | Tool::Eraser) {
        s.tool = Tool::Brush;
    }
    s.project.note =
        "Quick mask: paint to select, erase to leave out. Q keeps it, Escape drops it.".into();
}

fn quick_mask_end(e: &mut Engine, s: &mut State, keep: bool) {
    let id = e.painter.quick_mask_layer();
    if e.painter.quick_mask_end(keep) {
        e.frames.previews.remove(&id);
        super::frames::sync(e, s);
        refresh_selection(e, s);
        s.project.note.clear();
    }
}

/// The point-by-point lasso closed: its corners, as a lasso drawn.
fn lasso_close(e: &mut Engine, s: &mut State) {
    s.tooling.poly = false;
    let pts = std::mem::take(&mut s.tooling.lasso);
    if pts.len() >= 3 {
        let op = s.tooling.memo.poly_op;
        lasso_done(e, s, &pts, op);
    }
    s.tooling.lasso_corner.clear();
}

fn lasso_done(e: &mut Engine, s: &mut State, pts: &[(f32, f32)], op: u8) {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let corner = std::mem::take(&mut s.tooling.lasso_corner);
    // the Colour workspace's lasso fills (or cuts out: Alt as it began or ends flips it),
    // smoothed, with the symmetry's copies; elsewhere it selects
    if s.workspace == Workspace::Colour {
        let t = &s.tooling;
        let radius = t.lasso_smoothing * 40.0 / s.view.zoom.max(0.01);
        let outline = geom::lasso_outline(pts, &corner, radius);
        let mut shapes = vec![outline.clone()];
        if let Some(sym) = symmetry_of(s) {
            let at: Vec<Vec<(f32, f32)>> = outline.iter().map(|p| sym.copies(p.0, p.1)).collect();
            for k in 0..at.first().map_or(0, |c| c.len()) {
                shapes.push(at.iter().map(|c| c[k]).collect());
            }
        }
        let (mask, any) = geom::coverage(&shapes, w, h, t.lasso_hard);
        if any {
            if t.lasso_erase != (t.alt || t.memo.lasso_alt) {
                e.painter.erase_mask(&mask);
            } else {
                e.painter.fill_mask(&mask, rgb(s), opacity(s));
            }
        }
        s.tooling.memo.lasso_alt = false;
        return;
    }
    let (mask, any) = geom::fill_polygon(pts, w, h);
    if !any && op != 0 {
        return;
    }
    e.painter.set_selection(&mask, op);
    selected(e, s, op);
}

// ---- the clipboard ----

/// Copies the active layer's selected pixels (all of them without a selection). Whether
/// anything was.
fn copy(e: &mut Engine, s: &mut State) -> bool {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let layer = e.painter.layer_rgba(e.painter.active_layer());
    if layer.len() != w * h * 4 {
        return false;
    }
    let sel = e.painter.selection_mask();
    let picked = |i: usize| if sel.is_empty() { 255 } else { sel[i] };
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if layer[i * 4 + 3] > 0 && picked(i) > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 == usize::MAX {
        return false;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut rgba = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        for x in 0..cw {
            let i = (y0 + y) * w + x0 + x;
            let o = (y * cw + x) * 4;
            rgba[o..o + 3].copy_from_slice(&layer[i * 4..i * 4 + 3]);
            rgba[o + 3] = ((layer[i * 4 + 3] as u32 * picked(i) as u32 + 127) / 255) as u8;
        }
    }
    e.tools.clip = Some(Clip {
        x: x0 as i32,
        y: y0 as i32,
        w: cw,
        h: ch,
        rgba: rgba.clone(),
    });
    s.tooling.has_clip = true;
    // (and on the system's clipboard, for other apps: a PNG, transparency kept)
    s.copy_picture = Some((rgba, cw as u32, ch as u32));
    true
}

/// Copy canvas (Ctrl+Shift+C): the whole picture as it shows on this frame, on
/// transparency, onto the system's clipboard for other apps.
pub const COPY_CANVAS: &str = "Copy canvas";

fn copy_canvas(e: &mut Engine, s: &mut State) -> bool {
    let (w, h) = (e.painter.width(), e.painter.height());
    let pairs = super::frames::cuts::pairs_at(s, (s.cuts.scene, s.cuts.cut, s.frame));
    let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
    super::frames::load_drawings(e, &ds);
    let px = e.painter.render_frame_alpha(&pairs, 1, &[]);
    if px.len() != (w * h * 4) as usize {
        return false;
    }
    s.copy_picture = Some((px, w, h));
    true
}

/// `top` (straight RGBA8) over `under`, in place.
fn over(under: &mut [u8], top: &[u8]) {
    let ta = top[3] as f32 / 255.0;
    if ta <= 0.0 {
        return;
    }
    let ua = under[3] as f32 / 255.0;
    let oa = ta + ua * (1.0 - ta);
    for k in 0..3 {
        let c = (top[k] as f32 * ta + under[k] as f32 * ua * (1.0 - ta)) / oa;
        under[k] = c.round().clamp(0.0, 255.0) as u8;
    }
    under[3] = (oa * 255.0).round() as u8;
}

/// The active layer's pixels become `rgba` (straight RGBA8, canvas size): one undo step.
/// (Through the painter's text editing, which replaces a layer's pixels as one step.)
fn put_layer(e: &mut Engine, rgba: &[u8]) -> bool {
    let (w, h) = (e.painter.width(), e.painter.height());
    let id = e.painter.active_layer();
    if e.painter.text_begin(id, "") == 0 {
        return false;
    }
    e.painter.text_preview("", 0, 0, w, h, rgba);
    e.painter.text_commit()
}

/// Pastes the clipboard where it was copied from, on the active layer, and selects it.
fn paste(e: &mut Engine, s: &mut State) -> bool {
    xf_commit(e, s);
    text_commit(e, s);
    let Some(c) = e.tools.clip.clone() else {
        return false;
    };
    let (w, h) = (e.painter.width() as i32, e.painter.height() as i32);
    let mut layer = e.painter.layer_rgba(e.painter.active_layer());
    if layer.len() != (w * h * 4) as usize {
        return false;
    }
    let mut mask = vec![0u8; (w * h) as usize];
    for y in 0..c.h as i32 {
        for x in 0..c.w as i32 {
            let (cx, cy) = (c.x + x, c.y + y);
            if cx < 0 || cy < 0 || cx >= w || cy >= h {
                continue;
            }
            let o = (y as usize * c.w + x as usize) * 4;
            let i = (cy * w + cx) as usize;
            if c.rgba[o + 3] > 0 {
                over(&mut layer[i * 4..i * 4 + 4], &c.rgba[o..o + 4]);
                mask[i] = 255;
            }
        }
    }
    if !put_layer(e, &layer) {
        return false;
    }
    // (on its track: pasted on a blank frame, the next frame shown put it away as a blank)
    let active = e.painter.active_layer();
    super::frames::adopt(e, s, active);
    e.painter.set_selection(&mask, 0);
    refresh_selection(e, s);
    true
}

/// File › Import…: a new layer named `name` above the active one, and the picture (straight
/// RGBA8, `w` × `h`) floating on it in the middle of the canvas, ready to move and scale
/// with the Transform tool (Enter keeps it), as a paste is.
pub fn import_picture(e: &mut Engine, s: &mut State, name: &str, w: u32, h: u32, rgba: Vec<u8>) {
    xf_commit(e, s);
    text_commit(e, s);
    new_named_layer(e, s, name);
    let (cw, ch) = (e.painter.width() as f32, e.painter.height() as f32);
    let (x, y) = (
        ((cw - w as f32) / 2.0).round(),
        ((ch - h as f32) / 2.0).round(),
    );
    e.float_pixels(rgba, w, h, (x, y));
    e.tools.pasting = true;
    s.tooling.transform = Some(XfBox {
        rect: [x, y, x + w as f32, y + h as f32],
        m: geom::IDENTITY,
        shape: MoveShape::Plain,
    });
    s.tool = Tool::Transform;
    s.tooling.memo.transform_asked = true;
    put_down_for_others(e, s);
}

/// Drawing together, a paste is on its layer at once (then moved as anything on a layer
/// is): floating, only this person would see it until they press Enter.
fn put_down_for_others(e: &mut Engine, s: &mut State) {
    if e.together.live() && e.together.synced() && e.tools.pasting {
        xf_commit(e, s);
        xf_show(e, s);
    }
}

/// A new layer above the active one, named `name`, made the active one.
pub(crate) fn new_named_layer(e: &mut Engine, s: &mut State, name: &str) {
    super::frames::apply(e, s, &Action::NewLayer);
    let id = e.painter.active_layer();
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.name = name.to_string();
        e.painter.set_layer_props(id, p, false);
    }
    super::frames::sync(e, s);
}

/// Floats the clipboard where it was copied from (the layer unchanged until it's kept).
fn paste_floating(e: &mut Engine, s: &mut State) -> bool {
    xf_commit(e, s);
    text_commit(e, s);
    let Some(c) = e.tools.clip.clone() else {
        return false;
    };
    let (x, y) = (c.x as f32, c.y as f32);
    e.float_pixels(c.rgba, c.w as u32, c.h as u32, (x, y));
    e.tools.pasting = true;
    s.tooling.transform = Some(XfBox {
        rect: [x, y, x + c.w as f32, y + c.h as f32],
        m: geom::IDENTITY,
        shape: MoveShape::Plain,
    });
    true
}

/// Draws floating pasted pixels into the active layer distorted or warped (bilinear, one undo
/// step), each piece through its projective map, and selects them there.
fn put_float_shaped(e: &mut Engine, f: &super::Float, shape: MoveShape) -> bool {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let (fw, fh) = (f.w as f32, f.h as f32);
    let cells = match shape {
        MoveShape::Plain | MoveShape::Grid(_) => return put_float(e, f),
        MoveShape::Distort(q) => vec![([0.0, 0.0, fw, fh], q)],
        MoveShape::Warp(g) => geom::warp_cells(
            [0.0, 0.0, fw, fh],
            &geom::mesh_nodes(&g, geom::WARP_N),
            geom::WARP_N,
        ),
    };
    let mut layer = e.painter.layer_rgba(e.painter.active_layer());
    if layer.len() != w * h * 4 {
        return false;
    }
    let (iw, ih) = (f.w as i64, f.h as i64);
    let get = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= iw || y >= ih {
            return [0.0; 4];
        }
        let i = ((y * iw + x) * 4) as usize;
        let a = f.rgba[i + 3] as f32 / 255.0;
        [
            f.rgba[i] as f32 * a,
            f.rgba[i + 1] as f32 * a,
            f.rgba[i + 2] as f32 * a,
            a,
        ]
    };
    let mut mask = vec![0u8; w * h];
    for (src, q) in cells {
        let Some(inv) = geom::h_invert(geom::box_to_quad(src, q)) else {
            continue;
        };
        let x0 = q
            .iter()
            .map(|p| p.0)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let y0 = q
            .iter()
            .map(|p| p.1)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let x1 = (q
            .iter()
            .map(|p| p.0)
            .fold(f32::MIN, f32::max)
            .ceil()
            .max(0.0) as usize)
            .min(w);
        let y1 = (q
            .iter()
            .map(|p| p.1)
            .fold(f32::MIN, f32::max)
            .ceil()
            .max(0.0) as usize)
            .min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                if mask[y * w + x] != 0 {
                    continue;
                }
                let Some((u, v)) = geom::h_apply(inv, x as f32 + 0.5, y as f32 + 0.5) else {
                    continue;
                };
                // (only this piece's own pixels: the next piece draws its own)
                if u < src[0] || v < src[1] || u >= src[2] || v >= src[3] {
                    continue;
                }
                let (u, v) = (u - 0.5, v - 0.5);
                let (iu, iv) = (u.floor(), v.floor());
                let (tu, tv) = (u - iu, v - iv);
                let (iu, iv) = (iu as i64, iv as i64);
                let (p00, p10, p01, p11) = (
                    get(iu, iv),
                    get(iu + 1, iv),
                    get(iu, iv + 1),
                    get(iu + 1, iv + 1),
                );
                let mut p = [0f32; 4];
                for k in 0..4 {
                    p[k] = p00[k] * (1.0 - tu) * (1.0 - tv)
                        + p10[k] * tu * (1.0 - tv)
                        + p01[k] * (1.0 - tu) * tv
                        + p11[k] * tu * tv;
                }
                if p[3] <= 1.0 / 255.0 {
                    continue;
                }
                let top = [
                    (p[0] / p[3]).round().clamp(0.0, 255.0) as u8,
                    (p[1] / p[3]).round().clamp(0.0, 255.0) as u8,
                    (p[2] / p[3]).round().clamp(0.0, 255.0) as u8,
                    (p[3] * 255.0).round() as u8,
                ];
                let i = y * w + x;
                over(&mut layer[i * 4..i * 4 + 4], &top);
                mask[i] = 255;
            }
        }
    }
    if !put_layer(e, &layer) {
        return false;
    }
    e.painter.set_selection(&mask, 0);
    true
}

/// Draws floating pasted pixels into the active layer where they've been taken (bilinear,
/// one undo step), and selects them there.
fn put_float(e: &mut Engine, f: &super::Float) -> bool {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let Some(inv) = geom::invert(f.m) else {
        return false;
    };
    let mut layer = e.painter.layer_rgba(e.painter.active_layer());
    if layer.len() != w * h * 4 {
        return false;
    }
    let (fw, fh) = (f.w as i64, f.h as i64);
    let (ax, ay) = f.at;
    // premultiplied, outside transparent
    let get = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= fw || y >= fh {
            return [0.0; 4];
        }
        let i = ((y * fw + x) * 4) as usize;
        let a = f.rgba[i + 3] as f32 / 255.0;
        [
            f.rgba[i] as f32 * a,
            f.rgba[i + 1] as f32 * a,
            f.rgba[i + 2] as f32 * a,
            a,
        ]
    };
    let corners = [
        (ax, ay),
        (ax + fw as f32, ay),
        (ax, ay + fh as f32),
        (ax + fw as f32, ay + fh as f32),
    ]
    .map(|(x, y)| geom::apply(f.m, x, y));
    let x0 = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let y0 = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let x1 = (corners
        .iter()
        .map(|c| c.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .max(0.0) as usize)
        .min(w);
    let y1 = (corners
        .iter()
        .map(|c| c.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .max(0.0) as usize)
        .min(h);
    let mut mask = vec![0u8; w * h];
    for y in y0..y1 {
        for x in x0..x1 {
            let (sx, sy) = geom::apply(inv, x as f32 + 0.5, y as f32 + 0.5);
            let (u, v) = (sx - ax - 0.5, sy - ay - 0.5);
            let (iu, iv) = (u.floor(), v.floor());
            let (tu, tv) = (u - iu, v - iv);
            let (iu, iv) = (iu as i64, iv as i64);
            let (p00, p10, p01, p11) = (
                get(iu, iv),
                get(iu + 1, iv),
                get(iu, iv + 1),
                get(iu + 1, iv + 1),
            );
            let mut p = [0f32; 4];
            for k in 0..4 {
                p[k] = p00[k] * (1.0 - tu) * (1.0 - tv)
                    + p10[k] * tu * (1.0 - tv)
                    + p01[k] * (1.0 - tu) * tv
                    + p11[k] * tu * tv;
            }
            if p[3] <= 1.0 / 255.0 {
                continue;
            }
            let top = [
                (p[0] / p[3]).round().clamp(0.0, 255.0) as u8,
                (p[1] / p[3]).round().clamp(0.0, 255.0) as u8,
                (p[2] / p[3]).round().clamp(0.0, 255.0) as u8,
                (p[3] * 255.0).round() as u8,
            ];
            let i = y * w + x;
            over(&mut layer[i * 4..i * 4 + 4], &top);
            mask[i] = 255;
        }
    }
    if !put_layer(e, &layer) {
        return false;
    }
    e.painter.set_selection(&mask, 0);
    true
}

// ---- transform ----

/// Lifts the selection (or the whole active layer) to transform it: the GPU shows the
/// lifted pixels moving ([`Engine::float_begin`]), nothing is redrawn per pointer move.
/// Whether there's anything lifted.
fn xf_begin(e: &mut Engine, s: &mut State) -> bool {
    if s.tooling.transform.is_some() && (e.painter.transforming() || e.tools.pasting) {
        return true;
    }
    text_commit(e, s);
    // (the other layers' boxes, to snap to)
    let moving = {
        let ids = multi_ids(e, s);
        if ids.is_empty() {
            vec![e.painter.active_layer()]
        } else {
            ids
        }
    };
    s.tooling.snap_boxes = e
        .painter
        .layers()
        .iter()
        .filter(|l| !moving.contains(&l.id) && l.props.visible)
        .filter_map(|l| e.painter.layer_bounds(l.id))
        .collect();
    // several layers (picked together, or a group): lifted together, moved on the CPU
    let ids = multi_ids(e, s);
    if ids.len() > 1 {
        let b = e.painter.transform_begin_layers(&ids);
        if b.len() != 4 {
            return false;
        }
        s.tooling.transform_layers = ids;
        let m = s.tooling.transform.map_or(geom::IDENTITY, |x| x.m);
        s.tooling.transform = Some(XfBox {
            rect: [b[0], b[1], b[2], b[3]],
            m,
            shape: MoveShape::Plain,
        });
        if m != geom::IDENTITY {
            preview_multi(e, s, m);
        }
        return true;
    }
    let b = e.lift();
    if b.len() != 4 {
        // (lifted, but no picture for the GPU: put it back)
        e.painter.transform_cancel();
        return false;
    }
    s.tooling.transform = Some(XfBox {
        rect: [b[0], b[1], b[2], b[3]],
        m: geom::IDENTITY,
        shape: MoveShape::Plain,
    });
    true
}

/// Picking Transform: its box at once, around what it would lift (a quick scan); the
/// pixels are lifted when the box is first pressed or flipped ([`xf_begin`]), so the box
/// shows on the next frame even for a large area.
fn xf_show(e: &mut Engine, s: &mut State) {
    if s.tooling.transform.is_some() {
        return;
    }
    text_commit(e, s);
    // several layers: the box round all of them
    let ids = multi_ids(e, s);
    if ids.len() > 1 {
        let all = ids
            .iter()
            .filter_map(|&id| e.painter.layer_bounds(id))
            .reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
        if let Some(rect) = all {
            s.tooling.transform = Some(XfBox {
                rect,
                m: geom::IDENTITY,
                shape: MoveShape::Plain,
            });
        }
        return;
    }
    if let Some(rect) = e.painter.lift_bounds() {
        s.tooling.transform = Some(XfBox {
            rect,
            m: geom::IDENTITY,
            shape: MoveShape::Plain,
        });
    }
}

/// Transform's own actions: fit to the canvas, a typed size or angle, sharp or smooth.
pub const XF_FIT: &str = "Transform: fit to canvas";
pub const XF_SIZE: &str = "Transform: size ";
pub const XF_ANGLE: &str = "Transform: angle ";
pub const XF_SHARP: &str = "Transform: sharp";

/// An upright scale and turn read back from `m` (no shear): (width scale, height scale,
/// angle in radians).
pub fn decompose(m: Affine) -> (f32, f32, f32) {
    let [a, b, c, d, _, _] = m;
    let sx = a.hypot(b);
    let ang = b.atan2(a);
    let det = a * d - b * c;
    let sy = if sx > 1e-6 { det / sx } else { 1.0 };
    (sx, sy, ang)
}

/// A drag's map pulled in: moving, the box's middle onto the canvas's middle and its edges
/// onto the canvas's and the other layers' edges; turning, onto every 15° (within 2°).
fn snapped(s: &State, grab: Grab, m: Affine) -> Affine {
    let Some(b) = s.tooling.transform else {
        return m;
    };
    if s.tooling.shift {
        return m;
    }
    let tol = 8.0 / s.view.zoom.max(0.01);
    let b = XfBox { m, ..b };
    match grab {
        Grab::Move => {
            let c = b.corners();
            let (x0, y0) = c
                .iter()
                .fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
            let (x1, y1) = c
                .iter()
                .fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
            let (cw, ch) = (s.view.doc_w as f32, s.view.doc_h as f32);
            let mid = b.point(0, 0);
            // (what each side could meet: the canvas's edges and middle, the other boxes)
            let mut xs = vec![0.0, cw / 2.0, cw];
            let mut ys = vec![0.0, ch / 2.0, ch];
            for o in &s.tooling.snap_boxes {
                xs.extend([o[0], (o[0] + o[2]) / 2.0, o[2]]);
                ys.extend([o[1], (o[1] + o[3]) / 2.0, o[3]]);
            }
            let best = |mine: [f32; 3], lines: &[f32]| -> f32 {
                let mut d = f32::MAX;
                for &v in &mine {
                    for &l in lines {
                        if (l - v).abs() < d.abs() {
                            d = l - v;
                        }
                    }
                }
                if d.abs() <= tol { d } else { 0.0 }
            };
            let dx = best([x0, mid.0, x1], &xs);
            let dy = best([y0, mid.1, y1], &ys);
            geom::compose(geom::translate(dx, dy), m)
        }
        Grab::Rotate => {
            let (_, _, a) = decompose(m);
            let step = 15f32.to_radians();
            let near = (a / step).round() * step;
            let d = near - a;
            if d.abs() <= 2f32.to_radians() {
                let c = b.point(0, 0);
                geom::compose(geom::rotate_about(c.0, c.1, d), m)
            } else {
                m
            }
        }
        _ => m,
    }
}

/// The layers a transform carries now: those picked together in the Layers panel (two or
/// more), or the group picked there's; none: the active layer alone.
pub fn multi_ids(e: &Engine, s: &State) -> Vec<u32> {
    if !s.tooling.transform_layers.is_empty() {
        return s.tooling.transform_layers.clone();
    }
    let picked = crate::shell::panel::picked_layers(s);
    if picked.len() > 1 {
        return picked;
    }
    if let Some(g) = s.panel.group {
        let ids: Vec<u32> = e
            .painter
            .layers()
            .iter()
            .filter(|l| l.group() == g && !l.props.locked)
            .map(|l| l.id)
            .collect();
        if !ids.is_empty() {
            return ids;
        }
    }
    Vec::new()
}

/// Several layers shown moved by `m` (the painter draws each; sharp or smooth as asked).
fn preview_multi(e: &mut Engine, s: &State, m: Affine) {
    e.painter.set_nearest(s.pixel.on || s.tooling.xf_nearest);
    e.painter.transform_preview(m);
    e.painter.set_nearest(s.pixel.on);
}

/// The transform is distorted or warped as `shape` now (the GPU shows it in pieces).
fn xf_set_shape(e: &mut Engine, s: &mut State, shape: MoveShape) {
    if !s.tooling.transform_layers.is_empty() {
        // several layers: a distort is drawn by the painter; a warp is one layer's only
        if let (MoveShape::Distort(q), Some(b)) = (shape, s.tooling.transform.as_mut()) {
            b.shape = shape;
            let h = geom::box_to_quad(b.rect, q);
            e.painter.set_nearest(s.pixel.on || s.tooling.xf_nearest);
            e.painter.transform_preview_h(h);
            e.painter.set_nearest(s.pixel.on);
        }
        return;
    }
    if let Some(f) = &mut e.float {
        f.shape = shape;
    }
    if let Some(b) = &mut s.tooling.transform {
        b.shape = shape;
    }
}

/// The transform's map is now `m` (the GPU moves the pixels; the box follows).
fn xf_set(e: &mut Engine, s: &mut State, m: Affine) {
    if !s.tooling.transform_layers.is_empty() {
        preview_multi(e, s, m);
        if let Some(b) = &mut s.tooling.transform {
            b.m = m;
        }
        return;
    }
    e.float_move(m);
    if let Some(b) = &mut s.tooling.transform {
        b.m = m;
    }
}

/// Keeps the transform (one undo step); the selection follows the pixels.
fn xf_commit(e: &mut Engine, s: &mut State) {
    if s.tooling.warp.is_some() {
        warps::commit(e, s);
        return;
    }
    let Some(b) = s.tooling.transform.take() else {
        return;
    };
    // several layers: the painter keeps them all, one step
    if !std::mem::take(&mut s.tooling.transform_layers).is_empty() {
        e.painter.set_nearest(s.pixel.on || s.tooling.xf_nearest);
        match b.shape {
            MoveShape::Distort(q) => {
                e.painter.transform_preview_h(geom::box_to_quad(b.rect, q));
            }
            _ => {
                e.painter.transform_preview(b.m);
            }
        }
        e.painter.transform_commit();
        e.painter.set_nearest(s.pixel.on);
        e.tools.drag = Drag::None;
        refresh_selection(e, s);
        return;
    }
    if b.shape != MoveShape::Plain {
        xf_commit_shaped(e, s, b);
        return;
    }
    if std::mem::take(&mut e.tools.pasting) {
        if let Some(f) = e.float.take()
            && put_float(e, &f)
        {
            // (on its track: a picture imported onto its new layer, or pasted on a blank
            // frame, was put away as a blank by the next frame shown)
            let layer = e.painter.active_layer();
            super::frames::adopt(e, s, layer);
        }
        e.tools.drag = Drag::None;
        refresh_selection(e, s);
        return;
    }
    e.float_end(true);
    e.tools.drag = Drag::None;
    refresh_selection(e, s);
}

/// Keeps a distorted or warped transform (one undo step), drawn by the painter with the
/// projective map or the warp's mesh, as the current app draws them. A paste is put down
/// first and lifted again (its layer is a new one: only the paste is on it).
fn xf_commit_shaped(e: &mut Engine, s: &mut State, b: XfBox) {
    let pasted = std::mem::take(&mut e.tools.pasting);
    let Some(f) = e.float.take() else {
        return;
    };
    if pasted {
        // (a paste: drawn onto its layer in its pieces, one step)
        if put_float_shaped(e, &f, b.shape) {
            let layer = e.painter.active_layer();
            super::frames::adopt(e, s, layer);
        }
        e.tools.drag = Drag::None;
        refresh_selection(e, s);
        return;
    }
    let ok = match b.shape {
        MoveShape::Distort(q) => e.painter.transform_preview_h(geom::box_to_quad(b.rect, q)),
        MoveShape::Warp(g) => {
            let nodes: Vec<f32> = geom::mesh_nodes(&g, geom::WARP_N)
                .iter()
                .flat_map(|p| [p.0, p.1])
                .collect();
            e.painter
                .transform_preview_mesh(&nodes, geom::WARP_N, geom::WARP_N)
        }
        MoveShape::Plain | MoveShape::Grid(_) => false,
    };
    if ok {
        e.painter.transform_commit();
    } else {
        e.painter.transform_cancel();
    }
    e.tools.drag = Drag::None;
    refresh_selection(e, s);
}

fn xf_cancel(e: &mut Engine, s: &mut State) {
    s.tooling.warp = None;
    if s.tooling.transform.take().is_none() {
        return;
    }
    if !std::mem::take(&mut s.tooling.transform_layers).is_empty() {
        e.painter.transform_cancel();
        e.tools.drag = Drag::None;
        return;
    }
    if std::mem::take(&mut e.tools.pasting) {
        // a paste's move let go of: it goes down where it was pasted, on its layer (as the
        // current app's, whose pasted layer has the pixels from the start)
        if let Some(mut f) = e.float.take() {
            f.m = geom::IDENTITY;
            put_float(e, &f);
        }
        e.tools.drag = Drag::None;
        refresh_selection(e, s);
        return;
    }
    e.float_end(false);
    e.tools.drag = Drag::None;
}

/// What part of the box a press at `p` takes (`zoom`: screen pixels per document pixel).
fn grab_at(b: &XfBox, p: (f32, f32), zoom: f32) -> Grab {
    let reach = HANDLE_REACH / zoom.max(1e-3);
    let near = |q: (f32, f32)| (q.0 - p.0).hypot(q.1 - p.1) <= reach;
    if near(b.rotate_handle(ROTATE_ARM / zoom.max(1e-3))) {
        return Grab::Rotate;
    }
    for (u, v) in [
        (-1, -1),
        (1, -1),
        (1, 1),
        (-1, 1),
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, 0),
    ] {
        if near(b.point(u, v)) {
            return Grab::Scale(u, v);
        }
    }
    let inside = geom::invert(b.m).is_some_and(|inv| {
        let (x, y) = geom::apply(inv, p.0, p.1);
        let [x0, y0, x1, y1] = b.rect;
        x >= x0 && x <= x1 && y >= y0 && y <= y1
    });
    if inside { Grab::Move } else { Grab::Rotate }
}

/// The map a drag from `from` to `to` makes of `m0`.
fn drag_map(s: &State, grab: Grab, from: (f32, f32), m0: Affine, to: (f32, f32)) -> Affine {
    let Some(b) = s.tooling.transform else {
        return m0;
    };
    let b = XfBox {
        rect: b.rect,
        m: m0,
        shape: MoveShape::Plain,
    };
    match grab {
        // (a distort's or a warp's handles move their points, not the map)
        Grab::Corner(_) | Grab::Point(_) | Grab::Whole => m0,
        Grab::Move => {
            let to = if s.tooling.shift {
                // along one axis
                if (to.0 - from.0).abs() > (to.1 - from.1).abs() {
                    (to.0, from.1)
                } else {
                    (from.0, to.1)
                }
            } else {
                to
            };
            geom::compose(geom::translate(to.0 - from.0, to.1 - from.1), m0)
        }
        Grab::Rotate => {
            let c = b.point(0, 0);
            let mut a = (to.1 - c.1).atan2(to.0 - c.0) - (from.1 - c.1).atan2(from.0 - c.0);
            if s.tooling.shift {
                let step = 15f32.to_radians();
                a = (a / step).round() * step;
            }
            geom::compose(geom::rotate_about(c.0, c.1, a), m0)
        }
        Grab::Scale(u, v) => {
            let Some(inv) = geom::invert(m0) else {
                return m0;
            };
            let p = geom::apply(inv, to.0, to.1);
            let (ax, ay) = b.local(-u, -v);
            let (hx, hy) = b.local(u, v);
            let factor = |p: f32, a: f32, h: f32| {
                let f = (p - a) / (h - a);
                if !f.is_finite() {
                    1.0
                } else if f.abs() < 0.01 {
                    0.01f32.copysign(f)
                } else {
                    f
                }
            };
            let mut sx = if u != 0 { factor(p.0, ax, hx) } else { 1.0 };
            let mut sy = if v != 0 { factor(p.1, ay, hy) } else { 1.0 };
            if s.tooling.shift && u != 0 && v != 0 {
                let k = sx.abs().max(sy.abs());
                sx = k.copysign(sx);
                sy = k.copysign(sy);
            }
            geom::compose(m0, geom::scale_about(ax, ay, sx, sy))
        }
    }
}

/// Flips the selection (or the layer) about its middle; a transform being made flips.
fn flip(e: &mut Engine, s: &mut State, horizontally: bool) {
    let begun = s.tooling.transform.is_some();
    if !xf_begin(e, s) {
        return;
    }
    let Some(b) = s.tooling.transform else { return };
    let c = b.point(0, 0);
    let f = if horizontally {
        geom::scale_about(c.0, c.1, -1.0, 1.0)
    } else {
        geom::scale_about(c.0, c.1, 1.0, -1.0)
    };
    xf_set(e, s, geom::compose(f, b.m));
    if !begun {
        xf_commit(e, s);
    }
}

// ---- symmetry ----

/// Find perspective: the guides' vanishing points set from the straight edges of the
/// picture on the layer you're on (or, when that's empty, the topmost shown layer with a
/// picture), then shown so they can be dragged to fix.
fn find_perspective(e: &mut Engine, s: &mut State) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let size = w as usize * h as usize * 4;
    let has_picture =
        |px: &[u8]| px.len() >= size && px.as_chunks::<4>().0.iter().any(|p| p[3] > 0);
    let active = e.painter.active_layer();
    let mut rgba = e.painter.layer_rgba(active);
    if !has_picture(&rgba) {
        let shown: Vec<u32> = e
            .painter
            .layers()
            .iter()
            .rev()
            .filter(|l| l.props.visible && !l.props.lines && l.id != active)
            .map(|l| l.id)
            .collect();
        rgba = Vec::new();
        for id in shown {
            let px = e.painter.layer_rgba(id);
            if has_picture(&px) {
                rgba = px;
                break;
            }
        }
    }
    if !has_picture(&rgba) {
        s.project.note =
            "Find perspective needs a picture: bring in a photo or draw a scene first.".into();
        return;
    }
    let keep = s.tooling.guides.perspective.vps.clone();
    match perspective_find::find(&rgba, w as usize, h as usize, &keep) {
        Some(f) => {
            s.project.note = format!(
                "Found {}-point perspective from {} straight edges. Turn on Move guides to drag a point if it's a little off.",
                f.points, f.edges
            );
            s.tooling.guides.perspective = guides::Perspective {
                points: f.points,
                vps: f.vps,
            };
        }
        None => {
            s.project.note = "No clear perspective found: it needs straight edges running back into the distance (buildings, rooms, roads).".into();
        }
    }
}

fn set_symmetry(e: &mut Engine, s: &mut State, sym: Sym) {
    s.tooling.guides.symmetry.mode = sym.mode().into();
    painter_symmetry(e, s);
}

/// A guide's point that can be dragged (Move guides).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GuideHandle {
    Vp(usize),
    RulerA,
    RulerB,
    Centre,
    /// an assistant's centre, its turn / size handle, its other size
    Assistant(usize, u8),
    /// a light source (Guides › Light sources): always there to drag while the lights show
    Lamp(usize),
}

/// How near a light's handle a press takes it (screen px): its sun's size.
pub const LAMP_REACH: f32 = 20.0;

/// The guides' points that can be moved, for those that are on.
pub fn guide_handles(g: &guides::Guides, zoom: f32) -> Vec<(GuideHandle, guides::Pt)> {
    let mut out = Vec::new();
    for (i, p) in g
        .perspective
        .vps
        .iter()
        .enumerate()
        .take(g.perspective.points as usize)
    {
        out.push((GuideHandle::Vp(i), *p));
    }
    if g.ruler.on {
        out.push((GuideHandle::RulerA, g.ruler.a));
        out.push((GuideHandle::RulerB, g.ruler.b));
    }
    if guides::symmetry_on(g) {
        out.push((GuideHandle::Centre, g.symmetry.c));
    }
    for (i, a) in g.assistants.iter().enumerate() {
        // (the size handles first: on a small ellipse they're near its centre; a line's turn
        // handle 60 screen px out)
        // a curve: its four points
        if let Some(k) = a.curve() {
            for (j, q) in k.iter().enumerate() {
                out.push((GuideHandle::Assistant(i, 10 + j as u8), *q));
            }
            continue;
        }
        let (c, r, ry) = assistants::handles(a, 60.0 / zoom.max(1e-3));
        if let Some(r) = r {
            out.push((GuideHandle::Assistant(i, 1), r));
        }
        if let Some(ry) = ry {
            out.push((GuideHandle::Assistant(i, 2), ry));
        }
        out.push((GuideHandle::Assistant(i, 0), c));
    }
    // (the lights last: drawn over the rest, and the first looked for when pressed)
    if g.lighting.show {
        for (i, l) in g.lighting.lamps.iter().enumerate() {
            out.push((GuideHandle::Lamp(i), l.at));
        }
    }
    out
}

/// Where a light's handle shows on a `w` × `h` canvas: where it is, or pinned to the
/// canvas's edge while it's off it (document points).
pub fn lamp_pin(at: guides::Pt, w: f32, h: f32, zoom: f32) -> guides::Pt {
    guides::edge_pin(at, w, h, 12.0 / zoom.max(1e-3)).map_or(at, |(q, _)| q)
}

/// Whether a press at `p` (a document point) is on a light's handle: it's the light's
/// before any tool, card or view move gets it (#1175).
pub fn over_lamp(s: &State, w: f32, h: f32, p: (f32, f32)) -> bool {
    let g = &s.tooling.guides;
    let zoom = s.view.zoom.max(1e-3);
    g.lighting.show
        && g.lighting.lamps.iter().any(|l| {
            let q = lamp_pin(l.at, w, h, zoom);
            (q[0] - p.0).hypot(q[1] - p.1) <= LAMP_REACH / zoom
        })
}

/// A light being dragged, or a press on one: taken before anything else on the canvas.
pub fn lamp_pointer(e: &mut Engine, s: &mut State, phase: Phase, p: (f32, f32)) -> bool {
    let dragging = matches!(e.tools.drag, Drag::Guide(GuideHandle::Lamp(_)));
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    if !(dragging && phase != Phase::Down || phase == Phase::Down && over_lamp(s, w, h, p)) {
        return false;
    }
    sync_guides(e, s);
    guide_pointer(e, s, phase, p)
}

/// Move guides: a press on a guide's point drags it (whatever the tool); its moves and its
/// release. Whether the press was the guides'.
pub fn guide_pointer(e: &mut Engine, s: &mut State, phase: Phase, p: (f32, f32)) -> bool {
    match phase {
        Phase::Down => {
            // (the ruler's ends are always there to drag while it's on; the other points
            // with Move guides)
            let move_all = s.tooling.move_guides;
            // (the ruler's ends without Move guides: only right on the handle, so a stroke
            // begun near an end, as a ruled line often is, still draws)
            let reach = if move_all {
                HANDLE_REACH
            } else {
                RULER_END_REACH
            } / s.view.zoom.max(1e-3);
            let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
            let lamp_reach = LAMP_REACH / s.view.zoom.max(1e-3);
            let mut handles = guide_handles(&s.tooling.guides, s.view.zoom);
            // (the lights first: their suns sit over the rest)
            handles.reverse();
            let hit = handles
                .into_iter()
                .filter(|(k, _)| {
                    move_all
                        || matches!(
                            k,
                            GuideHandle::RulerA | GuideHandle::RulerB | GuideHandle::Lamp(_)
                        )
                })
                .find(|(k, q)| {
                    // (a point off the canvas is taken by its handle on the edge)
                    let q = guides::edge_pin(*q, w, h, 12.0 / s.view.zoom.max(1e-3))
                        .map_or(*q, |(at, _)| at);
                    let r = if matches!(k, GuideHandle::Lamp(_)) {
                        lamp_reach
                    } else {
                        reach
                    };
                    (q[0] - p.0).hypot(q[1] - p.1) <= r
                });
            let Some((handle, _)) = hit else {
                return false;
            };
            e.tools.drag = Drag::Guide(handle);
            true
        }
        Phase::Move | Phase::Up => {
            let Drag::Guide(handle) = e.tools.drag else {
                return false;
            };
            let shift = s.tooling.shift;
            let g = &mut s.tooling.guides;
            let to = [p.0, p.1];
            match handle {
                GuideHandle::Vp(i) => {
                    if let Some(v) = g.perspective.vps.get_mut(i) {
                        *v = to;
                    }
                }
                // (Shift: the ruler in 15° steps round its other end)
                GuideHandle::RulerA => {
                    g.ruler.a = if shift {
                        let q = snap_angle((g.ruler.b[0], g.ruler.b[1]), (to[0], to[1]), SNAP_DEG);
                        [q.0, q.1]
                    } else {
                        to
                    }
                }
                GuideHandle::RulerB => {
                    g.ruler.b = if shift {
                        let q = snap_angle((g.ruler.a[0], g.ruler.a[1]), (to[0], to[1]), SNAP_DEG);
                        [q.0, q.1]
                    } else {
                        to
                    }
                }
                GuideHandle::Centre => g.symmetry.c = to,
                GuideHandle::Lamp(i) => {
                    if let Some(l) = g.lighting.lamps.get_mut(i) {
                        l.at = to;
                    }
                }
                GuideHandle::Assistant(i, part) => {
                    if let Some(a) = g.assistants.get_mut(i) {
                        let (vx, vy) = (to[0] - a.x, to[1] - a.y);
                        match part {
                            10..=13 => {
                                let j = (part - 10) as usize * 2;
                                if a.pts.len() == 8 {
                                    (a.pts[j], a.pts[j + 1]) = (to[0], to[1]);
                                }
                            }
                            0 => (a.x, a.y) = (to[0], to[1]),
                            1 => {
                                a.angle = (-vy).atan2(vx).to_degrees().rem_euclid(360.0);
                                // (Shift: in 15° steps)
                                if shift {
                                    a.angle =
                                        ((a.angle / SNAP_DEG).round() * SNAP_DEG).rem_euclid(360.0);
                                }
                                if matches!(a.kind.as_str(), "ellipse" | "concentric" | "fisheye") {
                                    a.rx = vx.hypot(vy).max(2.0);
                                }
                            }
                            _ => {
                                let t = a.angle.to_radians();
                                a.ry = (vx * t.sin() + vy * t.cos()).abs().max(2.0);
                            }
                        }
                    }
                }
            }
            if phase == Phase::Up {
                e.tools.drag = Drag::None;
            }
            painter_symmetry(e, s);
            true
        }
    }
}

/// The painter's symmetry as the guides have it (its mode, copies and centre).
pub(crate) fn painter_symmetry(e: &mut Engine, s: &State) {
    e.painter.set_symmetry(symmetry_of(s));
    e.painter.set_wrap(s.tooling.guides.wrap);
}

/// A closed shape and, with symmetry on, its mirrored or turned copies.
pub(crate) fn with_symmetry(s: &State, pts: Vec<(f32, f32)>) -> Vec<Vec<(f32, f32)>> {
    let Some(sym) = symmetry_of(s) else {
        return vec![pts];
    };
    let at: Vec<Vec<(f32, f32)>> = pts.iter().map(|p| sym.copies(p.0, p.1)).collect();
    let mut shapes = vec![pts];
    for k in 0..at.first().map_or(0, |c| c.len()) {
        shapes.push(at.iter().map(|c| c[k]).collect());
    }
    shapes
}

/// The canvas menu's wrap-around item.
pub const WRAP: &str = "Wrap around (seamless tile)";

/// The symmetry the guides set, as the painter takes it.
fn symmetry_of(s: &State) -> Option<Symmetry> {
    let g = &s.tooling.guides.symmetry;
    let mode = match s.tooling.symmetry() {
        Sym::Off => None,
        Sym::Vertical => Some(SymmetryMode::Vertical),
        Sym::Horizontal => Some(SymmetryMode::Horizontal),
        Sym::Both => Some(SymmetryMode::Quadrant),
        Sym::Radial => Some(SymmetryMode::Radial(
            g.n.clamp(2.0, super::tools::guides::MOST_PARTS) as u32,
        )),
    };
    mode.map(|mode| Symmetry {
        mode,
        cx: g.c[0],
        cy: g.c[1],
        angle: g.angle.to_radians(),
        // (radial: turned unless mirrored; the others: mirrored unless turned)
        rotational: match mode {
            SymmetryMode::Radial(_) => !g.mirror,
            _ => g.rotational,
        },
    })
}

// ---- shapes ----

/// Where a shape's drag ends: with Shift, a line in 15° steps, a square, a circle.
fn shape_end(s: &State, from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    if !s.tooling.shift {
        return to;
    }
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    match s.tooling.shape_kind {
        ShapeKind::Line => snap_angle(from, to, SNAP_DEG),
        _ => {
            let k = dx.abs().max(dy.abs());
            (from.0 + k.copysign(dx), from.1 + k.copysign(dy))
        }
    }
}

/// The points a shape's stroke goes through, about every 2 px.
pub fn shape_points(kind: ShapeKind, a: (f32, f32), b: (f32, f32), sides: u32) -> Vec<(f32, f32)> {
    let seg = |p: (f32, f32), q: (f32, f32), out: &mut Vec<(f32, f32)>| {
        let n = ((q.0 - p.0).hypot(q.1 - p.1) / 2.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let t = i as f32 / n as f32;
            out.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
        }
    };
    let mut out = Vec::new();
    match kind {
        ShapeKind::Line => seg(a, b, &mut out),
        ShapeKind::Rectangle => {
            let c = [a, (b.0, a.1), b, (a.0, b.1)];
            for i in 0..4 {
                seg(c[i], c[(i + 1) % 4], &mut out);
            }
        }
        ShapeKind::Polygon => {
            let c = super::shapes::polygon_corners(a, b, sides);
            for i in 0..c.len() {
                seg(c[i], c[(i + 1) % c.len()], &mut out);
            }
        }
        ShapeKind::Ellipse => {
            let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (rx, ry) = (((b.0 - a.0) / 2.0).abs(), ((b.1 - a.1) / 2.0).abs());
            let around = std::f32::consts::TAU * ((rx * rx + ry * ry) / 2.0).sqrt();
            let n = (around / 2.0).ceil().max(8.0) as usize;
            for i in 0..n {
                let t = i as f32 / n as f32 * std::f32::consts::TAU;
                out.push((cx + rx * t.cos(), cy + ry * t.sin()));
            }
        }
    }
    if kind == ShapeKind::Line {
        out.push(b);
    } else {
        // closed: back to the start, and a little on so the brush meets itself
        let more: Vec<(f32, f32)> = out.iter().take(4).copied().collect();
        out.extend(more);
    }
    out
}

/// Draws a shape with the current brush as one stroke (one undo step).
fn draw_shape(
    e: &mut Engine,
    s: &State,
    kind: ShapeKind,
    a: (f32, f32),
    b: (f32, f32),
    pressure: f32,
) {
    if (b.0 - a.0).hypot(b.1 - a.1) < 1.0 {
        return;
    }
    let Some(mut br) = Engine::brush(s) else {
        return;
    };
    tune_brush(&mut br, s);
    // a shape's line goes exactly where it was dragged: no trailing
    br.get_mut(BrushSetting::SlowTracking).base_value = 0.0;
    let pressure = pressure.clamp(0.05, 1.0);
    e.painter.begin_stroke();
    for p in shape_points(kind, a, b, s.tooling.shape_sides) {
        e.painter
            .stroke_to(&br, p.0, p.1, pressure, 0.0, 0.0, 0.004);
    }
    e.painter.end_stroke(&br);
}

// ---- text ----

fn typesetter(e: &mut Engine) -> &mut text::Typesetter {
    let t = e.tools.typesetter.get_or_insert_with(text::Typesetter::new);
    // (the content packs' fonts, S17-T04)
    t.add_pack_fonts();
    t
}

/// The fonts the Text settings offer, looked up again (an import, a text opened).
pub fn list_fonts(e: &mut Engine, s: &mut State) {
    let mut extra: Vec<String> = e.tools.fonts.iter().map(|f| f.0.clone()).collect();
    extra.extend(typesetter(e).pack_fonts.clone());
    if let Some(t) = &s.tooling.text {
        extra.push(t.spec.font.clone());
    }
    s.tooling.fonts = typesetter(e).offered(&extra);
}

/// The text layer whose text is at `at`, the active one first (0: none).
fn text_at(e: &mut Engine, _s: &State, at: (f32, f32)) -> u32 {
    let active = e.painter.active_layer();
    let mut layers: Vec<(u32, String)> = e
        .painter
        .layers()
        .iter()
        .rev()
        .filter(|l| !l.props.text.is_empty() && l.props.visible)
        .map(|l| (l.id, l.props.text.clone()))
        .collect();
    layers.sort_by_key(|l| l.0 != active);
    for (id, json) in layers {
        let Some(spec) = text::parse_text(&json) else {
            continue;
        };
        let box_ = typesetter(e).layout(&spec);
        if text::in_box(&spec, box_.width, box_.height, at.0, at.1, 4.0) {
            return id;
        }
    }
    0
}

/// A new text at `at`, on a new text layer, as the next text looks.
fn text_start(e: &mut Engine, s: &mut State, at: (f32, f32)) {
    xf_commit(e, s);
    let layer = e.painter.text_begin(0, "");
    if layer == 0 {
        s.project.note =
            "No room for another layer (32 at most), or finish what you’re doing first.".into();
        return;
    }
    let st = &s.tooling.text_style;
    let spec = text::TextSpec {
        text: String::new(),
        color: super::lines::hex(rgb(s)),
        x: at.0.round(),
        y: (at.1 - st.size * st.line_height / 2.0).round(),
        ..st.clone()
    };
    begin(e, s, layer, spec, true);
}

/// The text of text layer `id`, to change.
fn text_open(e: &mut Engine, s: &mut State, id: u32) {
    let Some(spec) = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .and_then(|l| text::parse_text(&l.props.text))
    else {
        return;
    };
    xf_commit(e, s);
    if e.painter.text_begin(id, "") == 0 {
        s.project.note =
            "This layer is locked or hidden: unlock or show it to change its text.".into();
        return;
    }
    begin(e, s, id, spec, false);
}

fn begin(e: &mut Engine, s: &mut State, layer: u32, spec: text::TextSpec, made: bool) {
    s.tooling.text_style = text::TextSpec {
        text: String::new(),
        x: 0.0,
        y: 0.0,
        width: 0.0,
        rotate: 0.0,
        ..spec.clone()
    };
    s.tooling.text = Some(TextUi {
        text: spec.text.clone(),
        spec,
        layer,
        made,
        size: (0.0, 0.0),
        corners: [(0.0, 0.0); 4],
        caret: (0.0, 0.0, 0.0),
    });
    list_fonts(e, s);
    // (the frames follow the painter: a new layer joins the sheet, the active one)
    colour::activate(e, s, layer);
    text_update(e, s);
}

/// The text as it is now shows on its layer (typing isn't an undo step; keeping it is).
fn text_update(e: &mut Engine, s: &mut State) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let colour = super::lines::hex(rgb(s));
    let Some(t) = &mut s.tooling.text else { return };
    t.spec.text = t.text.clone();
    t.spec.tidy_runs();
    // (a new pick recolours the text being typed; from here on: what's typed next)
    let n = t.spec.text.chars().count();
    if s.tooling.text_from_here && n > 0 {
        if t.spec.look_at(n).color != colour {
            t.spec.style_from_end(|r| r.color = Some(colour));
        }
    } else {
        t.spec.color = colour;
    }
    let spec = t.spec.clone();
    let px = typesetter(e).render(&spec, w, h);
    let Some(t) = &mut s.tooling.text else { return };
    let l = &px.layout;
    t.size = (l.width, l.height.max(1.0));
    t.corners = text::box_corners(&t.spec, l.width, l.height.max(1.0), 4.0);
    let step = t.spec.size * t.spec.line_height;
    t.caret = match l.lines.last() {
        Some(line) if !t.text.ends_with('\n') => (line.x + line.width, line.y, step),
        _ => (0.0, l.lines.len().saturating_sub(1) as f32 * step, step),
    };
    e.painter
        .text_preview(&text::text_json(&spec), px.x, px.y, px.w, px.h, &px.rgba);
}

/// The installed fonts the texts use, found once to be kept with the project when it's
/// saved (S23-T18: a title opens the same on a computer without them).
pub fn keep_fonts(e: &mut Engine) {
    let wanted: Vec<(String, bool, bool)> = e
        .painter
        .layers()
        .iter()
        .filter_map(|l| text::parse_text(&l.props.text))
        .flat_map(|t| {
            let mut v = vec![(t.font.clone(), t.bold, t.italic)];
            for r in &t.runs {
                v.push((
                    r.font.clone().unwrap_or_else(|| t.font.clone()),
                    r.bold.unwrap_or(t.bold),
                    r.italic.unwrap_or(t.italic),
                ));
            }
            v
        })
        .collect();
    for (family, bold, italic) in wanted {
        if e.tools.fonts.iter().any(|f| f.0 == family) || e.tools.kept_system.contains(&family) {
            continue;
        }
        e.tools.kept_system.insert(family.clone());
        if let Some((file, bytes)) = typesetter(e).font_file(&family, bold, italic) {
            e.tools.fonts.push((family, file, bytes));
        }
    }
}

/// Keep the text (one undo step); a new one left empty goes.
fn text_commit(e: &mut Engine, s: &mut State) {
    let Some(t) = s.tooling.text.take() else {
        return;
    };
    if e.painter.text_layer() != t.layer {
        return;
    }
    if t.made && t.text.trim().is_empty() {
        e.painter.text_cancel();
    } else {
        e.painter.text_commit();
        keep_fonts(e);
        // (its title, if it has one, is laid out again here: S23-T18)
        e.titles.edited.insert(t.layer);
    }
    super::frames::sync(e, s);
}

fn text_cancel(e: &mut Engine, s: &mut State) {
    if let Some(t) = s.tooling.text.take()
        && e.painter.text_layer() == t.layer
    {
        e.painter.text_cancel();
    }
    super::frames::sync(e, s);
}

/// A font file imported: usable at once, kept with the project (the text typed takes it).
pub fn import_font(e: &mut Engine, s: &mut State, name: &str, bytes: Vec<u8>) {
    let ext = std::path::Path::new(name)
        .extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "ttf" | "otf") || bytes.len() > 32 << 20 {
        s.project.note = "That file couldn’t be read as a font (TTF or OTF, 32 MB at most).".into();
        return;
    }
    let hash = blake3::hash(&bytes).to_hex()[..16].to_string();
    // (named after the file, as the current app names it; another by that name is numbered)
    let base = text::family_from_file(name);
    let mut family = base.clone();
    let mut n = 2;
    while e
        .tools
        .fonts
        .iter()
        .any(|f| f.0 == family && f.2.len() != bytes.len())
    {
        family = format!("{base} {n}");
        n += 1;
    }
    if !typesetter(e).add_font(&family, bytes.clone()) {
        s.project.note = "That file couldn’t be read as a font (TTF or OTF, 32 MB at most).".into();
        return;
    }
    if !e.tools.fonts.iter().any(|f| f.0 == family) {
        e.tools
            .fonts
            .push((family.clone(), format!("{hash}.{ext}"), bytes));
    }
    match &mut s.tooling.text {
        Some(t) => t.spec.font = family,
        None => s.tooling.text_style.font = family,
    }
    list_fonts(e, s);
    text_update(e, s);
}

/// Liquify's modes (engine name, shown name), as the current app's `LIQUIFY_MODES`.
pub const LIQUIFY_MODES: [(&str, &str); 8] = [
    ("push", "Push"),
    ("twirl-left", "Twirl left"),
    ("twirl-right", "Twirl right"),
    ("pinch", "Pinch"),
    ("expand", "Expand"),
    ("crystals", "Crystals"),
    ("edge", "Edge"),
    ("reconstruct", "Reconstruct"),
];

/// How often liquify dabs while the pen is held still (twirl, pinch, …).
pub const LIQUIFY_HOLD: std::time::Duration = std::time::Duration::from_millis(33);

/// The pen's pressure, None for a mouse (it sends a steady 0.5).
fn pen_pressure(p: super::Sample) -> Option<f32> {
    (p.pressure != 0.5).then_some(p.pressure)
}

/// How hard a liquify dab pushes: the strength, times the pen's pressure when that's on.
fn liquify_strength(s: &State, pressure: Option<f32>) -> f32 {
    let k = s.tooling.liquify_strength;
    match pressure {
        Some(p) if s.tooling.liquify_pressure && p > 0.0 => k * (p * 1.5).min(1.0),
        _ => k,
    }
}

/// The painter takes the liquify mode, distortion and momentum picked.
fn liquify_set_mode(e: &mut Engine, s: &State) {
    let t = &s.tooling;
    let name = LIQUIFY_MODES[t.liquify_mode.min(LIQUIFY_MODES.len() - 1)].0;
    let mode = brush::LiquifyMode::from_name(name).unwrap_or_default();
    e.painter
        .set_liquify_mode(mode, t.liquify_distortion, t.liquify_momentum);
}

/// Liquify held still: twirl, pinch, expand, crystals and reconstruct keep working (a
/// dab every [`LIQUIFY_HOLD`]). True if it dabbed.
pub fn liquify_hold(e: &mut Engine, s: &State, now: std::time::Instant) -> bool {
    // the tool put down: Reconstruct starts over from the layer as it is next
    if s.tool != Tool::Liquify {
        e.painter.liquify_reset_base();
    }
    let Drag::Liquify { last, pressure, at } = e.tools.drag else {
        return false;
    };
    let mode = LIQUIFY_MODES[s.tooling.liquify_mode.min(LIQUIFY_MODES.len() - 1)].0;
    if matches!(mode, "push" | "edge") || now < at + LIQUIFY_HOLD {
        return false;
    }
    let k = liquify_strength(s, pressure);
    e.painter
        .liquify_push(last.0, last.1, 0.0, 0.0, s.tooling.liquify_size, k);
    e.tools.drag = Drag::Liquify {
        last,
        pressure,
        at: now,
    };
    true
}

/// When liquify next dabs on its own (held still), if it does.
pub fn liquify_hold_at(e: &Engine, s: &State) -> Option<std::time::Instant> {
    let Drag::Liquify { at, .. } = e.tools.drag else {
        return None;
    };
    let mode = LIQUIFY_MODES[s.tooling.liquify_mode.min(LIQUIFY_MODES.len() - 1)].0;
    (!matches!(mode, "push" | "edge")).then_some(at + LIQUIFY_HOLD)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
