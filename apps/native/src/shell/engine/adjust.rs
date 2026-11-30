//! Adjust the layer (Ctrl+U), as the current app's Adjust panel: colour (hue, saturation,
//! brightness, contrast, blur, recolour), curves, levels, a gradient map, or a filter
//! (sharpen, motion blur, noise, halftone, chromatic aberration, bloom, glitch), previewed
//! on the layer and kept as one undo step (Apply) or put back (Cancel).
//!
//! The preview is worked out on another thread from the layer as it was (a 4K layer takes
//! 50–700 ms even on every core), one at a time: settings changed meanwhile are worked out
//! next, so the window never waits and the newest settings always show in the end.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use brush::adjust::ColourAdjust;
use brush::filters::Filter;
use serde_json::json;

use super::Engine;
use crate::state::State;

/// The panel's kinds, as the current app's tabs.
pub const KINDS: [&str; 5] = ["Colour", "Curves", "Levels", "Gradient map", "Filters"];
/// The filters (id, name), as the current app's `FILTERS`.
pub const FILTERS: [(&str, &str); 7] = [
    ("sharpen", "Sharpen"),
    ("motion", "Motion blur"),
    ("noise", "Noise"),
    ("halftone", "Halftone"),
    ("chromatic", "Chromatic aberration"),
    ("bloom", "Bloom"),
    ("glitch", "Glitch"),
];
/// The gradient maps (id, name, stops: at, colour), as the current app's `MAP_PRESETS`.
/// A gradient map: id, name, its stops (where 0–1, colour).
pub type MapPreset = (&'static str, &'static str, &'static [(f32, &'static str)]);
pub const MAPS: [MapPreset; 5] = [
    (
        "mono",
        "Black & white",
        &[(0.0, "#000000"), (1.0, "#ffffff")],
    ),
    (
        "sepia",
        "Sepia",
        &[(0.0, "#1e120a"), (0.55, "#a0703f"), (1.0, "#fbf0d9")],
    ),
    (
        "dusk",
        "Dusk",
        &[(0.0, "#1b1340"), (0.5, "#c4436b"), (1.0, "#ffd59a")],
    ),
    (
        "teal-orange",
        "Teal & orange",
        &[(0.0, "#0b2730"), (0.5, "#4f8a8b"), (1.0, "#ffb36b")],
    ),
    (
        "blueprint",
        "Blueprint",
        &[(0.0, "#0a2a6b"), (1.0, "#e8f1ff")],
    ),
];

/// A filter's slider: which setting (0 a, 1 b, 2 c), its name, range, shown × scale, unit.
pub type Slider = (usize, &'static str, f32, f32, f32, &'static str);

/// A filter's sliders and its settings when picked (the current app's `FILTERS`), and
/// whether it has a grey switch and a new-pattern button.
pub fn filter_info(kind: &str) -> (Vec<Slider>, [f32; 3], bool, bool) {
    let pct = |k: usize, l: &'static str, max: f32| (k, l, 0.0, max / 100.0, 100.0, "%");
    let px = |k: usize, l: &'static str, min: f32, max: f32| (k, l, min, max, 1.0, " px");
    match kind {
        "motion" => (
            vec![
                (0, "Angle", -180.0, 180.0, 1.0, "°"),
                px(1, "Distance", 0.0, 100.0),
            ],
            [0.0, 20.0, 0.0],
            false,
            false,
        ),
        "noise" => (vec![pct(0, "Amount", 100.0)], [0.2, 0.0, 0.0], true, true),
        "halftone" => (
            vec![px(0, "Dot size", 2.0, 40.0)],
            [8.0, 0.0, 0.0],
            true,
            false,
        ),
        "chromatic" => (
            vec![px(0, "Amount", 0.0, 60.0)],
            [8.0, 0.0, 0.0],
            false,
            false,
        ),
        "bloom" => (
            vec![
                pct(0, "Threshold", 100.0),
                px(1, "Size", 1.0, 80.0),
                pct(2, "Strength", 200.0),
            ],
            [0.6, 20.0, 1.0],
            false,
            false,
        ),
        "glitch" => (
            vec![pct(0, "Amount", 100.0), px(1, "Block size", 2.0, 80.0)],
            [0.4, 12.0, 0.0],
            false,
            true,
        ),
        _ => (
            vec![pct(0, "Amount", 300.0), px(1, "Radius", 1.0, 20.0)],
            [1.0, 3.0, 0.0],
            false,
            false,
        ),
    }
}

