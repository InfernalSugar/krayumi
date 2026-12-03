//! Colours for print (S13-T03): a picture turned into a printer's CMYK through an ICC
//! profile, and back again to show what the print will look like (soft-proofing).
//!
//! Three press profiles come with the app, all CC0 (made by colord from the published
//! characterisation data; their copyright tag reads "free of known copyright restrictions"):
//! FOGRA39 (coated paper, offset, Europe), GRACoL 2006 (coated, US) and SWOP 2006 (web
//! coated, US). A printer's own `.icc` can be used instead.

use std::sync::Arc;

use moxcms::{ColorProfile, DataColorSpace, Layout, RenderingIntent, TransformOptions};

use crate::Space;

/// A print profile that comes with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Fogra39,
    Gracol,
    Swop,
}

impl Press {
    pub const ALL: [Press; 3] = [Press::Fogra39, Press::Gracol, Press::Swop];

    /// The name projects and exports use: `fogra39`, `gracol`, `swop`.
    pub fn id(self) -> &'static str {
        match self {
            Press::Fogra39 => "fogra39",
            Press::Gracol => "gracol",
            Press::Swop => "swop",
        }
    }

    pub fn from_id(id: &str) -> Option<Press> {
        Press::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Press::Fogra39 => "Coated paper, Europe (FOGRA39)",
            Press::Gracol => "Coated paper, US (GRACoL 2006)",
            Press::Swop => "Magazine paper, US (SWOP 2006)",
        }
    }

    /// The profile's bytes.
    pub fn icc(self) -> &'static [u8] {
        match self {
            Press::Fogra39 => include_bytes!("../profiles/FOGRA39L_coated.icc"),
            Press::Gracol => include_bytes!("../profiles/GRACoL_TR006_coated.icc"),
            Press::Swop => include_bytes!("../profiles/SWOP_TR003_coated_3.icc"),
        }
    }
}

/// How colours the press can't print are brought inside what it can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Intent {
    /// the whole picture squeezed in, keeping how colours relate (photos, paintings)
    #[default]
    Perceptual,
    /// colours the press can print stay exactly; the others go to the nearest (flat art)
    Relative,
}

type Executor = Arc<dyn moxcms::TransformExecutor<u8> + Send + Sync>;

/// A press: RGB in a project's space to its CMYK, and back.
pub struct Print {
    icc: Vec<u8>,
    /// the profile's own description (for files that name it)
    pub name: String,
    to_cmyk: Executor,
    to_rgb: Executor,
}

impl Print {
    /// From a CMYK output profile's bytes, for pictures in `space`. Refused: a profile
    /// that isn't CMYK, or can't be read.
    pub fn new(icc: &[u8], space: Space, intent: Intent) -> Result<Print, String> {
        let press = ColorProfile::new_from_slice(icc).map_err(|e| format!("{e:?}"))?;
        if press.color_space != DataColorSpace::Cmyk {
            return Err("that profile isn't a CMYK printer's".into());
        }
        let rgb = match space {
            Space::Srgb => ColorProfile::new_srgb(),
            Space::DisplayP3 => ColorProfile::new_display_p3(),
        };
        let options = TransformOptions {
            rendering_intent: match intent {
                Intent::Perceptual => RenderingIntent::Perceptual,
                Intent::Relative => RenderingIntent::RelativeColorimetric,
            },
            ..TransformOptions::default()
        };
        let to_cmyk = rgb
            .create_transform_8bit(Layout::Rgb, &press, Layout::Rgba, options)
            .map_err(|e| format!("{e:?}"))?;
        let to_rgb = press
            .create_transform_8bit(Layout::Rgba, &rgb, Layout::Rgb, options)
            .map_err(|e| format!("{e:?}"))?;
        let name = description(&press).unwrap_or_else(|| "CMYK".into());
        Ok(Print {
            icc: icc.to_vec(),
            name,
            to_cmyk,
            to_rgb,
        })
    }

    /// A press that comes with the app.
    pub fn press(press: Press, space: Space, intent: Intent) -> Print {
        Print::new(press.icc(), space, intent).expect("the profiles that come with the app work")
    }

    /// The output profile's bytes (what CMYK files carry).
    pub fn icc(&self) -> &[u8] {
        &self.icc
    }

    /// Straight-alpha RGBA8 (in the project's space) as CMYK8, four bytes a pixel, ink
    /// amounts 0–255. See-through pixels go over white paper first (print has no
    /// transparency).
    pub fn to_cmyk(&self, rgba: &[u8]) -> Vec<u8> {
        let rgb = over_white_rgb(rgba);
        let mut out = vec![0u8; rgb.len() / 3 * 4];
        self.to_cmyk
            .transform(&rgb, &mut out)
            .expect("buffers of matching sizes");
        out
    }

    /// RGBA8 as the press would print it, shown in the project's space (soft-proofing):
    /// through CMYK and back. Alpha is kept (the paper shows through as it does now).
    pub fn proof(&self, rgba: &[u8]) -> Vec<u8> {
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut cmyk = vec![0u8; rgb.len() / 3 * 4];
        self.to_cmyk
            .transform(&rgb, &mut cmyk)
            .expect("buffers of matching sizes");
        let mut back = vec![0u8; rgb.len()];
        self.to_rgb
            .transform(&cmyk, &mut back)
            .expect("buffers of matching sizes");
        let mut out = rgba.to_vec();
        for (o, b) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(back.as_chunks::<3>().0)
        {
            o[0] = b[0];
            o[1] = b[1];
            o[2] = b[2];
        }
        out
    }

