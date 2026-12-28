//! The fundamentals drills, for both apps (M6-T06, #626): the list (`drills.json`), each
//! drill's seeded target drawn as SVG, the line maths and each round's score.
//!
//! The targets were written for the website first (`apps/web/src/lib/drill*`); this crate
//! draws the very same SVG for the same seed and size (checked against the website's own
//! output in `tests/fixtures`), so a round scores the same in either app.

// (the website's targets use 6.283 and 6.28 where τ would do: kept, so the targets match)
#![allow(clippy::approx_constant)]

pub mod bits;
pub mod edges;
pub mod js;
pub mod lessons;
pub mod precise;
#[cfg(feature = "render")]
pub mod render;
pub mod score;
pub mod svg;
pub mod tell;
mod targets {
    pub mod anime;
    pub mod basics;
    pub mod m8a;
    pub mod m8b;
    pub mod m8c;
    pub mod warm;
}

use serde::{Deserialize, Serialize};

use js::Rng;
use svg::Pt;

/// One round's target.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    /// what the student sees in the target tile
    pub prompt: String,
    /// what their drawing is graded against
    pub answer: String,
    /// marks shown faintly over the canvas (never graded)
    pub guide: Option<String>,
    /// ghosted lines: the two dots to join (canvas px)
    pub segment: Option<(Pt, Pt)>,
    /// angle matching: the line's angle, degrees in [0, 180)
    pub angle: Option<f64>,
    /// line weight: the thick end and the thin end (canvas px)
    pub taper: Option<(Pt, Pt)>,
}

/// Grader weights a drill sets (missing: the fundamentals defaults).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Weights {
    pub placement: f64,
    pub outline: f64,
    pub silhouette: f64,
    pub grid: f64,
    pub tone: f64,
    pub ssim: f64,
    pub line_confidence: f64,
    pub keypoints: f64,
}

/// A score curve's overrides.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Curve {
    pub floor: Option<f64>,
    pub pass: Option<f64>,
    pub gamma: Option<f64>,
}

/// A drill, as the list (`drills.json`) has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drill {
    pub id: String,
    pub name: String,
    /// the feedback rules' skill id (`line_confidence`, `proportions`, …)
    pub skill: String,
    /// lines, ellipses, boxes, shapes, values, figure, reference
    pub kind: String,
    pub blurb: String,
    pub how_to: Vec<String>,
    pub rounds: u32,
    #[serde(default)]
    pub seconds_per_round: Option<u32>,
    /// pen, pencil, marker
    pub brush: String,
    #[serde(default)]
    pub weights: Option<Weights>,
    #[serde(default)]
    pub curve: Option<Curve>,
    #[serde(default)]
    pub blind: bool,
    #[serde(default)]
    pub creative: bool,
    /// shown under its own heading (`anime`)
    #[serde(default)]
    pub category: Option<String>,
}

/// Every drill: the website's (`drills.json`, in its order), then the warm-up's own
/// (`warmups.json`: the native app's, not on the website).
pub fn drills() -> &'static [Drill] {
    static LIST: std::sync::OnceLock<Vec<Drill>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let mut all: Vec<Drill> =
            serde_json::from_str(include_str!("../drills.json")).expect("drills.json");
        let warm: Vec<Drill> =
            serde_json::from_str(include_str!("../warmups.json")).expect("warmups.json");
        all.extend(warm);
        all
    })
}

pub fn drill(id: &str) -> Option<&'static Drill> {
    drills().iter().find(|d| d.id == id)
}

/// The skills' names, in the website's order.
pub const SKILL_NAMES: [(&str, &str); 6] = [
    ("line_confidence", "Line confidence"),
    ("proportions", "Proportions & angles"),
    ("placement", "Placement & measuring"),
    ("outline", "Outlines & seeing"),
    ("silhouette", "Big shapes"),
    ("tone", "Light & dark"),
];

type Gen = fn(&mut Rng, f64, f64) -> Target;

fn generator(id: &str) -> Option<Gen> {
    use targets::basics as b;
    Some(match id {
        "ghosted-lines" => b::ghosted_lines,
        "angle-matching" => b::angle_matching,
        "ellipse-pages" => b::ellipse_pages,
        "block-in-boxes" => b::block_in_boxes,
        "four-corner-marks" => b::four_corner_marks,
        "envelope-shapes" => b::envelope_shapes,
        "silhouette-fill" => b::silhouette_fill,
        "grid-copy" => b::grid_copy,
        "five-step-value-scale" => b::five_step_value_scale,
        "three-value-thumbnail" => b::three_value_thumbnail,
        "head-units" => b::head_units,
        "contour-in-one-minute" | "blind-contour" => b::contour_subject,
        "gesture-30-second" => targets::m8a::gesture_figure,
        "negative-space-shapes" => targets::m8a::negative_space,
        "face-proportion-grid" => targets::m8a::face_proportions,
        "eye-placement" => targets::m8a::anime_eyes,
        "hand-mitten-shapes" => targets::m8a::hand_mitten,
        "animal-bean-construction" => targets::m8a::animal_beans,
        "cube-in-perspective" => targets::m8b::cube_perspective,
        "two-point-boxes" => targets::m8b::two_point_box,
        "ellipse-in-boxes" => targets::m8b::ellipse_in_box,
        "form-shading-spheres" => targets::m8b::shaded_sphere,
        "cast-shadow-blocks" => targets::m8b::cast_shadow_block,
        "hatching-patches" => targets::m8c::hatching_patches,
        "soft-edge-blend" => targets::m8c::soft_blend,
        "thumbnail-composition" => targets::m8c::thirds_thumbnail,
        "atmospheric-layers" => targets::m8c::atmospheric_layers,
        "line-weight-pressure" => targets::m8c::tapered_line,
        "exaggerate-shapes" => targets::m8c::exaggerate_shapes,
        "anime-face-turn" => targets::anime::anime_face_turn,
        "anime-eye-shapes" => targets::anime::anime_eye_shapes,
        "anime-hair-clumps" => targets::anime::anime_hair_clumps,
        "anime-heads-tall" => targets::anime::anime_heads_tall,
        "anime-expressions" => targets::anime::anime_expressions,
        "anime-hands" => targets::anime::anime_hands,
        "warm-squares-angles" => targets::warm::squares_angles,
        "warm-circles" => targets::warm::circles,
        "warm-flow-curves" => targets::warm::flow_curves,
        "warm-hatching" => targets::warm::quick_hatching,
        "warm-scribble-values" => targets::warm::scribble_values,
        _ => return None,
    })
}

/// A drill's target for a seed on a `w` × `h` canvas: the same as the website's.
pub fn target(id: &str, seed: u32, w: f64, h: f64) -> Option<Target> {
    let g = generator(id)?;
    Some(g(&mut Rng::new(seed), w, h))
}