/// The Adjust panel's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct AdjustUi {
    /// one of [`KINDS`]
    pub kind: usize,
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub blur: f32,
    /// everything painted in the colour picked, its shading kept
    pub recolour: bool,
    /// curves: all three channels, red, green, blue (points 0–1), the one being edited
    pub curves: [Vec<(f32, f32)>; 4],
    pub channel: usize,
    /// levels: in black, in white, midtones (gamma), out black, out white
    pub levels: [f32; 5],
    /// a gradient map (of [`MAPS`]), or none
    pub map: Option<usize>,
    /// a filter (of [`FILTERS`]) and its settings
    pub filter: usize,
    pub fa: [f32; 3],
    pub mono: bool,
    pub seed: u32,
    /// the curve point being dragged (the editor's)
    pub curve_drag: Option<usize>,
}

impl Default for AdjustUi {
    fn default() -> AdjustUi {
        let line = vec![(0.0, 0.0), (1.0, 1.0)];
        AdjustUi {
            kind: 0,
            hue: 0.0,
            saturation: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            blur: 0.0,
            recolour: false,
            curves: [line.clone(), line.clone(), line.clone(), line],
            channel: 0,
            levels: [0.0, 1.0, 1.0, 0.0, 1.0],
            map: None,
            filter: 0,
            fa: filter_info(FILTERS[0].0).1,
            mono: false,
            seed: 1,
            curve_drag: None,
        }
    }
}

/// What a preview is worked out from: a colour adjustment, or a filter.
#[derive(Debug, Clone, PartialEq)]
enum Work {
    Colour(Box<ColourAdjust>),
    Filter(Filter),
}

impl AdjustUi {
    /// The engine's work for these settings (the colour picked: for Recolour).
    fn work(&self, colour: [f32; 4]) -> Work {
        if self.kind == 4 {
            let [a, b, c] = self.fa;
            let kind = FILTERS[self.filter.min(FILTERS.len() - 1)].0;
            if let Some(f) = Filter::from_parts(kind, a, b, c, self.mono, self.seed) {
                return Work::Filter(f);
            }
        }
        // the current app's AdjustSpec: what each kind adds to the colour settings
        let pts = |c: &Vec<(f32, f32)>| c.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>();
        let mut spec = json!({
            "hue": self.hue,
            "saturation": self.saturation,
            "brightness": self.brightness,
            "contrast": self.contrast,
        });
        if self.kind == 1 {
            spec["curves"] = json!({
                "rgb": pts(&self.curves[0]),
                "r": pts(&self.curves[1]),
                "g": pts(&self.curves[2]),
                "b": pts(&self.curves[3]),
            });
        }
        if self.kind == 2 {
            let [ib, iw, g, ob, ow] = self.levels;
            spec["levels"] =
                json!({"inBlack": ib, "inWhite": iw, "gamma": g, "outBlack": ob, "outWhite": ow});
        }
        if self.kind == 3
            && let Some(m) = self.map.and_then(|i| MAPS.get(i))
        {
            spec["map"] =
                m.2.iter()
                    .map(|(at, c)| json!({"at": at, "color": c}))
                    .collect();
        }
        let mut a = super::files::spec::colour_adjust(&spec.to_string());
        a.blur = if self.kind == 0 { self.blur } else { 0.0 };
        if self.kind == 0 && self.recolour {
            a.recolour = Some([colour[0], colour[1], colour[2]]);
        }
        Work::Colour(Box::new(a))
    }
}

