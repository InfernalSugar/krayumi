//! Fill layers in the app: the fill's settings as the window sets them ([`FillSet`]), as
//! the file keeps them (FORMAT.md, "Fill layers") and as the engine draws them
//! ([`brush::fill::Fill`]); and the window's ticks ([`tick`]): a new fill layer when it
//! opens for one, the layer redrawn live as the settings change, kept (one undo step) or
//! put back when it closes.

use brush::fill::Fill;
use brush::style::PatternKind;
use serde_json::{Value, json};

use super::Engine;
use super::files::load::{colour_hex, hex_colour};
use crate::state::State;

/// What a fill is, as the window's tabs show them.
pub const KINDS: [&str; 3] = ["Colour", "Gradient", "Pattern"];
/// The patterns, as the window shows them.
pub const PATTERNS: [(PatternKind, &str); 4] = [
    (PatternKind::Dots, "Dots"),
    (PatternKind::Stripes, "Stripes"),
    (PatternKind::Checks, "Checks"),
    (PatternKind::Grid, "Grid"),
];

/// A fill's settings, every kind's kept while another is picked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillSet {
    /// 0 colour, 1 gradient, 2 pattern ([`KINDS`])
    pub kind: usize,
    /// the colour; a gradient's first colour; the pattern's colour
    pub colour: [f32; 3],
    /// a gradient's last colour
    pub to: [f32; 3],
    /// degrees, 0 = left to right, 90 = bottom to top
    pub angle: f32,
    pub radial: bool,
    pub pattern: PatternKind,
    /// a pattern's cell, px
    pub scale: f32,
    /// a pattern's back colour (None: see-through)
    pub back: Option<[f32; 3]>,
}

impl Default for FillSet {
    fn default() -> Self {
        FillSet {
            kind: 0,
            colour: [1.0; 3],
            to: [0.0; 3],
            angle: 0.0,
            radial: false,
            pattern: PatternKind::Dots,
            scale: 24.0,
            back: None,
        }
    }
}

fn hex3(c: [f32; 3]) -> String {
    colour_hex([c[0], c[1], c[2], 1.0])
}

fn colour_of(v: &Value, key: &str) -> Option<[f32; 3]> {
    let c = hex_colour(v.get(key)?.as_str()?)?;
    Some([c[0], c[1], c[2]])
}

impl FillSet {
    /// Settings starting from the colour painted with.
    pub fn with_colour(c: [f32; 3]) -> Self {
        FillSet {
            colour: c,
            ..Default::default()
        }
    }

    /// The file's description (FORMAT.md, "Fill layers").
    pub fn spec(&self) -> String {
        let v = match self.kind {
            1 => json!({
                "kind": "gradient",
                "from": hex3(self.colour),
                "to": hex3(self.to),
                "angle": self.angle.round().rem_euclid(360.0),
                "radial": self.radial,
            }),
            2 => json!({
                "kind": "pattern",
                "pattern": self.pattern.as_str(),
                "scale": self.scale.round().clamp(2.0, 400.0),
                "colour": hex3(self.colour),
                "back": self.back.map(hex3),
            }),
            _ => json!({ "kind": "colour", "colour": hex3(self.colour) }),
        };
        v.to_string()
    }

    /// Read a description (None: not a fill's). Missing settings take their defaults.
    pub fn parse(spec: &str) -> Option<FillSet> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let d = FillSet::default();
        let kind = match v.get("kind")?.as_str()? {
            "colour" => 0,
            "gradient" => 1,
            "pattern" => 2,
            _ => return None,
        };
        let num = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| n as f32);
        let colour = if kind == 1 {
            colour_of(&v, "from")
        } else {
            colour_of(&v, "colour")
        };
        Some(FillSet {
            kind,
            colour: colour.unwrap_or(d.colour),
            to: colour_of(&v, "to").unwrap_or(d.to),
            angle: num("angle")
                .filter(|a| a.is_finite())
                .map_or(d.angle, |a| a.rem_euclid(360.0)),
            radial: v.get("radial").and_then(Value::as_bool).unwrap_or(false),
            pattern: v
                .get("pattern")
                .and_then(Value::as_str)
                .and_then(|p| PATTERNS.iter().find(|(k, _)| k.as_str() == p))
                .map_or(d.pattern, |(k, _)| *k),
            scale: num("scale")
                .filter(|s| s.is_finite())
                .map_or(d.scale, |s| s.clamp(2.0, 400.0)),
            back: colour_of(&v, "back"),
        })
    }

    /// What the engine draws.
    pub fn fill(&self) -> Fill {
        match self.kind {
            1 => Fill::Gradient {
                from: self.colour,
                to: self.to,
                angle: self.angle,
                radial: self.radial,
            },
            2 => Fill::Pattern {
                kind: self.pattern,
                scale: self.scale,
                colour: self.colour,
                back: self.back,
            },
            _ => Fill::Colour(self.colour),
        }
    }
}

