//! The colour profile a file brings (Photoshop, Krita, Procreate): which of the app's
//! colour spaces it is, or else its pixels turned into sRGB (S13-T03: ICC profiles on
//! import).

use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};

use crate::Space;

/// What a picture's profile means for opening it.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// sRGB or Display P3 (or as near as makes no difference): the pixels as they are, in a
    /// project of that space
    Space(Space),
    /// another RGB profile: the pixels are turned into sRGB (its name, for a note)
    Convert(String),
    /// a profile this can't use (not RGB, or unreadable): the pixels as they are, as sRGB
    Unknown,
}

/// Samples the check runs through (the corners of the RGB cube, greys and some mixes).
fn samples() -> Vec<u8> {
    let steps = [0u8, 64, 128, 192, 255];
    let mut v = Vec::new();
    for r in steps {
        for g in steps {
            for b in steps {
                v.extend([r, g, b]);
            }
        }
    }
    v
}

/// Whether `from` → `to` leaves every sample where it was (within 2 levels).
fn same(from: &ColorProfile, to: &ColorProfile) -> bool {
    let Ok(t) =
        from.create_transform_8bit(Layout::Rgb, to, Layout::Rgb, TransformOptions::default())
    else {
        return false;
    };
    let src = samples();
    let mut dst = vec![0u8; src.len()];
    t.transform(&src, &mut dst).is_ok() && src.iter().zip(&dst).all(|(a, b)| a.abs_diff(*b) <= 2)
}

/// What a file's ICC profile is, for opening it.
pub fn identify(icc: &[u8]) -> Incoming {
    let Ok(p) = ColorProfile::new_from_slice(icc) else {
        return Incoming::Unknown;
    };
    if p.color_space != DataColorSpace::Rgb {
        return Incoming::Unknown;
    }
    for (space, ours) in [
        (Space::Srgb, ColorProfile::new_srgb()),
        (Space::DisplayP3, ColorProfile::new_display_p3()),
    ] {
        if same(&p, &ours) {
            return Incoming::Space(space);
        }
    }
    let name = match &p.description {
        Some(moxcms::ProfileText::PlainString(s)) => s.clone(),
        Some(moxcms::ProfileText::Localizable(v)) => {
            v.first().map(|l| l.value.clone()).unwrap_or_default()
        }
        Some(moxcms::ProfileText::Description(d)) => d.ascii_string.clone(),
        None => String::new(),
    };
    Incoming::Convert(if name.trim().is_empty() {
        "its own colour profile".into()
    } else {
        name.trim().to_string()
    })
}

/// A profile's pixels into sRGB, made once for every layer of a file.
pub struct ToSrgb(std::sync::Arc<moxcms::Transform8BitExecutor>);

impl ToSrgb {
    /// From an RGB profile (None if it can't be used).
    pub fn new(icc: &[u8]) -> Option<ToSrgb> {
        let p = ColorProfile::new_from_slice(icc).ok()?;
        p.create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            TransformOptions::default(),
        )
        .ok()
        .map(ToSrgb)
    }

    /// Straight-alpha RGBA8 pixels turned into sRGB in place (alpha kept).
    pub fn apply(&self, rgba: &mut [u8]) -> bool {
        let mut out = vec![0u8; rgba.len()];
        if self.0.transform(rgba, &mut out).is_err() {
            return false;
        }
        for (o, s) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            o[3] = s[3];
        }
        rgba.copy_from_slice(&out);
        true
    }
}

/// Straight-alpha RGBA8 pixels in the colours of profile `icc`, turned into sRGB in place
/// (alpha kept). False if the profile can't be used (the pixels are left).
pub fn to_srgb(rgba: &mut [u8], icc: &[u8]) -> bool {
    ToSrgb::new(icc).is_some_and(|t| t.apply(rgba))
}

/// A read file's layers in the colours its profile says: the space found (sRGB or P3,
/// pixels as they are), or the pixels turned into sRGB (with a note).
pub fn apply(r: &mut crate::psd_read::ReadPsd, icc: Option<&[u8]>) {
    apply_but(r, icc, &[]);
}

/// [`apply`], leaving the layers `own` (by index) as they are: they had a profile of their
/// own, already taken into account as they were read.
pub fn apply_but(r: &mut crate::psd_read::ReadPsd, icc: Option<&[u8]>, own: &[usize]) {
    let Some(icc) = icc else {
        return;
    };
    match identify(icc) {
        Incoming::Space(s) => r.space = s,
        Incoming::Convert(name) => {
            let Some(t) = ToSrgb::new(icc) else {
                return;
            };
            let mut ok = true;
            for (i, l) in r.layers.iter_mut().enumerate() {
                if !own.contains(&i) {
                    ok &= t.apply(&mut l.rgba);
                }
            }
            if ok {
                r.notes.push(format!(
                    "Its colours were in “{name}”: turned into sRGB, so they look the same here"
                ));
            }
        }
        Incoming::Unknown => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_profiles_are_known_and_others_convert() {
        assert_eq!(identify(Space::Srgb.icc()), Incoming::Space(Space::Srgb));
        assert_eq!(
            identify(Space::DisplayP3.icc()),
            Incoming::Space(Space::DisplayP3)
        );
        // a wider space with another curve: Rec. 2020 (moxcms's own profile)
        let wide = ColorProfile::new_bt2020().encode().unwrap();
        assert!(matches!(identify(&wide), Incoming::Convert(_)));
        // a CMYK profile and junk: not used
        assert_eq!(
            identify(colour::print::Press::Fogra39.icc()),
            Incoming::Unknown
        );
        assert_eq!(identify(b"junk"), Incoming::Unknown);
        // Rec. 2020's pure green is a much less saturated green in sRGB numbers… clipped to
        // sRGB's own green; a grey stays grey
        let mut px = vec![128, 128, 128, 200, 0, 255, 0, 255];
        assert!(to_srgb(&mut px, &wide));
        assert!(px[..3].iter().all(|&v| v.abs_diff(px[0]) <= 1));
        assert_eq!(px[3], 200);
        assert!(px[5] > 200 && px[4] < 40, "{px:?}");
    }
}
