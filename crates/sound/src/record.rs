//! Recording from a microphone (S19-T10): the system's inputs listed, one opened (cpal:
//! ALSA, PipeWire or PulseAudio through it on Linux, WASAPI on Windows, Core Audio on
//! macOS), its level for a meter, and what it heard kept from a given moment on, as mono
//! 48 kHz samples ready to be a clip.
//!
//! Keeping in step: each block the device hands over says when it was captured, so samples
//! heard before the moment recording starts are dropped and the clip begins exactly then,
//! whatever the device's own delay.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Samples a second kept (the project's rate).
pub const RATE: u32 = 48_000;
/// The longest recording (minutes).
pub const MOST_MINUTES: u64 = 30;

/// An input: its id (for opening it again) and its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    pub id: String,
    pub name: String,
}

/// The system's sound inputs (none when there's no sound system).
pub fn inputs() -> Vec<Input> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let Ok(devs) = host.input_devices() else {
        return Vec::new();
    };
    devs.filter_map(|d| {
        let id = d.id().ok()?.to_string();
        let name = d
            .description()
            .map(|n| n.name().to_string())
            .unwrap_or_else(|_| id.clone());
        // (ALSA's software plugins aren't microphones: they were listed as if they were)
        (!plugin(&id, &name)).then_some(Input { id, name })
    })
    .collect()
}

/// The name of the system's own input (what opening none uses); none when there isn't one.
pub fn default_input_name() -> Option<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let d = cpal::default_host().default_input_device()?;
    let id = d.id().ok().map(|i| i.to_string());
    d.description().map(|n| n.name().to_string()).ok().or(id)
}

/// Whether an input is one of ALSA's software plugins (a null sink, rate converters, channel
/// mixers, OSS or JACK bridges), listed by the system as an input but no microphone.
fn plugin(id: &str, name: &str) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    const NAMES: [&str; 7] = [
        "Discard all samples",
        "Rate Converter Plugin",
        "Plugin for channel",
        "Open Sound System",
        "A52",
        "JACK Audio Connection Kit",
        "Plugin using",
    ];
    const IDS: [&str; 9] = [
        "null",
        "lavrate",
        "samplerate",
        "speexrate",
        "jack",
        "oss",
        "upmix",
        "vdownmix",
        "a52",
    ];
    let bare = id.rsplit(':').next().unwrap_or(id);
    NAMES.iter().any(|n| name.contains(n)) || IDS.iter().any(|i| bare == *i || id == *i)
}

/// What the device's callback shares with the window.
#[derive(Debug, Default)]
pub struct Shared {
    /// mono samples kept (at the device's rate, from `from` on)
    pub kept: Mutex<Vec<f32>>,
    /// the loudest sample since the meter last looked (f32 bits)
    pub peak: AtomicU32,
    /// keep from this moment (None: only the meter)
    pub from: Mutex<Option<Instant>>,
    /// the device's rate
    pub rate: AtomicU32,
    pub failed: AtomicBool,
}

impl Shared {
    /// A block of mono samples captured at `at` (its first sample): metered, and kept from
    /// the moment recording started.
    pub fn take_block(&self, mono: &[f32], at: Instant) {
        let peak = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let was = f32::from_bits(self.peak.load(Ordering::Relaxed));
        if peak > was {
            self.peak.store(peak.to_bits(), Ordering::Relaxed);
        }
        let Some(from) = *self.from.lock().unwrap_or_else(|e| e.into_inner()) else {
            return;
        };
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        // (heard before the start: those samples dropped)
        let skip = if at >= from {
            0
        } else {
            let early = from.duration_since(at).as_secs_f64();
            ((early * rate as f64).round() as usize).min(mono.len())
        };
        let mut k = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        // (a block late after the start: silence for the gap, so the clip stays in step)
        if k.is_empty() && at > from {
            let late = at.duration_since(from).as_secs_f64();
            let n = (late * rate as f64).round() as usize;
            k.resize(n.min(rate as usize * 2), 0.0);
        }
        if k.len() < (rate as u64 * 60 * MOST_MINUTES) as usize {
            k.extend_from_slice(&mono[skip..]);
        }
    }

    /// The meter's level (0–1) since it last looked.
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }
}

