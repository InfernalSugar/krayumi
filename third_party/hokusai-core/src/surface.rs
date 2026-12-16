//! `TiledSurface` abstraction and the `Dab` description passed to it.
//!
//! Backends only need to implement tile lending; `draw_dab` and `get_color`
//! ship as default implementations so every backend gets identical pixels.
//! The defaults cover libmypaint's Normal+Eraser, Colorize, Posterize, and
//! LockAlpha blend modes; the spectral `paint` mode is still deferred.

use crate::color::RgbaF32;
use crate::tile::TilePixels;

#[derive(Debug, Clone, Copy)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub color: RgbaF32, // linear, straight alpha at this boundary
    pub opaque: f32,
    pub hardness: f32,
    pub alpha_eraser: f32,
    pub aspect_ratio: f32,
    pub angle: f32, // degrees
    pub lock_alpha: f32,
    pub colorize: f32,
    pub posterize: f32,
    pub posterize_num: f32,
    pub paint: f32,
    pub anti_aliasing: f32,
}

pub trait TiledSurface {
    fn tile_request_start(&mut self, tx: i32, ty: i32) -> &mut TilePixels;
    fn tile_request_end(&mut self, tx: i32, ty: i32);

    fn begin_atomic(&mut self) {}
    /// Returns the list of tiles modified since the last `begin_atomic`.
    fn end_atomic(&mut self) -> Vec<(i32, i32)> {
        Vec::new()
    }

    /// Render one dab. Returns whether any pixel was modified.
    ///
    /// Default impl applies libmypaint's Normal+Eraser blend in linear sRGB
    /// fix15, plus colorize / posterize / lock_alpha when those dab fields
    /// are non-zero. The spectral `paint` mode is still deferred.
    fn draw_dab(&mut self, dab: &Dab) -> bool {
        crate::brushmodes::draw_dab_default(self, dab)
    }

    /// Read-only tile lookup, used by the default `get_color` and by any
    /// caller that wants to inspect the canvas without dirtying tiles.
    /// (Krayumi) Every tile in `keys` (distinct) at once, as
    /// [`Self::tile_request_start`] would give each, for blending side by side; `None`: the
    /// surface can't, and they're asked for one by one.
    fn tiles_request_many(&mut self, _keys: &[(i32, i32)]) -> Option<Vec<&mut TilePixels>> {
        None
    }

    fn tile_lookup(&self, _tx: i32, _ty: i32) -> Option<&TilePixels> {
        None
    }

    /// (Krayumi) Whether dabs are drawn on tile `(tx, ty)` at all: a surface that wants only
    /// some of the tiles a dab covers (what a stroke laid off the canvas, painted apart)
    /// says no to the rest, and they're neither masked nor blended. Default: every tile.
    fn wants_tile(&self, _tx: i32, _ty: i32) -> bool {
        true
    }

    /// Average color within `radius` of `(x, y)`. Used by smudge / color
    /// picker.
    ///
    /// The default reads through [`Self::tile_lookup`] and silently returns
    /// a transparent result for backends that don't implement it. Backends
    /// without raw tile access (e.g. a single `Pixmap`-backed surface)
    /// can override and forward to
    /// [`crate::brushmodes::get_color_via_sample`] with their own
    /// per-pixel reader.
    fn get_color(&self, x: f32, y: f32, radius: f32) -> RgbaF32 {
        crate::brushmodes::get_color_default(self, x, y, radius)
    }

    /// libmypaint's `get_color_pigment`: alpha-weighted running WGM
    /// average in 10-channel spectral space, blended with the
    /// alpha-weighted linear average by `paint`. `paint < 0` falls
    /// back to plain [`Self::get_color`] (legacy sampling); `paint >=
    /// 0` runs the spectral path so blender / watercolour brushes mix
    /// the way libmypaint's `Surface2::get_color_pigment` does.
    fn get_color_pigment(&self, x: f32, y: f32, radius: f32, paint: f32) -> RgbaF32 {
        if paint < 0.0 {
            self.get_color(x, y, radius)
        } else {
            crate::brushmodes::get_color_pigment_default(self, x, y, radius, paint)
        }
    }

    /// (Krayumi) Whether this surface takes smudging dabs' canvas reads on itself: then the
    /// stroke reads nothing and keeps no smudge bucket; each smudging dab comes with what its
    /// smudging does ([`SmudgeOp`]), through [`Self::draw_smudged_dab`], and the surface
    /// reads the canvas, keeps the bucket and works out the dab's colour (a GPU does).
    fn defers_smudge(&self) -> bool {
        false
    }

    /// (Krayumi) A smudging dab whose colour and alpha the surface works out (see
    /// [`Self::defers_smudge`]): `dab`'s colour and `alpha_eraser` are left as they'd be with
    /// an empty bucket.
    fn draw_smudged_dab(&mut self, dab: &Dab, _op: SmudgeOp) -> bool {
        self.draw_dab(dab)
    }

    /// (Krayumi) The pixels a pigment sample at `(x, y)` takes (see
    /// [`crate::brushmodes::pigment_positions`]).
    fn pigment_positions(&self, x: f32, y: f32, radius: f32) -> Vec<crate::brushmodes::PigmentSample> {
        crate::brushmodes::pigment_positions(x, y, radius)
    }
}

/// (Krayumi) What a smudging dab's smudging does, for a surface that does it
/// ([`TiledSurface::defers_smudge`]): libmypaint's `update_smudge_color` (when `update`) then
/// `apply_smudge` and the colour dynamics of `prepare_and_draw_dab`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SmudgeOp {
    /// the bucket and the last sample start empty (the stroke began again)
    pub reset: bool,
    /// the bucket is updated (`update_smudge_color` runs)
    pub update: bool,
    /// the canvas is read (otherwise the last sample is used again)
    pub sample: bool,
    /// a legacy read: where, and how far (`get_color`)
    pub at: (f32, f32),
    pub radius: f32,
    /// a pigment read (`sample_paint` > 0): the pixels it takes, in order, and the paint
    /// factor it mixes with
    pub pigment: Vec<crate::brushmodes::PigmentSample>,
    pub sample_paint: f32,
    /// the update factor (0: the bucket takes the sample as it is)
    pub fac: f32,
    /// `smudge_transparency`: a read more transparent (or, negative, more opaque) than this
    /// paints no dab
    pub op_lim: f32,
    /// the brush's paint setting (the bucket's mix and `apply_smudge`)
    pub paint_mode: f32,
    /// how much of the bucket goes into the dab
    pub amount: f32,
    /// the brush's own colour
    pub base: [f32; 3],
    /// the colour dynamics: hue, HSV saturation, value, lightness, HSL saturation
    pub change: [f32; 5],
    /// the eraser setting
    pub eraser: f32,
}
