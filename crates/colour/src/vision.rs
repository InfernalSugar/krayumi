//! How a picture looks to people with colour-blindness (S14-T05): the standard
//! simulation of Machado, Oliveira and Fernandes (2009), a 3 × 3 matrix applied to the
//! colour as light (linear RGB). The "-opia" kinds are a missing cone type (severity 1);
//! the "-anomaly" kinds a weaker one (severity 0.6, a common middle case).
//!
//! Only ever a preview: the app shows the canvas through it, never the drawing or an
//! export. The canvas's shader carries the same numbers (`crates/gpu/shaders/quads.wgsl`).

use crate::{Converter, Mat3};

/// A kind of colour vision to preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Vision {
    #[default]
    Normal,
    /// no red cones
    Protanopia,
    /// no green cones (the most common)
    Deuteranopia,
    /// no blue cones (rare)
    Tritanopia,
    /// weak red cones
    Protanomaly,
    /// weak green cones (the most common of all)
    Deuteranomaly,
    /// weak blue cones
    Tritanomaly,
}

impl Vision {
    /// Every kind, in the order menus list them (Normal first).
    pub const ALL: [Vision; 7] = [
        Vision::Normal,
        Vision::Protanopia,
        Vision::Deuteranopia,
        Vision::Tritanopia,
        Vision::Protanomaly,
        Vision::Deuteranomaly,
        Vision::Tritanomaly,
    ];

    /// Its number for the shader (0 normal, 1–6 as [`Vision::ALL`]).
    pub fn index(self) -> u8 {
        Vision::ALL.iter().position(|v| *v == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> Vision {
        Vision::ALL.get(i as usize).copied().unwrap_or_default()
    }

    /// Its name, as menus show it.
    pub fn label(self) -> &'static str {
        match self {
            Vision::Normal => "Off",
            Vision::Protanopia => "Protanopia (no red)",
            Vision::Deuteranopia => "Deuteranopia (no green)",
            Vision::Tritanopia => "Tritanopia (no blue)",
            Vision::Protanomaly => "Protanomaly (weak red)",
            Vision::Deuteranomaly => "Deuteranomaly (weak green)",
            Vision::Tritanomaly => "Tritanomaly (weak blue)",
        }
    }

    /// A short id (demo scripts, settings).
    pub fn id(self) -> &'static str {
        match self {
            Vision::Normal => "normal",
            Vision::Protanopia => "protanopia",
            Vision::Deuteranopia => "deuteranopia",
            Vision::Tritanopia => "tritanopia",
            Vision::Protanomaly => "protanomaly",
            Vision::Deuteranomaly => "deuteranomaly",
            Vision::Tritanomaly => "tritanomaly",
        }
    }

    pub fn from_id(id: &str) -> Option<Vision> {
        Vision::ALL.into_iter().find(|v| v.id() == id)
    }

    /// The simulation's matrix (linear RGB → linear RGB; rows sum to 1, so greys stay
    /// grey).
    pub fn matrix(self) -> Mat3 {
        match self {
            Vision::Normal => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            Vision::Protanopia => [
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ],
            Vision::Deuteranopia => [
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ],
            Vision::Tritanopia => [
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303900],
            ],
            Vision::Protanomaly => [
                [0.385450, 0.769005, -0.154455],
                [0.100526, 0.829802, 0.069673],
                [-0.007442, -0.022190, 1.029632],
            ],
            Vision::Deuteranomaly => [
                [0.547494, 0.607765, -0.155259],
                [0.181692, 0.781742, 0.036566],
                [-0.010410, 0.027275, 0.983136],
            ],
            Vision::Tritanomaly => [
                [1.104996, -0.046633, -0.058363],
                [-0.032137, 0.971635, 0.060503],
                [0.001336, 0.317922, 0.680742],
            ],
        }
    }

    /// An 8-bit converter showing pixels as this vision sees them.
    pub fn converter(self) -> Converter {
        Converter::from_matrix(self.matrix(), self == Vision::Normal)
    }

    /// Straight-alpha RGBA8 pixels as this vision sees them, in place.
    pub fn simulate_rgba8(self, px: &mut [u8]) {
        self.converter().rgba8(px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greys_stay_grey_and_rows_sum_to_one() {
        for v in Vision::ALL {
            for row in v.matrix() {
                assert!((row.iter().sum::<f64>() - 1.0).abs() < 1e-5, "{v:?}");
            }
            let c = v.converter();
            for g in [0u8, 40, 128, 200, 255] {
                let out = c.rgb8([g, g, g]);
                assert!(out.iter().all(|x| x.abs_diff(g) <= 1), "{v:?} {g}: {out:?}");
            }
            assert_eq!(Vision::from_index(v.index()), v);
            assert_eq!(Vision::from_id(v.id()), Some(v));
        }
    }

    #[test]
    fn red_and_green_come_close_without_red_or_green_cones() {
        // a red and a green of about the same lightness: plainly different normally,
        // much alike to protanopes and deuteranopes, still apart for tritanopes
        let (red, green) = ([200u8, 60, 50], [70u8, 150, 50]);
        let apart = |v: Vision| {
            let c = v.converter();
            let (a, b) = (c.rgb8(red), c.rgb8(green));
            (0..3)
                .map(|i| (a[i] as i32 - b[i] as i32).abs())
                .sum::<i32>()
        };
        let normal = apart(Vision::Normal);
        assert!(apart(Vision::Protanopia) * 10 < normal * 6);
        assert!(apart(Vision::Deuteranopia) * 4 < normal);
        assert!(apart(Vision::Tritanopia) * 10 > normal * 6);
        // the weaker forms sit between
        assert!(apart(Vision::Deuteranomaly) < normal);
        assert!(apart(Vision::Deuteranomaly) > apart(Vision::Deuteranopia));
    }

    #[test]
    fn blue_and_green_come_close_without_blue_cones() {
        let (blue, green) = ([40u8, 120, 220], [40u8, 170, 120]);
        let apart = |v: Vision| {
            let c = v.converter();
            let (a, b) = (c.rgb8(blue), c.rgb8(green));
            (0..3)
                .map(|i| (a[i] as i32 - b[i] as i32).abs())
                .sum::<i32>()
        };
        assert!(apart(Vision::Tritanopia) * 2 < apart(Vision::Normal));
    }
}
