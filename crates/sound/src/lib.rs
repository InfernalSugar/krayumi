//! A project's sounds: each file decoded once (off the window's thread) to 48 kHz, its
//! waveform for the timeline, played in step with the picture, and mixed for a video export.
//!
//! - [`beats`]: where the beats fall, the tempo and the bars (for timing to music);
//! - [`decode`]: a sound file's bytes to [`Pcm`] (Symphonia; FFmpeg for what it can't read);
//! - [`mix`]: clips placed on a scene's frames, mixed sample-exactly (exports), and WAV;
//! - [`peaks`]: the waveform the timeline draws (the loudest point of each frame);
//! - [`player`]: playing them: a real-time mixer behind the system's sound output (cpal) or a
//!   silent one for tests and checks, following the picture's clock.
//!
//! Clips are placed by scene frame (a clip's `start`, negative when it began before the
//! scene); a scene's cuts play one after another, so music runs under several cuts. This is
//! the current app's behaviour (`apps/studio/src/lib/audio.ts`).

pub mod beats;
pub mod decode;
pub mod mix;
pub mod peaks;
pub mod player;
pub mod record;

/// A clip's loudness along its length (S23-T16): faded in over its first `fade_in` samples,
/// out over its last `fade_out`, and volume keys between (a sample in the clip and a gain;
/// straight lines between keys, held before the first and after the last). Exports and
/// playback use the same one, so what's heard is what's exported.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Envelope {
    pub fade_in: u32,
    pub fade_out: u32,
    /// (sample in the clip, gain), in order of sample
    pub keys: Vec<(i64, f32)>,
}

impl Envelope {
    /// Nothing changes the clip's loudness.
    pub fn is_flat(&self) -> bool {
        self.fade_in == 0 && self.fade_out == 0 && self.keys.is_empty()
    }

    /// The volume keys' gain at sample `x` of the clip.
    pub fn key_gain(&self, x: f64) -> f32 {
        let k = &self.keys;
        let Some(first) = k.first() else {
            return 1.0;
        };
        if x <= first.0 as f64 {
            return first.1;
        }
        let i = k.partition_point(|p| (p.0 as f64) <= x);
        if i >= k.len() {
            return k[k.len() - 1].1;
        }
        let (a, b) = (k[i - 1], k[i]);
        let span = (b.0 - a.0).max(1) as f64;
        let f = ((x - a.0 as f64) / span) as f32;
        a.1 + (b.1 - a.1) * f
    }

    /// The gain at sample `x` of a clip `len` samples long (fades and keys).
    #[inline]
    pub fn at(&self, x: f64, len: usize) -> f32 {
        if self.is_flat() {
            return 1.0;
        }
        let mut g = 1.0f32;
        if self.fade_in > 0 && x < self.fade_in as f64 {
            g *= (x / self.fade_in as f64).clamp(0.0, 1.0) as f32;
        }
        if self.fade_out > 0 {
            let left = len as f64 - x;
            if left < self.fade_out as f64 {
                g *= (left / self.fade_out as f64).clamp(0.0, 1.0) as f32;
            }
        }
        if !self.keys.is_empty() {
            g *= self.key_gain(x);
        }
        g
    }
}

/// Every sound is kept, mixed and played at this rate (the export's too).
pub const RATE: u32 = 48_000;

/// A decoded sound at [`RATE`]: one channel (mono) or two.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pcm {
    pub left: Vec<f32>,
    /// None: mono (the left channel plays on both sides)
    pub right: Option<Vec<f32>>,
}

impl Pcm {
    /// Its length in samples (per channel).
    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    /// The right channel (the left one for mono).
    pub fn right(&self) -> &[f32] {
        self.right.as_deref().unwrap_or(&self.left)
    }

    /// Its length in frames at `fps`, rounded up (as the current app shows a sound).
    pub fn frames(&self, fps: u32) -> u32 {
        (self.len() as u64 * fps.max(1) as u64).div_ceil(RATE as u64) as u32
    }

    /// Bytes its samples take.
    pub fn bytes(&self) -> usize {
        (self.left.len() + self.right.as_ref().map_or(0, Vec::len)) * 4
    }
}

/// A scene frame's first sample at [`RATE`] (rounded half up; exact for 12, 24, 25, 30, 60
/// and every rate dividing 48 000).
pub fn frame_sample(frame: i64, fps: u32) -> i64 {
    let fps = fps.max(1) as i128;
    ((frame as i128 * RATE as i128 * 2 + fps).div_euclid(2 * fps)) as i64
}
