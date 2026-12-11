//! How a brush looks: its texture settings, setting it up to paint, its changes ("tweaks")
//! applied to its file, and the picture of a stroke drawn with it.
//!
//! The app's own code, moved here from `apps/native` (#757) so the website's brush converter
//! draws community brushes' sample strokes exactly as the app's brush picker does.

pub mod pack;
pub mod preview;
pub mod tweaks;

use std::collections::HashMap;

use brush::{Painter, set_brush_rgb};
use hokusai::BrushSetting;

/// The brush a new brush starts from (and an imported brush's base).
pub const NEW_BRUSH_BASE: &str = "experimental-basic";

/// A grey picture (a tip, a grain): `w` × `h`, one byte a pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct Grey {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A brush to paint with, as the current app sets it up (`PaintBrush`'s `setSizeScale`,
/// `setOpacity`, `setColor`, `setEraser`): `scale` its size against its own, `opacity` 0–1
/// (on `opaque_multiply`, which the slider sets), `rgb` its colour.
pub fn setup(
    src: &hokusai::Brush,
    scale: f32,
    opacity: f32,
    rgb: [u8; 3],
    eraser: bool,
) -> hokusai::Brush {
    let mut b = src.clone();
    let natural = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = natural + scale.max(0.05).log2();
    brush::set_opacity(&mut b, src.get(BrushSetting::Opaque), opacity);
    set_brush_rgb(&mut b, rgb[0], rgb[1], rgb[2]);
    b.get_mut(BrushSetting::Eraser).base_value = if eraser { 1.0 } else { 0.0 };
    b
}

/// A set-up brush's radius in document pixels (`PaintBrush::radius`: for the outline, the
/// size shown; pressure and other inputs still vary a dab).
pub fn radius(b: &hokusai::Brush) -> f32 {
    b.get(BrushSetting::Radius)
        .base_value
        .exp()
        .clamp(0.2, 1000.0)
}

/// Strands: one stroke paints a bundle of thin lines (the engine's `strands`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Strands {
    pub count: u32,
    pub spread: f32,
    pub wobble: f32,
    pub taper: f32,
}

/// A brush's texture settings (the current app's `BrushTexture`): a grain over the paper, a
/// picture tip, a dual brush, strands. Pictures by id ([`mine`]'s, or none).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Texture {
    pub grain: Option<String>,
    pub grain_scale: f32,
    pub grain_strength: f32,
    pub tip: Option<String>,
    pub dual: Option<String>,
    pub dual_size: f32,
    pub dual_scatter: f32,
    pub dual_count: u32,
    pub strands: Option<Strands>,
    /// strokes settle as watercolour when the pen lifts
    pub wash: Option<Wash>,
    /// each stroke puts the tip down once, sized and turned by the drag
    pub stamp: bool,
    /// the tip turns with the pen's heading, this many degrees off it
    pub heading: Option<f32>,
    /// how the grain moves and varies (S18-T18)
    pub grain_motion: GrainMotion,
    /// a whole second brush along the same stroke (S18-T24)
    pub dual_brush: Option<DualBrush>,
    /// another engine paints its strokes (S19-T06): sketch, hatching or deform, as
    /// `brush::engines::Engine::spec` writes it (None: the brush's own dabs)
    pub engine: Option<String>,
    /// live watercolour (S19-T08): the paint keeps flowing and drying after the stroke
    /// (its edge and granulation are the wash's)
    pub live: Option<Live>,
}

/// Live watercolour's own settings: how readily it flows (0–1) and how long it takes to
/// dry (seconds).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Live {
    pub flow: f32,
    pub seconds: f32,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            flow: 0.6,
            seconds: 10.0,
        }
    }
}

impl Live {
    /// The engine's settings, with the wash's edge and granulation (or the usual ones).
    pub fn engine(&self, wash: Option<Wash>) -> brush::live::LiveCfg {
        let d = brush::live::LiveCfg::default();
        brush::live::LiveCfg {
            flow: self.flow.clamp(0.0, 1.0),
            granulation: wash.map_or(d.granulation, |w| w.granulation),
            edge: wash.map_or(d.edge, |w| w.edge),
            life: (self.seconds.clamp(1.0, 120.0) * brush::live::STEPS_PER_SECOND as f32) as u32,
        }
    }
}

/// A dual brush's second brush: which, how it combines ("multiply", "subtract" or
/// "hard") and its size as a multiple of the first's.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DualBrush {
    pub id: String,
    pub mode: String,
    pub size: f32,
}

impl Default for DualBrush {
    fn default() -> Self {
        DualBrush {
            id: String::new(),
            mode: "multiply".into(),
            size: 1.0,
        }
    }
}