/// An input being listened to: the meter always, the samples once [`Recorder::start`].
pub struct Recorder {
    _stream: Option<cpal::Stream>,
    pub shared: Arc<Shared>,
    /// a made-up input (checks): a tone fed by [`Recorder::feed`]
    fake: bool,
    /// a made-up voice that speaks by itself (Help's preview): since when, and fed up to
    voice: Option<std::sync::Mutex<Option<(Instant, Instant)>>>,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recorder")
    }
}

impl Recorder {
    /// Opens input `id` (None: the system's own), listening (not keeping yet).
    pub fn open(id: Option<&str>) -> Result<Recorder, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = match id {
            Some(id) => {
                let id: cpal::DeviceId = id.parse().map_err(|e| format!("{e}"))?;
                host.device_by_id(&id)
                    .ok_or_else(|| format!("no sound input {id}"))?
            }
            None => host
                .default_input_device()
                .ok_or("no microphone found on this computer")?,
        };
        let supported = device.default_input_config().map_err(|e| e.to_string())?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.config();
        let ch = (config.channels as usize).max(1);
        let shared = Arc::new(Shared::default());
        shared.rate.store(config.sample_rate, Ordering::Relaxed);
        let failed = shared.clone();
        let on_err = move |e: cpal::Error| {
            eprintln!("sound input: {e}");
            failed.failed.store(true, Ordering::Relaxed);
        };
        // when a block was captured, on this computer's clock
        let when = |cb: &cpal::InputCallbackInfo| {
            let ts = cb.timestamp();
            let ago = ts
                .callback
                .as_nanos()
                .saturating_sub(ts.capture.as_nanos())
                .min(1_000_000_000);
            Instant::now()
                .checked_sub(Duration::from_nanos(ago as u64))
                .unwrap_or_else(Instant::now)
        };
        let sh = shared.clone();
        let mut mono: Vec<f32> = Vec::new();
        let stream = match format {
            cpal::SampleFormat::F32 => device
                .build_input_stream(
                    config,
                    move |data: &[f32], cb: &cpal::InputCallbackInfo| {
                        let at = when(cb);
                        mono.clear();
                        mono.extend(data.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                        sh.take_block(&mono, at);
                    },
                    on_err,
                    None,
                )
                .map_err(|e| e.to_string())?,
            cpal::SampleFormat::I16 => device
                .build_input_stream(
                    config,
                    move |data: &[i16], cb: &cpal::InputCallbackInfo| {
                        let at = when(cb);
                        mono.clear();
                        mono.extend(data.chunks(ch).map(|f| {
                            f.iter().map(|v| *v as f32 / 32768.0).sum::<f32>() / ch as f32
                        }));
                        sh.take_block(&mono, at);
                    },
                    on_err,
                    None,
                )
                .map_err(|e| e.to_string())?,
            f => return Err(format!("the microphone gives {f} samples")),
        };
        stream.play().map_err(|e| e.to_string())?;
        Ok(Recorder {
            _stream: Some(stream),
            shared,
            fake: false,
            voice: None,
        })
    }

    /// A made-up input for checks, at the project's rate: its samples come from
    /// [`Recorder::feed`].
    pub fn fake() -> Recorder {
        let shared = Arc::new(Shared::default());
        shared.rate.store(RATE, Ordering::Relaxed);
        Recorder {
            _stream: None,
            shared,
            fake: true,
            voice: None,
        }
    }

    /// A made-up input that talks by itself (syllables of a hum), for Help's preview: no
    /// microphone is ever opened.
    pub fn sample_voice() -> Recorder {
        Recorder {
            voice: Some(std::sync::Mutex::new(None)),
            ..Recorder::fake()
        }
    }

    /// The made-up voice heard up to now (none for a real input or a plain fake).
    pub fn speak(&self, now: Instant) {
        let Some(v) = &self.voice else {
            return;
        };
        let mut last = v.lock().unwrap_or_else(|e| e.into_inner());
        let start = now - Duration::from_millis(20);
        let (began, from) = last.unwrap_or((start, start));
        if now <= from {
            return;
        }
        let n = (now.duration_since(from).as_secs_f64() * RATE as f64) as usize;
        // (on from where it was: its syllables rise and fall)
        let t0 = from.duration_since(began).as_secs_f64();
        let block: Vec<f32> = (0..n.min(RATE as usize))
            .map(|i| {
                let t = t0 + i as f64 / RATE as f64;
                let syl = (t * 4.0).fract();
                let env = if syl < 0.6 {
                    (syl / 0.6 * std::f64::consts::PI).sin()
                } else {
                    0.0
                };
                ((t * 180.0 * std::f64::consts::TAU).sin() * 0.4 * env) as f32
            })
            .collect();
        self.shared.take_block(&block, from);
        *last = Some((began, now));
    }

