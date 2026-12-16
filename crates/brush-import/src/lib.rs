//! Brushes from other apps' files, read the same way by the Krayumi app and by the website's
//! community uploads (S21-T04, ADR-0018): `.myb`, `.abr`, Procreate `.brush` / `.brushset`,
//! Krita `.kpp` / `.bundle`, GIMP `.gbr` / `.vbr`, Clip Studio `.sut` / `.sutg`, ibisPaint
//! brush QR codes in a picture, and PNG / JPEG / WebP tips.
//!
//! Everything here works on bytes in memory: no files, no network. Callers that read
//! untrusted files (the server) run it in a locked-down process (`krayumi-brush-convert`).

pub mod abr_desc;
pub mod clip_studio;
pub mod gimp_krita;
pub mod ibispaint;
pub mod import;
pub mod keyed;
pub mod plist;
pub mod procreate;

/// A grain that moves with the dabs (instead of staying on the paper), turned, varied
/// at random dab by dab, harder, filled in by pressure: each 0 is off.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GrainMotion {
    pub moving: bool,
    pub rotation: f32,
    pub depth_jitter: f32,
    pub offset_jitter: f32,
    pub subtract: bool,
    pub pressure: f32,
}

impl GrainMotion {
    pub fn plain(&self) -> bool {
        *self == GrainMotion::default()
    }
}