impl DualBrush {
    pub const MODES: [&'static str; 3] = ["multiply", "subtract", "hard"];

    pub fn engine_mode(&self) -> brush::DualMode {
        match self.mode.as_str() {
            "subtract" => brush::DualMode::Subtract,
            "hard" => brush::DualMode::Hard,
            _ => brush::DualMode::Multiply,
        }
    }
}

pub use krayumi_brush_import::GrainMotion;

/// The engine's form of a [`GrainMotion`].
pub trait GrainMotionEngine {
    fn engine(&self) -> brush::texture::GrainMore;
}

impl GrainMotionEngine for GrainMotion {
    fn engine(&self) -> brush::texture::GrainMore {
        use brush::texture::{GrainMode, GrainMore};
        GrainMore::new(
            self.moving,
            self.rotation,
            self.depth_jitter,
            self.offset_jitter,
            if self.subtract {
                GrainMode::Subtract
            } else {
                GrainMode::Multiply
            },
            self.pressure,
        )
    }
}

/// Watercolour (the engine's `wash`), each 0–1: how much paler the middle dries than the
/// rim, how far paint bleeds past it, how speckled the pigment settles.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wash {
    pub edge: f32,
    pub bleed: f32,
    pub granulation: f32,
}

impl Default for Texture {
    fn default() -> Self {
        Texture {
            grain: None,
            grain_scale: 1.0,
            grain_strength: 0.7,
            tip: None,
            dual: None,
            dual_size: 0.35,
            dual_scatter: 0.8,
            dual_count: 3,
            strands: None,
            wash: None,
            stamp: false,
            heading: None,
            grain_motion: GrainMotion::default(),
            dual_brush: None,
            engine: None,
            live: None,
        }
    }
}

impl Texture {
    pub fn strands_on(&self) -> bool {
        self.strands.is_some_and(|s| s.count >= 2)
    }

    /// The engine that paints its strokes, if it has one it knows.
    pub fn engine(&self) -> Option<brush::engines::Engine> {
        self.engine
            .as_deref()
            .and_then(brush::engines::Engine::parse)
    }

    /// Whether its strokes must stay plain pixels (the current app's `paintsPixelsOnly`): a
    /// wash settles over the whole stroke and a stamp is one picture, which redrawing a few
    /// tiles of a stroke couldn't repeat.
    pub fn pixels_only(&self) -> bool {
        // (and a tip that turns with the pen: a line stroke's record has no place for it)
        // (and a dual brush's second brush: a line stroke keeps one brush)
        // (and an engine that moves the paint there: it reads it, so can't be redrawn)
        self.wash.is_some()
            || self.stamp
            || self.heading.is_some()
            || self.dual_brush.is_some()
            || self.engine().is_some_and(|e| e.reads_paint())
            || self.live.is_some()
    }

    /// Whether it changes how strokes look at all.
    pub fn on(&self) -> bool {
        (self.grain.is_some() && self.grain_strength > 0.0)
            || self.tip.is_some()
            || self.dual.is_some()
            || self.strands_on()
            || self.engine().is_some()
    }
}

/// The painter's next strokes textured as `t` says (the current app's `styleStrokes`):
/// `ids` keeps which pictures the painter already has (picture id → the painter's).
/// `picture` gives a picture by id (None: not there, so not used).
pub fn style(
    p: &mut Painter,
    t: &Texture,
    ids: &mut HashMap<String, u32>,
    picture: &mut dyn FnMut(&str) -> Option<Grey>,
) {
    match t.strands.filter(|s| s.count >= 2) {
        Some(s) => p.set_strands(s.count, s.spread, s.wobble, s.taper),
        None => p.set_strands(0, 0.0, 0.0, 0.0),
    }
    // (another engine, in place of the strands)
    p.set_engine(t.engine());
    // watercolour, stamps, a tip that turns with the pen (the current app's `settleStrokes`)
    // (live watercolour does its own settling, as it flows: the wash's settings go to it)
    let w = t.wash.filter(|_| t.live.is_none()).unwrap_or(Wash {
        edge: 0.0,
        bleed: 0.0,
        granulation: 0.0,
    });
    p.set_wash(w.edge, w.bleed, w.granulation);
    p.set_stamp(t.stamp);
    p.set_tip_heading(t.heading);
    if !t.on() {
        p.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
        return;
    }
    let mut engine_id = |id: &Option<String>| -> u32 {
        let Some(id) = id else { return 0 };
        if let Some(&n) = ids.get(id) {
            return n;
        }
        let Some(pic) = picture(id) else {
            return 0;
        };
        let n = ids.len() as u32 + 1;
        if !p.set_texture(n, pic.w, pic.h, pic.px) {
            return 0;
        }
        ids.insert(id.clone(), n);
        n
    };
    let (grain, tip, dual) = (engine_id(&t.grain), engine_id(&t.tip), engine_id(&t.dual));
    p.set_grain_more(t.grain_motion.engine());
    p.set_dab_style(
        grain,
        t.grain_scale,
        t.grain_strength,
        tip,
        dual,
        t.dual_size,
        t.dual_scatter,
        t.dual_count,
    );
}
