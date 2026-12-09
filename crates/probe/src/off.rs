//! The recorder left out (release builds): nothing, inlined away.

use crate::Snapshot;

pub struct Span;

// (so `drop(span)` reads the same with the recorder in or out)
impl Drop for Span {
    #[inline(always)]
    fn drop(&mut self) {}
}

#[inline(always)]
pub fn span(_name: &'static str) -> Span {
    Span
}
#[inline(always)]
pub fn measure<R>(_name: &'static str, f: impl FnOnce() -> R) -> R {
    f()
}
#[inline(always)]
pub fn event(_kind: &'static str, _text: impl FnOnce() -> String) {}
#[inline(always)]
pub fn frame_begin() {}
#[inline(always)]
pub fn frame_end() {}
#[inline(always)]
pub fn stroke_begin(_rec: impl FnOnce() -> crate::Recorded) {}
#[inline(always)]
pub fn stroke_point(_p: [f32; 5], _ms: u32) {}
#[inline(always)]
pub fn waiting<R>(f: impl FnOnce() -> R) -> R {
    f()
}
#[inline(always)]
pub fn frame_drop() {}

pub struct LoopGuard;
#[inline(always)]
pub fn stroke_point_took(_ns: u64) {}
#[inline(always)]
pub fn stroke_end() {}
#[inline(always)]
pub fn active() -> bool {
    false
}
#[inline(always)]
pub fn snapshot() -> Option<Snapshot> {
    None
}
#[inline(always)]
pub fn set_recording(_on: bool) {}