/// The Adjust panel's work in progress (the engine's).
#[derive(Default)]
pub struct Adjusting {
    /// a preview being worked out, and what for
    job: Option<(mpsc::Receiver<brush::AdjustTiles>, Work)>,
    /// what the layer shows now, and what's to be worked out next
    shown: Option<Work>,
    wanted: Option<Work>,
    /// (the longest a preview took, for the checks)
    pub slowest: Duration,
    started: Option<Instant>,
}

/// Ctrl+U: the panel opens on the active layer (it's put back if the panel was open).
pub const OPEN: &str = "Adjust the layer";
pub const APPLY: &str = "Adjust: apply";
pub const CANCEL: &str = "Adjust: cancel";

/// The panel's actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => {
            if s.adjust.is_some() {
                cancel(e, s);
                return true;
            }
            super::tools::apply(
                e,
                s,
                &crate::state::Action::Other("Transform: commit".into()),
            );
            if !e.painter.adjust_begin() {
                s.project.note =
                    "This layer can't be adjusted (locked, hidden or an adjustment layer).".into();
                return true;
            }
            e.adjusting = Adjusting::default();
            s.adjust = Some(AdjustUi::default());
        }
        APPLY => {
            let Some(ui) = s.adjust.take() else {
                return true;
            };
            // the newest settings shown before they're kept (worked out here if they aren't)
            let w = ui.work(s.colour);
            if e.adjusting.shown.as_ref() != Some(&w)
                && let Some(src) = e.painter.adjust_source()
            {
                e.painter.adjust_show_tiles(run(&src, &w));
            }
            e.adjusting = Adjusting::default();
            e.painter.adjust_commit();
        }
        CANCEL => cancel(e, s),
        _ => return false,
    }
    true
}

fn cancel(e: &mut Engine, s: &mut State) {
    s.adjust = None;
    e.adjusting = Adjusting::default();
    e.painter.adjust_cancel();
}

fn run(src: &brush::AdjustSource, w: &Work) -> brush::AdjustTiles {
    match w {
        Work::Colour(a) => src.colour(a),
        Work::Filter(f) => src.filter(f),
    }
}

/// Each frame: a preview finished is shown; settings changed since are sent to be worked
/// out (one at a time). Whether the picture changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = &s.adjust else {
        return false;
    };
    let mut changed = false;
    if let Some((rx, w)) = &e.adjusting.job
        && let Ok(t) = rx.try_recv()
    {
        let w = w.clone();
        e.painter.adjust_show_tiles(t);
        e.adjusting.shown = Some(w);
        e.adjusting.job = None;
        if let Some(t0) = e.adjusting.started.take() {
            e.adjusting.slowest = e.adjusting.slowest.max(t0.elapsed());
        }
        changed = true;
    }
    let now = ui.work(s.colour);
    e.adjusting.wanted = Some(now.clone());
    let busy = e.adjusting.job.is_some();
    let done = e.adjusting.shown.as_ref() == Some(&now);
    if !busy && !done {
        let Some(src) = e.painter.adjust_source() else {
            return changed;
        };
        let (tx, rx) = mpsc::channel();
        let w = now.clone();
        std::thread::Builder::new()
            .name("adjust".into())
            .spawn(move || {
                let _ = tx.send(run(&src, &w));
            })
            .ok();
        e.adjusting.job = Some((rx, now));
        e.adjusting.started = Some(Instant::now());
    }
    changed
}

/// When [`tick`] next has something to do: soon while a preview is being worked out.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    (s.adjust.is_some() && e.adjusting.job.is_some())
        .then(|| Instant::now() + Duration::from_millis(8))
}

/// Whether a preview is still being worked out (for the checks).
pub fn busy(e: &Engine) -> bool {
    e.adjusting.job.is_some()
}

/// The curve the editor draws (256 values 0–1), as the engine applies it.
pub fn curve_points(c: &[(f32, f32)]) -> [f32; 256] {
    let pts: Vec<(f64, f64)> = c.iter().map(|p| (p.0 as f64, p.1 as f64)).collect();
    super::files::spec::curve_table(&pts).map(|v| v as f32 / 255.0)
}