    pub fn is_fake(&self) -> bool {
        self.fake
    }

    /// A made-up input's block (as a device's callback would hand it over).
    pub fn feed(&self, mono: &[f32], at: Instant) {
        self.shared.take_block(mono, at);
    }

    /// Keeps what it hears from `at` on.
    pub fn start(&self, at: Instant) {
        self.shared
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.shared.from.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
    }

    /// Seconds kept so far.
    pub fn seconds(&self) -> f64 {
        let n = self.shared.kept.lock().map(|k| k.len()).unwrap_or(0);
        n as f64 / self.shared.rate.load(Ordering::Relaxed).max(1) as f64
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// Stops keeping: what it kept, at [`RATE`].
    pub fn stop(&self) -> Vec<f32> {
        *self.shared.from.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let kept = std::mem::take(&mut *self.shared.kept.lock().unwrap_or_else(|e| e.into_inner()));
        let rate = self.shared.rate.load(Ordering::Relaxed).max(1);
        if rate == RATE {
            kept
        } else {
            crate::decode::resample(&kept, rate, RATE)
        }
    }
}

/// Mono samples at [`RATE`] as a 16-bit WAV file.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let pcm: Vec<i16> = samples.iter().map(|s| crate::mix::to_i16(*s)).collect();
    crate::decode::wav_i16(&pcm, 1, RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alsa_plugins_are_no_microphones() {
        if !cfg!(target_os = "linux") {
            return;
        }
        assert!(plugin(
            "null",
            "Discard all samples (playback) or generate zero samples (capture)"
        ));
        assert!(plugin(
            "lavrate",
            "Rate Converter Plugin Using Libav/FFmpeg Library"
        ));
        assert!(plugin("jack", "JACK Audio Connection Kit"));
        assert!(!plugin("pipewire", "PipeWire Sound Server"));
        assert!(!plugin(
            "default",
            "Default ALSA Output (currently PipeWire Media Server)"
        ));
        assert!(!plugin(
            "hw:CARD=Generic,DEV=0",
            "HD-Audio Generic, ALC897 Analog"
        ));
    }

    #[test]
    fn what_was_heard_before_the_start_is_dropped_and_a_late_block_keeps_its_place() {
        let r = Recorder::fake();
        let t0 = Instant::now();
        // listening: metered, not kept
        r.feed(&[0.5; 480], t0);
        assert!((r.shared.take_peak() - 0.5).abs() < 1e-6);
        assert_eq!(r.seconds(), 0.0);
        // recording from 5 ms after a block began: its first 240 samples dropped
        let start = t0 + Duration::from_millis(15);
        r.start(start);
        let block: Vec<f32> = (0..960).map(|i| i as f32 / 960.0).collect();
        r.feed(&block, t0 + Duration::from_millis(10));
        let got = r.stop();
        assert_eq!(got.len(), 960 - 240);
        assert_eq!(got[0], block[240]);
        // a first block that comes after the start: silence first, so it lands in place
        r.start(start);
        r.feed(&[0.25; 480], start + Duration::from_millis(20));
        let got = r.stop();
        assert_eq!(got.len(), 960 + 480);
        assert!(got[..960].iter().all(|v| *v == 0.0));
        assert_eq!(got[960], 0.25);
    }

    #[test]
    fn a_recording_is_a_wav_that_decodes_to_the_same_length() {
        let tone: Vec<f32> = (0..RATE as usize / 2)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5)
            .collect();
        let bytes = wav(&tone);
        assert_eq!(&bytes[..4], b"RIFF");
        let pcm = crate::decode::decode(&bytes, "wav", None).unwrap();
        assert_eq!(pcm.len(), tone.len());
        assert!((pcm.left[100] - tone[100]).abs() < 1e-3);
    }
}