/// The fill window, each tick: a fill layer made when it opens for a new one, the layer
/// shown with the settings as they change; kept when it closes (one undo step), or put
/// back with Cancel (a new layer goes again).
pub fn tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.fill;
    if w.open {
        if w.layer == 0 {
            let set = w.set;
            let n = e.painter.layers().len() + 1;
            let id = e
                .painter
                .add_fill_layer(&format!("Fill {n}"), &set.fill(), &set.spec());
            if id == 0 {
                w.open = false;
                s.project.note = "No more layers can be added.".into();
                return;
            }
            w.layer = id;
            w.fresh = true;
            w.loaded = true;
            w.name = format!("Fill {n}");
            super::tools::colour::activate(e, s, id);
            super::frames::adopt(e, s, id);
            return;
        }
        let Some(spec) = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == w.layer)
            .map(|l| l.props.fill.clone())
        else {
            w.open = false;
            return;
        };
        if spec.is_empty() {
            // (it became a plain layer meanwhile)
            w.open = false;
            return;
        }
        if !w.loaded {
            w.set = FillSet::parse(&spec).unwrap_or_default();
            w.loaded = true;
            return;
        }
        let now = w.set.spec();
        if now != spec {
            e.painter.fill_preview(w.layer, &w.set.fill(), &now);
        }
        return;
    }
    if w.layer == 0 {
        return;
    }
    let (id, fresh) = (w.layer, w.fresh);
    let cancelled = std::mem::take(&mut w.cancelled);
    w.layer = 0;
    w.fresh = false;
    if cancelled {
        e.painter.fill_cancel();
        if fresh && e.painter.layers().iter().any(|l| l.id == id) {
            // (the new layer was the last step)
            e.painter.undo();
        }
    } else {
        e.painter.fill_commit();
    }
    super::frames::sync(e, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_through_the_file_description_and_back() {
        let sets = [
            FillSet::with_colour([1.0, 0.0, 0.0]),
            FillSet {
                kind: 1,
                colour: [0.0, 0.0, 1.0],
                to: [1.0, 1.0, 0.0],
                angle: 45.0,
                radial: true,
                ..Default::default()
            },
            FillSet {
                kind: 2,
                colour: [0.0, 1.0, 0.0],
                pattern: PatternKind::Grid,
                scale: 16.0,
                back: Some([1.0; 3]),
                ..Default::default()
            },
            FillSet {
                kind: 2,
                pattern: PatternKind::Stripes,
                back: None,
                ..Default::default()
            },
        ];
        for set in sets {
            let back = FillSet::parse(&set.spec()).unwrap();
            assert_eq!(back.spec(), set.spec());
            assert_eq!(back.kind, set.kind);
        }
        let g =
            FillSet::parse(r##"{"kind":"gradient","from":"#ff0000","to":"#0000ff","angle":-90}"##)
                .unwrap();
        assert_eq!(g.angle, 270.0);
        assert!(matches!(g.fill(), Fill::Gradient { radial: false, .. }));
    }

    #[test]
    fn nonsense_is_not_a_fill_and_bad_numbers_take_defaults() {
        assert!(FillSet::parse("").is_none());
        assert!(FillSet::parse("{}").is_none());
        assert!(FillSet::parse(r#"{"kind":"marble"}"#).is_none());
        let p = FillSet::parse(r#"{"kind":"pattern","pattern":"zigzag","scale":99999}"#).unwrap();
        assert_eq!(p.pattern, PatternKind::Dots);
        assert_eq!(p.scale, 400.0);
        assert_eq!(p.back, None);
    }
}
