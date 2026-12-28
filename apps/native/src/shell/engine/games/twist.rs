//! Battle's silly rules: one a round, the same for everyone. What each one does to the
//! canvas is in [`super`] (who may draw, what's refused, where the pen's line comes out).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Twist {
    #[default]
    None,
    /// the pen goes down once
    OneLine,
    /// no undo and no eraser
    NoUndo,
    /// a brush as wide as a hand
    Giant,
    /// only the ellipse tool
    Circles,
    /// lines come out on the other side of the page
    Mirror,
    /// the page is covered while it's drawn on
    Blindfold,
}

/// How wide the giant brush is, canvas px.
pub const GIANT: f32 = 110.0;

impl Twist {
    pub const ALL: [Twist; 6] = [
        Twist::OneLine,
        Twist::NoUndo,
        Twist::Giant,
        Twist::Circles,
        Twist::Mirror,
        Twist::Blindfold,
    ];

    /// The rule, as it's told ("" without one).
    pub fn about(self) -> &'static str {
        match self {
            Twist::None => "",
            Twist::OneLine => "One line: don't lift your pen",
            Twist::NoUndo => "No undo, no eraser",
            Twist::Giant => "Giant brush only",
            Twist::Circles => "Circles only",
            Twist::Mirror => "Mirrored: lines come out on the other side",
            Twist::Blindfold => "Blindfold: you can't see your page",
        }
    }
}