    /// Which pixels the press can't print as they are (they move more than `tolerance`, in
    /// levels of 0–255, through CMYK and back): a gamut warning. One flag a pixel.
    pub fn out_of_gamut(&self, rgba: &[u8], tolerance: u8) -> Vec<bool> {
        let proofed = self.proof(rgba);
        rgba.as_chunks::<4>()
            .0
            .iter()
            .zip(proofed.as_chunks::<4>().0)
            .map(|(a, b)| a[3] > 0 && (0..3).any(|i| a[i].abs_diff(b[i]) > tolerance))
            .collect()
    }
}

impl Print {
    /// The print preview as a look-up table for the canvas: an `n`×`n`×`n` grid over the
    /// project's RGB (red fastest, then green, then blue; steps of 255/(n−1)), each entry
    /// four bytes: the colour as printed (R, G, B) and 255 where the press can't print it
    /// (moves more than `tolerance` levels), 0 where it can.
    pub fn proof_lut(&self, n: usize, tolerance: u8) -> Vec<u8> {
        let n = n.clamp(2, 65);
        let step = |i: usize| ((i * 255 + (n - 1) / 2) / (n - 1)) as u8;
        let mut grid = Vec::with_capacity(n * n * n * 4);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    grid.extend([step(r), step(g), step(b), 255]);
                }
            }
        }
        let proofed = self.proof(&grid);
        let mut out = Vec::with_capacity(grid.len());
        for (a, p) in grid
            .as_chunks::<4>()
            .0
            .iter()
            .zip(proofed.as_chunks::<4>().0)
        {
            let off = (0..3).any(|i| a[i].abs_diff(p[i]) > tolerance);
            out.extend([p[0], p[1], p[2], if off { 255 } else { 0 }]);
        }
        out
    }
}

fn description(p: &ColorProfile) -> Option<String> {
    match p.description.as_ref()? {
        moxcms::ProfileText::PlainString(s) => Some(s.clone()),
        moxcms::ProfileText::Localizable(v) => v.first().map(|l| l.value.clone()),
        moxcms::ProfileText::Description(d) => Some(d.ascii_string.clone()),
    }
}

/// RGB bytes of straight RGBA8 laid on white.
fn over_white_rgb(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(p: &Print, rgb: [u8; 3]) -> [u8; 4] {
        let c = p.to_cmyk(&[rgb[0], rgb[1], rgb[2], 255]);
        [c[0], c[1], c[2], c[3]]
    }

    #[test]
    fn every_press_reads_and_inks_as_expected() {
        for press in Press::ALL {
            let p = Print::press(press, Space::Srgb, Intent::Perceptual);
            assert!(!p.name.is_empty());
            // white paper: no ink
            assert!(
                ink(&p, [255, 255, 255]).iter().all(|&v| v <= 3),
                "{press:?}"
            );
            // red: magenta and yellow, little cyan
            let r = ink(&p, [255, 0, 0]);
            assert!(r[1] > 180 && r[2] > 180 && r[0] < 40, "{press:?} red {r:?}");
            // black: plenty of black ink
            assert!(ink(&p, [0, 0, 0])[3] > 150, "{press:?}");
            // see-through is paper
            assert!(p.to_cmyk(&[255, 0, 0, 0]).iter().all(|&v| v <= 3));
            assert_eq!(Press::from_id(press.id()), Some(press));
        }
    }

    #[test]
    fn proofing_dulls_what_the_press_cannot_print() {
        let p = Print::press(Press::Fogra39, Space::Srgb, Intent::Perceptual);
        // a mid grey prints near enough; a screen-bright blue doesn't
        let grey = p.proof(&[128, 128, 128, 255]);
        assert!((0..3).all(|i| grey[i].abs_diff(128) <= 8), "{grey:?}");
        let flags = p.out_of_gamut(&[128, 128, 128, 255, 0, 0, 255, 255, 0, 0, 255, 0], 12);
        assert_eq!(flags, vec![false, true, false]);
        // a P3 project's green is further outside than sRGB's
        let srgb = Print::press(Press::Fogra39, Space::Srgb, Intent::Relative);
        let p3 = Print::press(Press::Fogra39, Space::DisplayP3, Intent::Relative);
        let moved = |p: &Print| {
            let b = p.proof(&[0, 255, 0, 255]);
            b[1].abs_diff(255) as u32 + b[0] as u32 + b[2] as u32
        };
        assert!(moved(&p3) >= moved(&srgb));
    }

    #[test]
    fn the_preview_table_matches_proofing() {
        let p = Print::press(Press::Gracol, Space::Srgb, Intent::Perceptual);
        let n = 17;
        let lut = p.proof_lut(n, 12);
        assert_eq!(lut.len(), n * n * n * 4);
        // the corners: white, and blue (index r + n·(g + n·b))
        let at = |r: usize, g: usize, b: usize| &lut[((b * n + g) * n + r) * 4..][..4];
        let white = p.proof(&[255, 255, 255, 255]);
        assert_eq!(&at(n - 1, n - 1, n - 1)[..3], &white[..3]);
        assert_eq!(at(n - 1, n - 1, n - 1)[3], 0);
        assert_eq!(at(0, 0, n - 1)[3], 255);
    }

    #[test]
    fn a_profile_that_isnt_cmyk_is_refused() {
        assert!(Print::new(Space::DisplayP3.icc(), Space::Srgb, Intent::Perceptual).is_err());
        assert!(Print::new(b"junk", Space::Srgb, Intent::Perceptual).is_err());
    }
}
