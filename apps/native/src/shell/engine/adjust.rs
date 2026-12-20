//! Adjust the layer (Ctrl+U), as the current app's Adjust panel: colour (hue, saturation,
//! brightness, contrast, blur, recolour), curves, levels, a gradient map, or a filter
//! (blurs, sharpening, effects, distortions and colour filters: the `FILTERS` below),
//! previewed
//! on the layer and kept as one undo step (Apply) or put back (Cancel).
//!
//! The preview is worked out on another thread from the layer as it was (a 4K layer takes
//! 50–700 ms even on every core), one at a time: settings changed meanwhile are worked out
//! next, so the window never waits and the newest settings always show in the end. Colour
//! changes and blurs are worked out on the GPU instead where there is one (a 4K layer's in
//! a few frames, the same pixels to a sixteenth of an 8-bit level): see [`on_gpu`].

use std::sync::mpsc;
use std::time::{Duration, Instant};

use brush::adjust::ColourAdjust;
use brush::filters::Filter;
use serde_json::json;

use super::Engine;
use crate::state::State;

/// The panel's kinds, as the current app's tabs.
pub const KINDS: [&str; 6] = [
    "Colour",
    "Curves",
    "Levels",
    "Gradient map",
    "Colour balance",
    "Filters",
];
/// The kinds an adjustment layer can be (all but the filters, which change the pixels).
pub const LAYER_KINDS: usize = 5;
/// The colour balance kind, and the filters' (of [`KINDS`]).
pub const BALANCE: usize = 4;
pub const FILTER_KIND: usize = 5;
/// Colour balance's ranges, and its sliders (from, to).
pub const BALANCE_RANGES: [&str; 3] = ["Shadows", "Midtones", "Highlights"];
pub const BALANCE_SLIDERS: [(&str, &str); 3] =
    [("Cyan", "Red"), ("Magenta", "Green"), ("Yellow", "Blue")];
/// The filters (id, name), as the current app's `FILTERS`, in the order of [`FILTER_GROUPS`].
pub const FILTERS: [(&str, &str); 31] = [
    ("gaussian", "Gaussian blur"),
    ("box", "Box blur"),
    ("lens", "Lens blur"),
    ("zoom", "Zoom blur"),
    ("spin", "Spin blur"),
    ("perspective", "Perspective blur"),
    ("perspective-dir", "Directional blur"),
    ("surface", "Surface blur"),
    ("motion", "Motion blur"),
    ("median", "Reduce noise"),
    ("sharpen", "Sharpen"),
    ("unsharp", "Unsharp mask"),
    ("highpass", "High pass"),
    ("noise", "Noise"),
    ("halftone", "Halftone"),
    ("emboss", "Emboss"),
    ("pixelate", "Pixelate"),
    ("oil", "Oil paint"),
    ("edges", "Find edges"),
    ("glitch", "Glitch"),
    ("bloom", "Bloom"),
    ("clouds", "Clouds"),
    ("chromatic", "Chromatic aberration"),
    ("lens-distort", "Lens distortion"),
    ("displace", "Displace"),
    ("vignette", "Vignette"),
    ("posterize", "Posterize"),
    ("threshold", "Threshold"),
    ("invert", "Invert"),
    ("colour-alpha", "Colour to alpha"),
    ("remove-white", "Remove white"),
];
/// The filters in groups (name, how many of [`FILTERS`] in turn), as the current app's
/// filter menu.
pub const FILTER_GROUPS: [(&str, usize); 5] = [
    ("Blur", 10),
    ("Sharpen", 3),
    ("Stylise", 9),
    ("Distort", 4),
    ("Colour", 5),
];

/// The group a filter (index into [`FILTERS`]) is in, and where the group starts.
pub fn filter_group(i: usize) -> (usize, usize) {
    let mut at = 0;
    for (g, &(_, n)) in FILTER_GROUPS.iter().enumerate() {
        if i < at + n {
            return (g, at);
        }
        at += n;
    }
    (
        FILTER_GROUPS.len() - 1,
        at - FILTER_GROUPS[FILTER_GROUPS.len() - 1].1,
    )
}
/// The gradient map's colours now: its own, or the picked preset's (None: no map).
pub fn map_ramp(ui: &AdjustUi) -> Option<brush::gradient::Ramp> {
    ui.map_ramp.or_else(|| {
        ui.map
            .and_then(|i| MAPS.get(i))
            .map(|m| super::gradients::preset(m.2))
    })
}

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
pub fn filter_info(kind: &str) -> (Vec<Slider>, [f32; 4], bool, bool) {
    let pct = |k: usize, l: &'static str, max: f32| (k, l, 0.0, max / 100.0, 100.0, "%");
    let px = |k: usize, l: &'static str, min: f32, max: f32| (k, l, min, max, 1.0, " px");
    let centre = [pct(1, "Centre across", 100.0), pct(2, "Centre down", 100.0)];
    match kind {
        "gaussian" => (
            vec![px(0, "Radius", 0.0, 100.0)],
            [8.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "box" => (
            vec![px(0, "Radius", 1.0, 100.0)],
            [8.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "zoom" => (
            [vec![pct(0, "Amount", 100.0)], centre.to_vec()].concat(),
            [0.2, 0.5, 0.5, 0.0],
            false,
            false,
        ),
        "spin" => (
            [vec![(0, "Angle", 0.0, 90.0, 1.0, "°")], centre.to_vec()].concat(),
            [10.0, 0.5, 0.5, 0.0],
            false,
            false,
        ),
        "perspective" => (
            [vec![pct(0, "Amount", 100.0)], centre.to_vec()].concat(),
            [0.3, 0.5, 0.5, 0.0],
            false,
            false,
        ),
        "perspective-dir" => (
            [
                vec![pct(0, "Amount", 100.0)],
                centre.to_vec(),
                vec![(3, "Angle", -180.0, 180.0, 1.0, "°")],
            ]
            .concat(),
            [0.3, 0.5, 0.5, 0.0],
            false,
            false,
        ),
        "surface" => (
            vec![px(0, "Radius", 1.0, 30.0), pct(1, "Threshold", 100.0)],
            [6.0, 0.1, 0.0, 0.0],
            false,
            false,
        ),
        "motion" => (
            vec![
                (0, "Angle", -180.0, 180.0, 1.0, "°"),
                px(1, "Distance", 0.0, 100.0),
            ],
            [0.0, 20.0, 0.0, 0.0],
            false,
            false,
        ),
        "noise" => (
            vec![pct(0, "Amount", 100.0)],
            [0.2, 0.0, 0.0, 0.0],
            true,
            true,
        ),
        "halftone" => (
            vec![px(0, "Dot size", 2.0, 40.0)],
            [8.0, 0.0, 0.0, 0.0],
            true,
            false,
        ),
        "chromatic" => (
            vec![px(0, "Amount", 0.0, 60.0)],
            [8.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "bloom" => (
            vec![
                pct(0, "Threshold", 100.0),
                px(1, "Size", 1.0, 80.0),
                pct(2, "Strength", 200.0),
            ],
            [0.6, 20.0, 1.0, 0.0],
            false,
            false,
        ),
        "glitch" => (
            vec![pct(0, "Amount", 100.0), px(1, "Block size", 2.0, 80.0)],
            [0.4, 12.0, 0.0, 0.0],
            false,
            true,
        ),
        "lens" => (
            vec![
                px(0, "Radius", 1.0, 100.0),
                pct(1, "Highlights", 100.0),
                (2, "Blades", 0.0, 8.0, 1.0, ""),
            ],
            [10.0, 0.5, 0.0, 0.0],
            false,
            false,
        ),
        "unsharp" => (
            vec![
                pct(0, "Amount", 500.0),
                px(1, "Radius", 1.0, 50.0),
                pct(2, "Threshold", 50.0),
            ],
            [1.0, 3.0, 0.02, 0.0],
            false,
            false,
        ),
        "median" => (
            vec![px(0, "Radius", 1.0, 20.0)],
            [2.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "highpass" => (
            vec![px(0, "Radius", 1.0, 100.0)],
            [6.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "emboss" => (
            vec![
                (0, "Angle", -180.0, 180.0, 1.0, "°"),
                px(1, "Height", 1.0, 20.0),
                pct(2, "Amount", 500.0),
            ],
            [135.0, 2.0, 2.0, 0.0],
            false,
            false,
        ),
        "pixelate" => (
            vec![px(0, "Cell size", 2.0, 200.0)],
            [12.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "oil" => (
            vec![px(0, "Brush size", 1.0, 30.0)],
            [5.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "edges" => (
            vec![pct(0, "Amount", 400.0)],
            [1.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "clouds" => (
            vec![px(0, "Size", 4.0, 1000.0), (1, "Detail", 1.0, 8.0, 1.0, "")],
            [200.0, 6.0, 0.0, 0.0],
            false,
            true,
        ),
        "lens-distort" => (
            [vec![(0, "Amount", -1.0, 1.0, 100.0, "%")], centre.to_vec()].concat(),
            [0.3, 0.5, 0.5, 0.0],
            false,
            false,
        ),
        "displace" => (
            vec![px(0, "Amount", 0.0, 200.0), px(1, "Size", 4.0, 500.0)],
            [20.0, 80.0, 0.0, 0.0],
            false,
            true,
        ),
        "vignette" => (
            vec![
                pct(0, "Amount", 100.0),
                pct(1, "Size", 100.0),
                pct(2, "Softness", 100.0),
            ],
            [0.6, 0.4, 0.5, 0.0],
            false,
            false,
        ),
        "posterize" => (
            vec![(0, "Levels", 2.0, 32.0, 1.0, "")],
            [4.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "threshold" => (
            vec![pct(0, "Level", 100.0)],
            [0.5, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "invert" => (
            vec![pct(0, "Amount", 100.0)],
            [1.0, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        "colour-alpha" => (
            vec![
                pct(0, "Threshold", 100.0),
                pct(1, "Red", 100.0),
                pct(2, "Green", 100.0),
                (3, "Blue", 0.0, 1.0, 100.0, "%"),
            ],
            [0.05, 1.0, 1.0, 1.0],
            false,
            false,
        ),
        "remove-white" => (
            vec![pct(0, "Threshold", 100.0)],
            [0.05, 0.0, 0.0, 0.0],
            false,
            false,
        ),
        _ => (
            vec![pct(0, "Amount", 300.0), px(1, "Radius", 1.0, 20.0)],
            [1.0, 3.0, 0.0, 0.0],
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
    /// a gradient map (of [`MAPS`]), or none; or its own stops (the gradient editor's)
    pub map: Option<usize>,
    pub map_ramp: Option<brush::gradient::Ramp>,
    /// the gradient editor's own state
    pub map_edit: crate::shell::gradient_ui::RampEdit,
    /// colour balance: shadows, midtones, highlights, each towards red, green, blue (−1…1);
    /// the range being changed; whether the lightness is kept
    pub balance: [[f32; 3]; 3],
    pub balance_range: usize,
    pub keep_light: bool,
    /// a filter (of [`FILTERS`]) and its settings
    pub filter: usize,
    /// a filter plugin picked instead (its id; #970): its settings are `fa`
    pub plugin: Option<String>,
    pub fa: [f32; 4],
    pub mono: bool,
    pub seed: u32,
    /// the curve point being dragged (the editor's)
    pub curve_drag: Option<usize>,
    /// painted on: the change shows only where the brush (or the Eraser, taking it back)
    /// paints, then Apply keeps it
    pub paint: bool,
    /// an adjustment layer being made or changed (its id): its settings change live and
    /// are kept with it, not put into the pixels
    pub layer: Option<u32>,
    /// it was made just now (Cancel takes it away again)
    pub fresh: bool,
    /// its settings as they were (Cancel puts them back)
    pub before: String,
    /// opened on one adjustment from the Adjustments list (#1149): its name, and only its
    /// controls shown (no kinds, no other filters)
    pub single: Option<String>,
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
            map_ramp: None,
            map_edit: Default::default(),
            balance: [[0.0; 3]; 3],
            balance_range: 1,
            keep_light: true,
            filter: 0,
            plugin: None,
            fa: filter_info(FILTERS[0].0).1,
            mono: false,
            seed: 1,
            curve_drag: None,
            paint: false,
            layer: None,
            fresh: false,
            before: String::new(),
            single: None,
        }
    }
}

/// What a preview is worked out from: a colour adjustment, or a filter.
#[derive(Debug, Clone, PartialEq)]
enum Work {
    Colour(Box<ColourAdjust>),
    Filter(Filter),
    /// a filter plugin (its id) with its settings: on the GPU, at once
    Plugin(String, [f32; 4]),
}

impl AdjustUi {
    /// The engine's work for these settings (the colour picked: for Recolour).
    fn work(&self, colour: [f32; 4]) -> Work {
        if self.kind == FILTER_KIND
            && let Some(id) = &self.plugin
        {
            return Work::Plugin(id.clone(), self.fa);
        }
        if self.kind == FILTER_KIND {
            let kind = FILTERS[self.filter.min(FILTERS.len() - 1)].0;
            if let Some(f) = Filter::from_parts(kind, self.fa, self.mono, self.seed) {
                return Work::Filter(f);
            }
        }
        let mut a = super::files::spec::colour_adjust(&self.spec().to_string());
        a.blur = if self.kind == 0 { self.blur } else { 0.0 };
        if self.kind == 0 && self.recolour {
            a.recolour = Some([colour[0], colour[1], colour[2]]);
        }
        Work::Colour(Box::new(a))
    }

    /// The settings as the current app's AdjustSpec (what an adjustment layer keeps): the
    /// colour settings, and what the kind adds to them.
    pub fn spec(&self) -> serde_json::Value {
        let pts = |c: &Vec<(f32, f32)>| c.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>();
        // (Colour balance is the change on its own: the Colour tab's sliders, set before and
        // not on show, don't come with it, so a Photoshop file keeps it editable)
        let colour = |v: f32| if self.kind == BALANCE { 0.0 } else { v };
        let mut spec = json!({
            "hue": colour(self.hue),
            "saturation": colour(self.saturation),
            "brightness": colour(self.brightness),
            "contrast": colour(self.contrast),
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
        if self.kind == BALANCE {
            let [sh, mid, hi] = self.balance;
            spec["balance"] = json!({
                "shadows": sh,
                "midtones": mid,
                "highlights": hi,
                "keepLight": self.keep_light,
            });
        }
        if self.kind == 3 {
            if let Some(r) = &self.map_ramp {
                spec["map"] = super::gradients::to_json(r)["stops"].clone();
            } else if let Some(m) = self.map.and_then(|i| MAPS.get(i)) {
                spec["map"] =
                    m.2.iter()
                        .map(|(at, c)| json!({"at": at, "color": c}))
                        .collect();
            }
        }
        spec
    }

    /// The panel on an adjustment layer's settings (`spec`, the current app's AdjustSpec):
    /// its kind the one it has (curves, levels, a gradient map, else colour).
    pub fn of_layer(id: u32, spec: &str) -> AdjustUi {
        let v: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
        let num = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
        let mut ui = AdjustUi {
            hue: num("hue"),
            saturation: num("saturation"),
            brightness: num("brightness"),
            contrast: num("contrast"),
            layer: Some(id),
            before: spec.to_string(),
            ..AdjustUi::default()
        };
        let points = |c: &serde_json::Value| -> Option<Vec<(f32, f32)>> {
            let p: Vec<(f32, f32)> = c
                .as_array()?
                .iter()
                .filter_map(|q| Some((q.get(0)?.as_f64()? as f32, q.get(1)?.as_f64()? as f32)))
                .collect();
            (p.len() >= 2).then_some(p)
        };
        if let Some(c) = v.get("curves").filter(|c| c.is_object()) {
            ui.kind = 1;
            for (i, k) in ["rgb", "r", "g", "b"].iter().enumerate() {
                if let Some(p) = c.get(*k).and_then(points) {
                    ui.curves[i] = p;
                }
            }
        }
        if let Some(l) = v.get("levels").filter(|l| l.is_object()) {
            ui.kind = 2;
            let n = |k: &str, d: f32| {
                l.get(k)
                    .and_then(serde_json::Value::as_f64)
                    .map_or(d, |x| x as f32)
            };
            ui.levels = [
                n("inBlack", 0.0),
                n("inWhite", 1.0),
                n("gamma", 1.0),
                n("outBlack", 0.0),
                n("outWhite", 1.0),
            ];
        }
        if let Some((b, keep)) = v.get("balance").and_then(super::files::spec::balance_of) {
            ui.kind = BALANCE;
            ui.balance = [b.shadows, b.midtones, b.highlights];
            ui.keep_light = keep;
        }
        if let Some(m) = v.get("map").and_then(serde_json::Value::as_array) {
            ui.kind = 3;
            let stops: Vec<(f32, String)> = m
                .iter()
                .filter_map(|q| {
                    Some((
                        q.get("at")?.as_f64()? as f32,
                        q.get("color")?.as_str()?.to_lowercase(),
                    ))
                })
                .collect();
            ui.map = MAPS.iter().position(|(_, _, st)| {
                st.len() == stops.len()
                    && m.iter().all(|q| q.get("mid").is_none())
                    && st
                        .iter()
                        .zip(&stops)
                        .all(|(a, b)| (a.0 - b.0).abs() < 1e-3 && a.1.to_lowercase() == b.1)
            });
            // (stops of its own: kept as they are)
            if ui.map.is_none() {
                ui.map_ramp = super::gradients::from_json(&json!({ "stops": m }));
            }
        }
        ui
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
    /// an adjustment layer's settings as last shown
    layer_spec: Option<String>,
    /// drag to adjust: where the drag began (canvas x) and the filter's settings then
    drag: Option<(f32, [f32; 4])>,
    /// a press on the canvas while the panel is open: where it began, and whether it moved
    /// (a tap applies and closes the panel, #1138)
    tap: Option<((f32, f32), bool)>,
    /// painted on: the change worked out for the whole layer, and where it's been painted
    /// (a painter of its own: its layer's coverage is how much shows)
    adjusted: Option<brush::AdjustTiles>,
    mask: Option<brush::Painter>,
    /// the stroke painting it on: its brush, the last point's time, how far its paint
    /// reaches from the pen, where the pen last was
    painting: Option<(hokusai::Brush, u32, f32, (f32, f32))>,
    /// painted on when last seen
    paint_was: bool,
    /// colour changes and blurs worked out on the GPU (none: on the CPU; made on first use,
    /// let go of with the session)
    gpu: Option<krayumi_gpu::Adjuster>,
    /// the GPU couldn't: the CPU from now on (this session)
    gpu_failed: bool,
    /// the filter plugin in use on the GPU (its id), made on first use
    plugin: Option<(String, krayumi_gpu::PluginFilter)>,
}

/// The most canvas pixels a preview is worked out on the GPU for (its buffers are 64 bytes
/// a pixel): bigger canvases stay on the CPU.
const GPU_MOST: u64 = 16 << 20;

/// A colour adjustment's preview worked out on the GPU, at once (a 4K blur in a few frames,
/// where the CPU takes up to most of a second). None where there's no GPU or it can't.
fn on_gpu(
    e: &mut Engine,
    src: &brush::AdjustSource,
    a: &ColourAdjust,
) -> Option<brush::AdjustTiles> {
    if e.adjusting.gpu_failed {
        return None;
    }
    let gpu = e.gpu_link.as_ref()?.gpu.clone();
    if u64::from(e.painter.width()) * u64::from(e.painter.height()) > GPU_MOST {
        return None;
    }
    let out = gpu_run(
        &gpu,
        &mut e.adjusting.gpu,
        src,
        (e.painter.width(), e.painter.height()),
        a,
    );
    if out.is_err() {
        e.adjusting.gpu_failed = true;
        e.adjusting.gpu = None;
    }
    out.ok()
}

/// The GPU's work for `a`, from the layer in `src` (sent up when it's another).
fn gpu_run(
    gpu: &krayumi_gpu::Gpu,
    slot: &mut Option<krayumi_gpu::Adjuster>,
    src: &brush::AdjustSource,
    (w, h): (u32, u32),
    a: &ColourAdjust,
) -> Result<brush::AdjustTiles, krayumi_gpu::Error> {
    if slot.is_none() {
        *slot = Some(krayumi_gpu::Adjuster::new(gpu, brush::srgb_table())?);
    }
    let adj = slot
        .as_mut()
        .ok_or(krayumi_gpu::Error::Missing("the adjuster"))?;
    if !adj.has_source(src.key()) {
        adj.set_source(gpu, src.key(), w, h, &src.canvas_pixels())?;
    }
    adj.run_with(gpu, &gpu_job(a), |px| src.from_canvas(px))
}

/// A colour adjustment as the GPU's settings.
fn gpu_job(a: &ColourAdjust) -> krayumi_gpu::AdjustJob<'_> {
    krayumi_gpu::AdjustJob {
        blur_radius: a.box_radius(),
        colour: a.recolours(),
        hue: a.hue,
        saturation: a.saturation,
        brightness: a.brightness,
        contrast: a.contrast,
        recolour: a.recolour,
        tone: a.tone.as_ref(),
        balance: a.balance.as_ref().map(|(t, k)| (t, *k)),
        map: a.map.as_ref(),
    }
}

/// Paint it on: the pen on the canvas paints where the change shows (the brush, with its
/// size, pressure and texture; the Eraser takes it back). True if the pointer was taken.
pub fn paint(e: &mut Engine, s: &mut State, phase: super::Phase, p: super::Sample) -> bool {
    let Some(ui) = s.adjust.as_ref() else {
        return false;
    };
    if !ui.paint || ui.layer.is_some() {
        return false;
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    if phase == super::Phase::Down {
        // (the Brush or the Eraser as they're set; any other tool paints with the Brush's,
        // and its size)
        let tool = s.tool;
        if !matches!(tool, crate::state::Tool::Brush | crate::state::Tool::Eraser) {
            s.tool = crate::state::Tool::Brush;
        }
        let b = Engine::brush(s);
        let reach = s.brush_px() * 1.5 + 8.0;
        s.tool = tool;
        let Some(b) = b else {
            return true;
        };
        let m = e
            .adjusting
            .mask
            .get_or_insert_with(|| brush::Painter::new(w, h));
        // (a stroke whose pen-up never came: ended first)
        if let Some((old, _, _, _)) = e.adjusting.painting.take() {
            m.end_stroke(&old);
        }
        if m.begin_stroke() {
            e.adjusting.painting = Some((b, p.ms, reach, (p.x, p.y)));
        }
    }
    let Some((b, last, reach, from)) = e.adjusting.painting.as_mut() else {
        return true;
    };
    let (reach, at0) = (*reach, *from);
    *from = (p.x, p.y);
    let dt = (p.ms.wrapping_sub(*last) as i32).max(0) as f64 / 1000.0;
    *last = p.ms;
    let Some(m) = e.adjusting.mask.as_mut() else {
        return true;
    };
    m.stroke_to(b, p.x, p.y, p.pressure, p.tilt.0, p.tilt.1, dt);
    if phase == super::Phase::Up {
        if let Some((b, _, _, _)) = e.adjusting.painting.take() {
            m.end_stroke(&b);
        }
        crate::shell::tour::did(s, "adjust:painted");
    }
    // (the change shown where it was painted: the tiles the mask's paint reached since the
    // last point, and those round the pen's path, however far it went)
    if let Some(a) = &e.adjusting.adjusted
        && let Some(m) = e.adjusting.mask.as_mut()
    {
        m.flush();
        let mut keys: std::collections::HashSet<(i32, i32)> =
            m.take_changed_keys().into_iter().collect();
        let r = reach as i64;
        let t = hokusai::TILE_SIZE as i64;
        let (lx, ly) = (at0.0.min(p.x) as i64, at0.1.min(p.y) as i64);
        let (hx, hy) = (at0.0.max(p.x) as i64, at0.1.max(p.y) as i64);
        let (x0, y0) = ((lx - r).div_euclid(t), (ly - r).div_euclid(t));
        let (x1, y1) = ((hx + r).div_euclid(t), (hy + r).div_euclid(t));
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                if tx >= 0 && ty >= 0 && tx * t < w as i64 && ty * t < h as i64 {
                    keys.insert((tx as i32, ty as i32));
                }
            }
        }
        let keys: Vec<(i32, i32)> = keys.into_iter().collect();
        e.painter.adjust_reveal(a, m, Some(&keys));
    }
    true
}

/// How much of the canvas's width a drag takes to sweep a filter's main setting end to end.
pub const DRAG_SPAN: f32 = 0.5;

/// Drag to adjust (Procreate's drag-to-blur): with the Filters part open on the layer's
/// pixels, a drag across the canvas sets the filter's main setting (right: more, left:
/// less) and paints nothing. True if the pointer was taken for it.
pub fn drag(e: &mut Engine, s: &mut State, phase: super::Phase, x: f32) -> bool {
    let Some(ui) = s.adjust.as_mut() else {
        e.adjusting.drag = None;
        return false;
    };
    // (a plugin's settings are its sliders')
    if ui.kind != FILTER_KIND || ui.layer.is_some() || ui.plugin.is_some() {
        return false;
    }
    if phase == super::Phase::Down {
        e.adjusting.drag = Some((x, ui.fa));
    }
    let Some((x0, from)) = e.adjusting.drag else {
        return false;
    };
    let kind = FILTERS[ui.filter.min(FILTERS.len() - 1)].0;
    if let Some(&(k, _, min, max, _, _)) = filter_info(kind).0.first() {
        let span = (e.painter.width() as f32 * DRAG_SPAN).max(1.0);
        ui.fa = from;
        ui.fa[k] = (from[k] + (x - x0) / span * (max - min)).clamp(min, max);
    }
    if phase == super::Phase::Up {
        e.adjusting.drag = None;
    }
    true
}

/// A press on the canvas while the panel is open on the layer's pixels (#1138): a tap
/// applies the adjustment and closes the panel; a drag with a filter open sets it (drag to
/// adjust); nothing paints under the panel. True if the pointer was taken. (Painting it on
/// is [`paint`]'s, before this.)
pub fn canvas_press(e: &mut Engine, s: &mut State, phase: super::Phase, at: (f32, f32)) -> bool {
    let Some(ui) = s.adjust.as_ref() else {
        e.adjusting.tap = None;
        return false;
    };
    if ui.layer.is_some() {
        return drag(e, s, phase, at.0);
    }
    let far = 6.0 / s.view.zoom.max(1e-3);
    match phase {
        super::Phase::Down => e.adjusting.tap = Some((at, false)),
        super::Phase::Move => {
            if let Some((p0, moved)) = e.adjusting.tap.as_mut()
                && (at.0 - p0.0).hypot(at.1 - p0.1) > far
            {
                *moved = true;
            }
        }
        super::Phase::Up => {
            if let Some((p0, moved)) = e.adjusting.tap.take()
                && !moved
                && (at.0 - p0.0).hypot(at.1 - p0.1) <= far
            {
                e.adjusting.drag = None;
                s.actions.push(crate::state::Action::Other(APPLY.into()));
                return true;
            }
        }
    }
    drag(e, s, phase, at.0);
    true
}

/// "Adjust the layer: plugin:<id>": the panel on one of the filter plugins.
pub const PLUGIN: &str = "plugin:";

/// A kind's name in the Adjustments list (#1149: the standard names).
pub fn kind_title(k: usize) -> &'static str {
    match k {
        0 => "Hue, saturation, brightness",
        k => KINDS.get(k).copied().unwrap_or("Adjust"),
    }
}

/// Ctrl+U: the panel opens on the active layer (it's put back if the panel was open).
pub const OPEN: &str = "Adjust the layer";
/// A new adjustment layer above the active one, the panel open on it.
pub const NEW_LAYER: &str = "New adjustment layer";
/// The panel on the active layer, an adjustment layer.
pub const CHANGE_LAYER: &str = "Change the adjustment";
pub const APPLY: &str = "Adjust: apply";
pub const CANCEL: &str = "Adjust: cancel";

/// The panel's actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    // "Adjust the layer: Curves" / "…: gaussian" (the command palette's): the panel opens on
    // that kind, or on that filter
    if let Some(what) = name.strip_prefix(OPEN).and_then(|r| r.strip_prefix(": ")) {
        let kind = KINDS.iter().position(|k| *k == what);
        let filter = FILTERS.iter().position(|(id, _)| *id == what);
        // (a filter plugin, #970: "plugin:<its id>")
        let plugin = what.strip_prefix(PLUGIN).and_then(|id| {
            crate::plugins::filters_on(&s.settings)
                .into_iter()
                .find(|p| p.manifest.id == id)
        });
        if kind.is_none() && filter.is_none() && plugin.is_none() {
            return false;
        }
        let filter_like = filter.is_some() || plugin.is_some();
        // (open already: it switches to it; on an adjustment layer, a filter needs the
        // pixels, so the panel opens again on the layer)
        let on_layer = s.adjust.as_ref().is_some_and(|u| u.layer.is_some());
        if s.adjust.is_none() || (on_layer && filter_like) {
            if s.adjust.is_some() {
                apply(e, s, OPEN);
            }
            apply(e, s, OPEN);
        }
        if let Some(ui) = s.adjust.as_mut() {
            if let Some(k) = kind {
                ui.kind = k;
            } else if let Some(i) = filter {
                ui.kind = FILTER_KIND;
                ui.filter = i;
                ui.plugin = None;
                ui.fa = filter_info(FILTERS[i].0).1;
            } else if let Some(p) = &plugin {
                ui.kind = FILTER_KIND;
                ui.plugin = Some(p.manifest.id.clone());
                ui.fa = p.defaults();
            }
            // (just this one's controls, under its own name)
            ui.single = Some(match (kind, filter, &plugin) {
                (Some(k), ..) => kind_title(k).to_string(),
                (_, Some(i), _) => FILTERS[i].1.to_string(),
                (.., Some(p)) => p.manifest.name.clone(),
                _ => String::new(),
            });
        }
        return true;
    }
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
            // (the layer's pixels whole first: a GPU stroke's last tiles still on their
            // way would be missing from what the panel adjusts and shows, #1138)
            e.gpu_late_now();
            if !e.painter.adjust_begin() {
                s.project.note =
                    "This layer can't be adjusted (locked, hidden or an adjustment layer).".into();
                return true;
            }
            e.adjusting = Adjusting::default();
            s.adjust = Some(AdjustUi::default());
        }
        NEW_LAYER => {
            if s.adjust.is_some() {
                cancel(e, s);
            }
            super::tools::apply(
                e,
                s,
                &crate::state::Action::Other("Transform: commit".into()),
            );
            let id = e.painter.add_adjustment_layer(
                "Adjustment",
                super::files::spec::colour_adjust("{}"),
                "{}",
            );
            if id == 0 {
                s.project.note = "No more layers can be added.".into();
                return true;
            }
            super::frames::sync(e, s);
            e.adjusting = Adjusting::default();
            s.adjust = Some(AdjustUi {
                fresh: true,
                ..AdjustUi::of_layer(id, "{}")
            });
        }
        CHANGE_LAYER => {
            if s.adjust.is_some() {
                cancel(e, s);
            }
            // (the interface's active layer: a click on one makes it so before the painter's)
            let id = s
                .sheet
                .tracks
                .get(s.active_layer)
                .map_or(e.painter.active_layer(), |t| t.layer);
            let spec = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == id && l.props.adjust.is_some())
                .map(|l| l.props.adjust_spec.clone());
            let Some(spec) = spec else {
                return true;
            };
            e.adjusting = Adjusting::default();
            s.adjust = Some(AdjustUi::of_layer(id, &spec));
        }
        APPLY if s.adjust.as_ref().is_some_and(|u| u.layer.is_some()) => {
            let Some(ui) = s.adjust.take() else {
                return false;
            };
            let Some(id) = ui.layer else {
                return false;
            };
            let spec = ui.spec().to_string();
            e.painter
                .adjustment_preview(id, super::files::spec::colour_adjust(&spec), &spec);
            let changed = e.painter.adjustment_commit();
            // (made just now: one step with its making)
            if ui.fresh && changed {
                e.painter.join_last_edits();
            }
            e.adjusting = Adjusting::default();
        }
        APPLY => {
            let Some(ui) = s.adjust.take() else {
                return true;
            };
            // (recording an action: this step goes in it)
            if let Some(rec) = s.actions_rec.as_mut()
                && rec.len() < super::actions::MAX_STEPS
                && let Some(step) = super::actions::step_of(&ui, s.colour)
            {
                rec.push(step);
            }
            // the newest settings shown before they're kept (worked out here if they aren't);
            // painted on: shown where it was painted
            let w = ui.work(s.colour);
            if e.adjusting.shown.as_ref() != Some(&w)
                && let Some(src) = e.painter.adjust_source()
            {
                let t = match &w {
                    Work::Plugin(id, p) => match plugin_tiles(e, &s.settings, &src, id, *p) {
                        Ok(t) => t,
                        Err(why) => {
                            let id = id.clone();
                            e.painter.adjust_cancel();
                            plugin_failed(e, s, &id, &why);
                            e.adjusting = Adjusting::default();
                            return true;
                        }
                    },
                    _ => run(&src, &w),
                };
                if ui.paint {
                    e.adjusting.adjusted = Some(t);
                } else {
                    e.painter.adjust_show_tiles(t);
                }
            }
            if ui.paint {
                match (&e.adjusting.adjusted, &e.adjusting.mask) {
                    (Some(a), Some(m)) => e.painter.adjust_reveal(a, m, None),
                    // (nothing painted: nothing changes)
                    _ => {
                        e.painter.adjust_cancel();
                        e.adjusting = Adjusting::default();
                        return true;
                    }
                }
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
    let ui = s.adjust.take();
    e.adjusting = Adjusting::default();
    if let Some(ui) = ui
        && let Some(id) = ui.layer
    {
        // its settings as they were (no step), and one made just now taken away again
        e.painter.adjustment_preview(
            id,
            super::files::spec::colour_adjust(&ui.before),
            &ui.before,
        );
        e.painter.adjustment_commit();
        if ui.fresh {
            super::frames::history::undo(e, s);
        }
        return;
    }
    e.painter.adjust_cancel();
}

fn run(src: &brush::AdjustSource, w: &Work) -> brush::AdjustTiles {
    match w {
        Work::Colour(a) => src.colour(a),
        Work::Filter(f) => src.filter(f),
        // (a plugin runs on the GPU, in `plugin_tiles`: never here; unchanged if it were)
        Work::Plugin(..) => src.colour(&ColourAdjust::default()),
    }
}

/// A filter plugin over the layer in `src`, on the GPU (sandboxed: `krayumi-plugins`).
/// An error says why, and the caller switches the plugin off. While it runs its id is on
/// disk: if Krayumi closes in it, the next start is in safe mode, every plugin off.
fn plugin_tiles(
    e: &mut Engine,
    settings: &crate::settings::Settings,
    src: &brush::AdjustSource,
    id: &str,
    p: [f32; 4],
) -> Result<brush::AdjustTiles, String> {
    crate::plugins::running(id);
    let r = plugin_tiles_now(e, settings, src, id, p);
    crate::plugins::done_running();
    r
}

fn plugin_tiles_now(
    e: &mut Engine,
    settings: &crate::settings::Settings,
    src: &brush::AdjustSource,
    id: &str,
    p: [f32; 4],
) -> Result<brush::AdjustTiles, String> {
    let plugin = crate::plugins::on_by_id(id, settings)
        .ok_or_else(|| "That plugin is switched off.".to_string())?;
    let gpu = e
        .gpu_link
        .as_ref()
        .map(|l| l.gpu.clone())
        .ok_or_else(|| "Filter plugins need the GPU.".to_string())?;
    let (w, h) = (e.painter.width(), e.painter.height());
    if e.adjusting
        .plugin
        .as_ref()
        .is_none_or(|(have, _)| have != id)
    {
        e.adjusting.plugin = None;
        let words = crate::plugins::compiled(&plugin)?;
        let entry = std::ffi::CString::new(krayumi_plugins::ENTRY).map_err(|e| e.to_string())?;
        let f = krayumi_gpu::PluginFilter::new(&gpu, &words, &entry)
            .map_err(|e| format!("it couldn't start on the GPU ({e})"))?;
        e.adjusting.plugin = Some((id.to_string(), f));
    }
    let Some((_, f)) = e.adjusting.plugin.as_mut() else {
        return Err("it couldn't start on the GPU".into());
    };
    let t0 = Instant::now();
    let input = crate::plugins::to_straight(&src.canvas_pixels());
    let out = f
        .run(&gpu, w, h, p, &input)
        .map_err(|e| format!("it failed on the GPU ({e})"))?;
    let took = t0.elapsed();
    if took > crate::plugins::TOO_LONG {
        return Err(format!("it took too long ({:.1} s)", took.as_secs_f32()));
    }
    Ok(src.from_canvas(&crate::plugins::from_straight(&out)))
}

/// A plugin that failed: switched off, said why, and the panel back on a built-in filter.
fn plugin_failed(e: &mut Engine, s: &mut State, id: &str, why: &str) {
    let name = crate::plugins::on_by_id(id, &s.settings)
        .map_or_else(|| "The plugin".to_string(), |p| p.manifest.name);
    crate::plugins::switch_off(id, &mut s.settings);
    crate::settings::save(&s.settings);
    e.adjusting.plugin = None;
    if let Some(ui) = s.adjust.as_mut() {
        ui.plugin = None;
        ui.fa = filter_info(FILTERS[ui.filter.min(FILTERS.len() - 1)].0).1;
    }
    s.project.note = format!("{name} was switched off: {why}. Your work is as it was.");
}

/// Each frame: a preview finished is shown; settings changed since are sent to be worked
/// out (one at a time). Whether the picture changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = &s.adjust else {
        return false;
    };
    // an adjustment layer: its settings change live (the compositor applies them)
    if let Some(id) = ui.layer {
        let spec = ui.spec().to_string();
        if e.adjusting.layer_spec.as_deref() == Some(spec.as_str()) {
            return false;
        }
        e.painter
            .adjustment_preview(id, super::files::spec::colour_adjust(&spec), &spec);
        e.adjusting.layer_spec = Some(spec);
        return true;
    }
    let mut changed = false;
    // (painted on, or off again: what's shown follows)
    if e.adjusting.paint_was != ui.paint {
        e.adjusting.paint_was = ui.paint;
        e.adjusting.shown = None;
        if !ui.paint {
            e.adjusting.adjusted = None;
        }
    }
    let now = ui.work(s.colour);
    // (a filter plugin: on the GPU, at once; one that fails is switched off)
    if e.adjusting.job.is_none()
        && e.adjusting.shown.as_ref() != Some(&now)
        && let Work::Plugin(id, p) = &now
    {
        let Some(src) = e.painter.adjust_source() else {
            return false;
        };
        let (id, p) = (id.clone(), *p);
        match plugin_tiles(e, &s.settings, &src, &id, p) {
            Ok(t) => {
                let (tx, rx) = mpsc::channel();
                let _ = tx.send(t);
                e.adjusting.job = Some((rx, now.clone()));
            }
            Err(why) => {
                plugin_failed(e, s, &id, &why);
                return true;
            }
        }
    }
    let Some(ui) = &s.adjust else {
        return false;
    };
    // (a colour change or blur: on the GPU, at once, where there's one)
    if e.adjusting.job.is_none()
        && e.adjusting.shown.as_ref() != Some(&now)
        && let Work::Colour(a) = &now
        && let Some(src) = e.painter.adjust_source()
        && let Some(t) = {
            let t0 = Instant::now();
            let t = on_gpu(e, &src, a);
            e.adjusting.slowest = e.adjusting.slowest.max(t0.elapsed());
            t
        }
    {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(t);
        e.adjusting.job = Some((rx, now.clone()));
    }
    if let Some((rx, w)) = &e.adjusting.job
        && let Ok(t) = rx.try_recv()
    {
        let w = w.clone();
        if ui.paint {
            // (shown where it's been painted, the rest as it was)
            let m = e
                .adjusting
                .mask
                .get_or_insert_with(|| brush::Painter::new(e.painter.width(), e.painter.height()));
            e.painter.adjust_reveal(&t, m, None);
            e.adjusting.adjusted = Some(t);
        } else {
            e.painter.adjust_show_tiles(t);
        }
        e.adjusting.shown = Some(w);
        e.adjusting.job = None;
        if let Some(t0) = e.adjusting.started.take() {
            e.adjusting.slowest = e.adjusting.slowest.max(t0.elapsed());
        }
        changed = true;
    }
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

#[cfg(test)]
mod paint_tests {
    use super::*;
    use crate::state::{Action, Tool};

    /// S18-T43: an adjustment painted on with the brush shows only where it was painted,
    /// the Eraser takes it back, and Apply keeps it as one undo step.
    #[test]
    fn an_adjustment_is_painted_on_with_the_brush() {
        let mut s = State::demo();
        let mut e = Engine::new(256, 128);
        e.tick(&mut s, Instant::now());
        let a = e.painter.active_layer();
        let red: Vec<u8> = (0..256 * 128).flat_map(|_| [200u8, 30, 30, 255]).collect();
        assert!(e.painter.replace_layer_rgba(a, &red, true));
        let depth = e.painter.undo_depth();
        assert!(e.apply(&mut s, &Action::Other(OPEN.into())));
        {
            let ui = s.adjust.as_mut().unwrap();
            ui.hue = 120.0;
            ui.paint = true;
        }
        // the change worked out (off the thread), nothing painted yet: the layer as it was
        let t = Instant::now();
        while (busy(&e) || e.adjusting.adjusted.is_none()) && t.elapsed() < Duration::from_secs(20)
        {
            e.tick(&mut s, Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        let px = |e: &Engine, x: usize, y: usize| {
            let p = e.painter.layer_rgba(a);
            let i = (y * 256 + x) * 4;
            [p[i], p[i + 1], p[i + 2]]
        };
        assert_eq!(px(&e, 40, 64), [200, 30, 30]);
        // a stroke across the left side with a soft brush
        s.tool = Tool::Brush;
        s.set_brush_px(40.0);
        let smp = |x: f32, ms: u32| super::super::Sample {
            x,
            y: 64.0,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(&mut s, super::super::Phase::Down, smp(10.0, 0));
        for i in 1..=20 {
            e.pointer(
                &mut s,
                super::super::Phase::Move,
                smp(10.0 + i as f32 * 5.0, i * 8),
            );
        }
        // (wherever the mask has paint by now, the change shows, before the pen lifts)
        let m = e.adjusting.mask.as_ref().unwrap();
        let mrgba = m.layer_rgba(m.active_layer());
        let painted: Vec<usize> = (0..256)
            .filter(|x| mrgba[(64 * 256 + x) * 4 + 3] > 40)
            .collect();
        assert!(!painted.is_empty(), "the stroke painted the mask");
        for x in painted {
            let c = px(&e, x, 64);
            assert_ne!(c, [200, 30, 30], "shown at {x} while painting");
        }
        e.pointer(&mut s, super::super::Phase::Up, smp(110.0, 200));
        let left = px(&e, 60, 64);
        assert!(
            left[1] > left[0],
            "painted: the hue turned there ({left:?})"
        );
        assert_eq!(px(&e, 200, 20), [200, 30, 30], "not painted: as it was");
        // the Eraser takes it back where it goes
        s.tool = Tool::Eraser;
        s.set_brush_px(12.0);
        e.pointer(&mut s, super::super::Phase::Down, smp(60.0, 300));
        for i in 1..=4 {
            e.pointer(
                &mut s,
                super::super::Phase::Move,
                smp(60.0 + i as f32, 300 + i * 8),
            );
        }
        e.pointer(&mut s, super::super::Phase::Up, smp(64.0, 400));
        let back = px(&e, 60, 64);
        assert!(back[0] > back[1], "taken back ({back:?})");
        assert!(
            px(&e, 20, 64)[1] > px(&e, 20, 64)[0],
            "the rest of the stroke stays"
        );
        // kept as one step; undone, the layer is as it was
        assert!(e.apply(&mut s, &Action::Other(APPLY.into())));
        assert!(s.adjust.is_none());
        assert_eq!(e.painter.undo_depth(), depth + 1);
        assert!(px(&e, 20, 64)[1] > px(&e, 20, 64)[0]);
        assert!(e.apply(&mut s, &Action::Undo));
        assert_eq!(px(&e, 20, 64), [200, 30, 30]);
    }
}

#[cfg(test)]
mod filter_list_tests {
    use super::*;

    /// S18-T48: an adjustment layer's Colour balance comes back to the panel as it went
    /// out, and the other kinds still come back as theirs (the kinds were renumbered).
    #[test]
    fn colour_balance_settings_go_round_the_panel() {
        let mut ui = AdjustUi {
            kind: BALANCE,
            hue: 30.0,
            keep_light: false,
            ..Default::default()
        };
        ui.balance = [[0.2, -0.1, 0.0], [0.0, 0.5, -0.5], [-1.0, 0.0, 1.0]];
        let spec = ui.spec();
        assert_eq!(
            spec["hue"], 0.0,
            "the hidden Colour sliders don't come along"
        );
        let back = AdjustUi::of_layer(7, &spec.to_string());
        assert_eq!(back.kind, BALANCE);
        assert_eq!(back.balance, ui.balance);
        assert!(!back.keep_light);
        assert_eq!(back.spec()["balance"], spec["balance"]);
        // (out of range and not numbers: kept in range, and Keep lightness on unless off)
        let (b, keep) = crate::shell::engine::files::spec::balance_of(&serde_json::json!({
            "shadows": [3.0, "x", -9.0], "midtones": [], "highlights": null,
        }))
        .unwrap();
        assert_eq!(b.shadows, [1.0, 0.0, -1.0]);
        assert_eq!(b.midtones, [0.0; 3]);
        assert!(keep);
        // the other kinds
        for (kind, key) in [(1, "curves"), (2, "levels"), (3, "map")] {
            let mut u = AdjustUi {
                kind,
                map: Some(0),
                ..Default::default()
            };
            u.curves[0] = vec![(0.0, 0.1), (1.0, 0.9)];
            let s = u.spec();
            assert!(s.get(key).is_some(), "{key}");
            assert_eq!(AdjustUi::of_layer(1, &s.to_string()).kind, kind, "{key}");
        }
        assert_eq!(KINDS[BALANCE], "Colour balance");
        assert_eq!(KINDS[FILTER_KIND], "Filters");
    }

    /// Every filter in the list is one the engine knows, with its starting settings, and
    /// the groups hold the whole list.
    #[test]
    fn filters_parse_and_group() {
        for (id, _) in FILTERS {
            let (_, start, mono, _) = filter_info(id);
            assert!(Filter::from_parts(id, start, mono, 1).is_some(), "{id}");
        }
        let total: usize = FILTER_GROUPS.iter().map(|(_, n)| n).sum();
        assert_eq!(total, FILTERS.len());
        assert_eq!(filter_group(0), (0, 0));
        assert_eq!(filter_group(10), (1, 10));
        assert_eq!(filter_group(FILTERS.len() - 1).0, FILTER_GROUPS.len() - 1);
    }
}

/// S18-T43: the GPU's previews against the CPU's, pixel for pixel: within 8 of the 32768
/// steps a channel has (a sixteenth of one 8-bit level; the GPU rounds its sums and powers
/// its own way, and a blur's rounding carries through the colour changes after it). Needs a GPU:
/// skipped without one (as on CI).
#[cfg(test)]
mod gpu_tests {
    use super::*;

    /// Not multiples of 64 (cut tiles); soft edges, see-through parts and empty ones.
    const W: u32 = 300;
    const H: u32 = 170;

    fn gpu() -> Option<krayumi_gpu::Gpu> {
        match krayumi_gpu::Gpu::new() {
            Ok(g) => Some(g),
            Err(err) => {
                eprintln!("skipped: no GPU ({err})");
                None
            }
        }
    }

    fn picture() -> Vec<u8> {
        let mut px = vec![0u8; (W * H * 4) as usize];
        for y in 0..H {
            for x in 0..W {
                let i = ((y * W + x) * 4) as usize;
                if x > 250 || (y > 140 && x < 60) {
                    continue;
                }
                px[i] = (x * 255 / W) as u8;
                px[i + 1] = (y * 255 / H) as u8;
                px[i + 2] = ((x * 7 + y * 13) % 256) as u8;
                px[i + 3] = if (x / 20 + y / 20) % 3 == 0 {
                    (40 + (x % 200)) as u8
                } else {
                    255
                };
            }
        }
        px
    }

    fn worst(a: &brush::AdjustTiles, b: &brush::AdjustTiles) -> (u16, (i64, i64)) {
        let mut most = (0, (0, 0));
        for y in -2..H as i64 + 2 {
            for x in -2..W as i64 + 2 {
                let (p, q) = (a.pixel(x, y), b.pixel(x, y));
                for k in 0..4 {
                    let d = p[k].abs_diff(q[k]);
                    if d > most.0 {
                        most = (d, (x, y));
                    }
                }
            }
        }
        most
    }

    /// (Without a GPU too:) a whole-canvas result made the preview is the CPU's own, tile
    /// for tile, edges and empty parts included.
    #[test]
    fn a_canvas_worked_out_elsewhere_is_the_same_preview() {
        let mut p = brush::Painter::new(W, H);
        p.add_image_layer("Picture", &picture());
        assert!(p.adjust_begin());
        let src = p.adjust_source().unwrap();
        let a = ColourAdjust {
            blur: 8.0,
            hue: 30.0,
            ..Default::default()
        };
        let cpu = src.colour(&a);
        let px: Vec<[u16; 4]> = (0..H as i64)
            .flat_map(|y| (0..W as i64).map(move |x| (x, y)))
            .map(|(x, y)| cpu.pixel(x, y))
            .collect();
        assert_eq!(worst(&cpu, &src.from_canvas(&px)).0, 0);
        // a canvas of another size: the layer as it was
        let same = src.from_canvas(&px[1..]);
        assert_eq!(
            same.pixel(10, 10),
            src.colour(&ColourAdjust::default()).pixel(10, 10)
        );
    }

    #[test]
    fn the_gpu_previews_as_the_cpu_does() {
        let Some(gpu) = gpu() else { return };
        let mut p = brush::Painter::new(W, H);
        let id = p.add_image_layer("Picture", &picture());
        assert!(id != 0);
        assert!(p.adjust_begin());
        let src = p.adjust_source().unwrap();
        let mut tone = [[0u8; 256]; 3];
        for (k, t) in tone.iter_mut().enumerate() {
            for (i, v) in t.iter_mut().enumerate() {
                *v = ((i as f32 / 255.0).powf(0.6 + 0.3 * k as f32) * 255.0) as u8;
            }
        }
        let balance = brush::adjust::Balance {
            shadows: [0.4, -0.2, 0.0],
            midtones: [0.0, 0.3, -0.5],
            highlights: [-0.3, 0.0, 0.6],
        };
        let tables = brush::adjust::balance_tables(&balance);
        let mut map = [[0u8; 3]; 256];
        for (i, c) in map.iter_mut().enumerate() {
            *c = [i as u8, (255 - i) as u8, (i / 2) as u8];
        }
        let cases: Vec<(&str, ColourAdjust)> = vec![
            (
                "blur",
                ColourAdjust {
                    blur: 9.0,
                    ..Default::default()
                },
            ),
            (
                "big blur",
                ColourAdjust {
                    blur: 60.0,
                    ..Default::default()
                },
            ),
            (
                "hue and saturation",
                ColourAdjust {
                    hue: 75.0,
                    saturation: 0.6,
                    ..Default::default()
                },
            ),
            (
                "grey",
                ColourAdjust {
                    saturation: -1.0,
                    ..Default::default()
                },
            ),
            (
                "brightness and contrast",
                ColourAdjust {
                    brightness: 0.3,
                    contrast: 0.5,
                    ..Default::default()
                },
            ),
            (
                "less contrast",
                ColourAdjust {
                    contrast: -0.6,
                    ..Default::default()
                },
            ),
            (
                "curves",
                ColourAdjust {
                    tone: Some(tone),
                    ..Default::default()
                },
            ),
            (
                "colour balance",
                ColourAdjust {
                    balance: Some((tables, true)),
                    ..Default::default()
                },
            ),
            (
                "colour balance, lightness free",
                ColourAdjust {
                    balance: Some((tables, false)),
                    ..Default::default()
                },
            ),
            (
                "gradient map",
                ColourAdjust {
                    map: Some(map),
                    ..Default::default()
                },
            ),
            (
                "recolour",
                ColourAdjust {
                    recolour: Some([0.9, 0.2, 0.4]),
                    ..Default::default()
                },
            ),
            (
                "blur, hue and curves",
                ColourAdjust {
                    blur: 14.0,
                    hue: -40.0,
                    brightness: -0.1,
                    tone: Some(tone),
                    ..Default::default()
                },
            ),
        ];
        let mut slot = None;
        for (name, a) in cases {
            let cpu = src.colour(&a);
            let on = gpu_run(&gpu, &mut slot, &src, (W, H), &a).expect("on the GPU");
            let (d, at) = worst(&cpu, &on);
            assert!(
                d <= 8,
                "{name}: {d} apart at {at:?} (CPU {:?}, GPU {:?})",
                cpu.pixel(at.0, at.1),
                on.pixel(at.0, at.1)
            );
        }
    }

    /// A 4K blur's preview in a few frames, as the slider's dragged (the CPU: up to most of
    /// a second). Timed in release builds only, with room for a busy machine.
    #[test]
    fn a_4k_blur_preview_follows_the_drag() {
        let Some(gpu) = gpu() else { return };
        let (w, h) = (3840u32, 2160u32);
        let mut p = brush::Painter::new(w, h);
        let px: Vec<u8> = (0..w * h)
            .flat_map(|i| [(i % 251) as u8, (i / w % 256) as u8, 90, 255])
            .collect();
        p.add_image_layer("Picture", &px);
        assert!(p.adjust_begin());
        let src = p.adjust_source().unwrap();
        let mut slot = None;
        let a = |r: f32| ColourAdjust {
            blur: r,
            hue: 20.0,
            ..Default::default()
        };
        // (the layer goes up once)
        gpu_run(&gpu, &mut slot, &src, (w, h), &a(10.0)).unwrap();
        let t = Instant::now();
        for r in [12.0, 16.0, 20.0, 24.0, 28.0] {
            gpu_run(&gpu, &mut slot, &src, (w, h), &a(r)).unwrap();
        }
        let each = t.elapsed() / 5;
        eprintln!("a 4K blur preview: {each:?}");
        if !cfg!(debug_assertions) {
            assert!(each < Duration::from_millis(100), "{each:?}");
        }
    }
}
