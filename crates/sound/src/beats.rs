//! Finding the beats in a sound: where each beat falls, how strong it is, the tempo, and
//! which beat starts a bar. Everything runs here, on the computer (no network).
//!
//! - **Onsets:** the sound, mixed to one channel and taken down to 12 kHz, is cut into short
//!   windows (512 samples, 10 ms apart). Each window's spectrum is compared with the one
//!   before: how much louder it got, summed over the frequencies (spectral flux on a
//!   log scale). Sudden notes and drum hits stand out as peaks.
//! - **Tempo:** the onset curve is compared with itself shifted (autocorrelation); the
//!   shift that matches best, between 50 and 200 beats a minute, is the beat's length. A
//!   gentle preference for tempos near 120 settles "twice as fast or half as fast".
//! - **Beats:** a beat tracker (dynamic programming, as Ellis's 2007 tracker) picks the
//!   chain of onsets that are both strong and evenly spaced at that tempo.
//! - **Bars:** the low end (kick drums, bass) is usually strongest on a bar's first beat:
//!   [`bar_phase`] picks which beat that is for a number of beats in a bar.

use std::sync::atomic::{AtomicBool, Ordering};

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;

use crate::{Pcm, RATE};

/// The rate the sound is analysed at.
const ARATE: u32 = 12_000;
/// The analysis window, in samples at [`ARATE`].
const WIN: usize = 512;
/// The step between windows: 10 ms.
const HOP: usize = 120;
/// Onset-curve values a second.
const ENV_RATE: f64 = ARATE as f64 / HOP as f64;
/// The tempos looked at.
pub const MIN_BPM: f64 = 50.0;
pub const MAX_BPM: f64 = 200.0;

/// One beat found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    /// where it falls, in samples at [`RATE`] from the sound's start
    pub sample: u64,
    /// how strong it is (0–1; the strongest beats are 1)
    pub strength: f32,
    /// how strong its low end is (0–1): kicks and bass, for finding bars
    pub low: f32,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Beats {
    /// beats a minute
    pub bpm: f64,
    pub beats: Vec<Beat>,
}

impl Beats {
    /// Where beat `i` falls, in frames at `fps` from the sound's start (rounded).
    pub fn frame(&self, i: usize, fps: u32) -> Option<i64> {
        let b = self.beats.get(i)?;
        Some(((b.sample as f64) * fps.max(1) as f64 / RATE as f64).round() as i64)
    }
}

/// Finds the beats in `p`. Returns None if `cancel` was set while it worked, or if the
/// sound has no steady beat (too short, silent, or without a pulse).
pub fn find(p: &Pcm, cancel: &AtomicBool) -> Option<Beats> {
    let mono = to_analysis_rate(p);
    let (env, low) = onsets(&mono, cancel)?;
    if env.len() < (ENV_RATE * 3.0) as usize {
        return None;
    }
    let found = tempo(&env)?;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    // twice as fast or half as fast fits a pulse too. Starting from the slowest that fits,
    // it goes twice as fast while what falls halfway between its beats is nearly as strong
    // as the beats (those are beats too: a snare on 2 and 4 alone sounds like half speed),
    // and stays when that's weaker (off-beat hi-hats are between the beats, not on them)
    let (lo_p, hi_p) = (60.0 * ENV_RATE / MAX_BPM, 60.0 * ENV_RATE / MIN_BPM);
    let mut period = if found * 2.0 <= hi_p {
        found * 2.0
    } else {
        found
    };
    let mut at = track(&env, period);
    while period / 2.0 >= lo_p && period / 2.0 >= found / 2.0 - 1e-9 {
        let (on, mid) = on_and_between(&env, &at);
        if on <= 0.0 || mid < 0.6 * on {
            break;
        }
        period /= 2.0;
        at = track(&env, period);
    }
    if at.len() < 4 {
        return None;
    }
    // each beat's strength: the onset curve's peak right around it
    let peak_near = |c: &[f32], i: usize| -> f32 {
        let a = i.saturating_sub(2);
        let b = (i + 3).min(c.len());
        c[a..b].iter().copied().fold(0.0, f32::max)
    };
    let raw: Vec<f32> = at.iter().map(|&i| peak_near(&env, i)).collect();
    let raw_low: Vec<f32> = at
        .iter()
        .map(|&i| {
            low[i..(i + 7).min(low.len())]
                .iter()
                .copied()
                .fold(0.0, f32::max)
        })
        .collect();
    let top = percentile(&raw, 0.95).max(1e-6);
    let top_low = raw_low.iter().copied().fold(0.0, f32::max).max(1e-9);
    let mut beats: Vec<Beat> = at
        .iter()
        .zip(raw.iter().zip(&raw_low))
        .map(|(&i, (&v, &l))| Beat {
            sample: env_sample(i),
            strength: (v / top).clamp(0.0, 1.0),
            low: (l / top_low).clamp(0.0, 1.0),
        })
        .collect();
    // the tracker fills silence with beats too: those before the music starts and after it
    // ends go
    let quiet = 0.12;
    while beats.first().is_some_and(|b| b.strength < quiet) {
        beats.remove(0);
    }
    while beats.last().is_some_and(|b| b.strength < quiet) {
        beats.pop();
    }
    if beats.len() < 4 {
        return None;
    }
    Some(Beats {
        bpm: 60.0 * ENV_RATE / period,
        beats,
    })
}

/// Which beat (0 to `per_bar` − 1) starts the bars, with `per_bar` beats a bar: the one
/// whose beats have the strongest low end, then the strongest overall.
pub fn bar_phase(b: &Beats, per_bar: usize) -> usize {
    let n = per_bar.max(1);
    let mut best = (0, f32::MIN);
    for k in 0..n {
        let (mut sum, mut count) = (0.0, 0);
        for beat in b.beats.iter().skip(k).step_by(n) {
            sum += beat.low * 2.0 + beat.strength;
            count += 1;
        }
        let v = if count == 0 { 0.0 } else { sum / count as f32 };
        if v > best.1 + 1e-4 {
            best = (k, v);
        }
    }
    best.0
}

/// An onset-curve index's time, in samples at [`RATE`]: the middle of its window.
fn env_sample(i: usize) -> u64 {
    let at = (i * HOP + WIN / 2) as f64 / ARATE as f64;
    (at * RATE as f64).round() as u64
}

/// The sound as one channel at [`ARATE`] (each 4 samples averaged: 48 kHz → 12 kHz).
fn to_analysis_rate(p: &Pcm) -> Vec<f32> {
    let step = (RATE / ARATE) as usize;
    let l = &p.left;
    let r = p.right();
    let n = l.len() / step;
    (0..n)
        .map(|k| {
            let mut s = 0.0;
            for j in 0..step {
                s += l[k * step + j] + r[k * step + j];
            }
            s / (2 * step) as f32
        })
        .collect()
}

/// The onset curve (normalised: the local average taken off, kept positive, one standard
/// deviation = 1) and how loud the low end (below about 200 Hz) is in each window.
fn onsets(x: &[f32], cancel: &AtomicBool) -> Option<(Vec<f32>, Vec<f32>)> {
    if x.len() < WIN {
        return Some((Vec::new(), Vec::new()));
    }
    let frames = (x.len() - WIN) / HOP + 1;
    let fft = FftPlanner::<f32>::new().plan_fft_forward(WIN);
    let hann: Vec<f32> = (0..WIN)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WIN as f32).cos())
        .collect();
    // the spectrum in bands spaced evenly in pitch (as the ear hears), so a kick's few low
    // bins count as much as a cymbal's hundreds: each band's mean, from 40 Hz to 6 kHz
    let bands = band_edges();
    let low_bands = bands
        .iter()
        .take_while(|(_, hi)| (*hi as f32) * (ARATE as f32 / WIN as f32) <= 220.0)
        .count();
    let mut prev = vec![0f32; bands.len()];
    let mut buf = vec![Complex32::new(0.0, 0.0); WIN];
    let mut scratch = vec![Complex32::new(0.0, 0.0); fft.get_inplace_scratch_len()];
    let mut flux = Vec::with_capacity(frames);
    let mut low = Vec::with_capacity(frames);
    for f in 0..frames {
        if f % 4096 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let a = f * HOP;
        for (i, c) in buf.iter_mut().enumerate() {
            *c = Complex32::new(x[a + i] * hann[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        let (mut sum, mut lsum) = (0.0, 0.0);
        for (k, (lo, hi)) in bands.iter().enumerate() {
            let e = buf[*lo..*hi].iter().map(|c| c.norm()).sum::<f32>() / (hi - lo) as f32;
            let m = (1.0 + 100.0 * e).ln();
            let d = (m - prev[k]).max(0.0);
            sum += d;
            if k < low_bands {
                lsum += e;
            }
            prev[k] = m;
        }
        // (the first window rises from nothing: not an onset)
        flux.push(if f == 0 { 0.0 } else { sum });
        low.push(if f == 0 { 0.0 } else { lsum });
    }
    Some((normalise(&flux), low))
}

/// The analysis bands: FFT bins [lo, hi) each, spaced evenly in pitch from 40 Hz to 6 kHz
/// (at least one bin each; bands that would share a bin are merged).
fn band_edges() -> Vec<(usize, usize)> {
    let hz = ARATE as f64 / WIN as f64;
    let n = 36;
    let (f0, f1) = (40.0f64, 6000.0f64);
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut lo = (f0 / hz).floor().max(1.0) as usize;
    for i in 1..=n {
        let f = f0 * (f1 / f0).powf(i as f64 / n as f64);
        let hi = ((f / hz).round() as usize).min(WIN / 2).max(lo + 1);
        if out.last().is_some_and(|l| l.1 >= hi) {
            continue;
        }
        out.push((lo, hi));
        lo = hi;
    }
    out
}

/// The local average (over about 0.4 s) taken off, kept positive, scaled to one standard
/// deviation.
fn normalise(c: &[f32]) -> Vec<f32> {
    let half = (ENV_RATE * 0.2) as usize;
    let mut pre = vec![0f64; c.len() + 1];
    for (i, v) in c.iter().enumerate() {
        pre[i + 1] = pre[i] + *v as f64;
    }
    let mut out: Vec<f32> = (0..c.len())
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(c.len());
            let mean = (pre[b] - pre[a]) / (b - a) as f64;
            (c[i] as f64 - mean).max(0.0) as f32
        })
        .collect();
    let n = out.len().max(1) as f64;
    let mean = out.iter().map(|v| *v as f64).sum::<f64>() / n;
    let sd = (out.iter().map(|v| (*v as f64 - mean).powi(2)).sum::<f64>() / n).sqrt();
    if sd > 1e-9 {
        for v in &mut out {
            *v /= sd as f32;
        }
    }
    out
}

/// How likely a beat `lag` onset-curve steps long is, before listening: tempos near 120
/// are the most common.
fn weight(lag: f64) -> f64 {
    let bpm = 60.0 * ENV_RATE / lag;
    (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp()
}

/// The onset curve's mean at the beats, and halfway between them.
fn on_and_between(env: &[f32], at: &[usize]) -> (f64, f64) {
    if at.len() < 2 {
        return (0.0, 0.0);
    }
    let near = |i: usize| -> f64 {
        let a = i.saturating_sub(2);
        let b = (i + 3).min(env.len());
        env[a..b].iter().copied().fold(0.0, f32::max) as f64
    };
    let on = at.iter().map(|&i| near(i)).sum::<f64>() / at.len() as f64;
    let mid = at.windows(2).map(|w| near((w[0] + w[1]) / 2)).sum::<f64>() / (at.len() - 1) as f64;
    (on, mid)
}

/// The beat's length in onset-curve steps (fractional), or None with no pulse.
fn tempo(env: &[f32]) -> Option<f64> {
    let min_lag = (60.0 * ENV_RATE / MAX_BPM).floor() as usize;
    let max_lag = (60.0 * ENV_RATE / MIN_BPM).ceil() as usize;
    if env.len() < max_lag * 3 {
        return None;
    }
    // smoothed a little, so a beat that falls between two steps still makes one clear peak
    let k = [0.1, 0.2, 0.4, 0.2, 0.1];
    let sm: Vec<f64> = (0..env.len())
        .map(|i| {
            (0..5)
                .filter_map(|j| {
                    (i + j)
                        .checked_sub(2)
                        .and_then(|t| env.get(t))
                        .map(|v| *v as f64 * k[j])
                })
                .sum()
        })
        .collect();
    let mean = sm.iter().sum::<f64>() / sm.len() as f64;
    let c: Vec<f64> = sm.iter().map(|v| v - mean).collect();
    let ac = |lag: usize| -> f64 {
        let n = c.len() - lag;
        let mut s = 0.0;
        for i in 0..n {
            s += c[i] * c[i + lag];
        }
        s / n as f64
    };
    let raw: Vec<f64> = (0..=max_lag + 1)
        .map(|l| {
            if l < min_lag.saturating_sub(1) {
                0.0
            } else {
                ac(l)
            }
        })
        .collect();
    let mut best = (0usize, f64::MIN);
    for l in min_lag..=max_lag {
        // a peak of the autocorrelation only
        if raw[l] < raw[l - 1] || raw[l] < raw[l + 1] {
            continue;
        }
        let v = raw[l] * weight(l as f64);
        if v > best.1 {
            best = (l, v);
        }
    }
    if best.0 == 0 || best.1 <= 0.0 {
        return None;
    }
    // the peak between whole steps (a parabola through it and its neighbours)
    let l = best.0;
    let (a, b, cc) = (raw[l - 1], raw[l], raw[l + 1]);
    let d = a - 2.0 * b + cc;
    let shift = if d.abs() > 1e-12 {
        (0.5 * (a - cc) / d).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Some(l as f64 + shift)
}

/// The beats: onset-curve steps, picked by dynamic programming (strong onsets, spaced by
/// about `period`).
fn track(env: &[f32], period: f64) -> Vec<usize> {
    let n = env.len();
    let tight = 300.0;
    let mut score = vec![0f64; n];
    let mut back = vec![usize::MAX; n];
    let lo = (period * 0.5).round().max(1.0) as usize;
    let hi = (period * 2.0).round() as usize;
    for t in 0..n {
        let mut best = (usize::MAX, 0.0f64);
        if t >= lo {
            for prev in t.saturating_sub(hi)..=t - lo {
                let gap = (t - prev) as f64 / period;
                let v = score[prev] - tight * gap.ln().powi(2);
                if (back[prev] != usize::MAX || prev < hi) && (best.0 == usize::MAX || v > best.1) {
                    best = (prev, v);
                }
            }
        }
        let start_here = env[t] as f64;
        if best.0 != usize::MAX && best.1 > 0.0 {
            score[t] = start_here + best.1;
            back[t] = best.0;
        } else {
            score[t] = start_here;
        }
    }
    // the last beat: the best-scoring step in the last beat's length that's a local peak
    let tail = n.saturating_sub(period.ceil() as usize);
    let mut end = (tail..n)
        .max_by(|a, b| score[*a].total_cmp(&score[*b]))
        .unwrap_or(0);
    let mut out = vec![end];
    while back[end] != usize::MAX {
        end = back[end];
        out.push(end);
    }
    out.reverse();
    out
}

fn percentile(v: &[f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s[((s.len() - 1) as f32 * q).round() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small, repeatable noise source.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        }
    }

    /// A drum-and-chords track: a kick on every beat (louder on a bar's first), a snare on
    /// beats 2 and 4, hi-hats on the off-beats, a chord pad and some hiss. Starts after
    /// `lead` seconds of near-silence. Returns the sound and its true beat times (samples).
    fn track_at(bpm: f64, secs: f64, lead: f64, seed: u64) -> (Pcm, Vec<u64>) {
        let n = (secs * RATE as f64) as usize;
        let mut x = vec![0f32; n];
        let mut rng = Lcg(seed);
        let sr = RATE as f64;
        // the pad: three sines, slowly changing chords
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f64 / sr;
            let chord = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7]][(t / 4.0) as usize % 2];
            let mut s = 0.0;
            for f in chord {
                s += (std::f64::consts::TAU * f * t).sin();
            }
            *v = (s * 0.03) as f32 + rng.next() * 0.01;
        }
        let beat = 60.0 / bpm;
        let mut truth = Vec::new();
        let mut k = 0;
        loop {
            let t0 = lead + k as f64 * beat;
            if t0 + 0.3 > secs {
                break;
            }
            truth.push((t0 * sr).round() as u64);
            let s0 = (t0 * sr) as usize;
            let accent = if k % 4 == 0 { 1.0 } else { 0.7 };
            // kick: a falling sine
            for j in 0..(0.25 * sr) as usize {
                let t = j as f64 / sr;
                let f = 50.0 + 90.0 * (-t / 0.03).exp();
                let a = accent * 0.8 * (-t / 0.09).exp();
                if let Some(v) = x.get_mut(s0 + j) {
                    *v += (a * (std::f64::consts::TAU * f * t).sin()) as f32;
                }
            }
            // snare on 2 and 4
            if k % 2 == 1 {
                for j in 0..(0.15 * sr) as usize {
                    let t = j as f64 / sr;
                    if let Some(v) = x.get_mut(s0 + j) {
                        *v += rng.next() * (0.35 * (-t / 0.04).exp()) as f32;
                    }
                }
            }
            // hi-hat on the off-beat
            let h0 = ((t0 + beat / 2.0) * sr) as usize;
            for j in 0..(0.04 * sr) as usize {
                let t = j as f64 / sr;
                if let Some(v) = x.get_mut(h0 + j) {
                    *v += rng.next() * (0.12 * (-t / 0.01).exp()) as f32;
                }
            }
            k += 1;
        }
        (
            Pcm {
                left: x,
                right: None,
            },
            truth,
        )
    }

    /// How many true beats have a found beat within `tol` samples, and how many found beats
    /// have a true one.
    fn matches(found: &[Beat], truth: &[u64], tol: u64) -> (usize, usize) {
        let near = |a: u64, list: &[u64]| list.iter().any(|b| a.abs_diff(*b) <= tol);
        let at: Vec<u64> = found.iter().map(|b| b.sample).collect();
        let hit = truth.iter().filter(|t| near(**t, &at)).count();
        let right = at.iter().filter(|b| near(**b, truth)).count();
        (hit, right)
    }

    #[test]
    fn beats_land_within_one_frame_from_90_to_160_bpm() {
        let never = AtomicBool::new(false);
        // one frame at 24 fps
        let frame = (RATE / 24) as u64;
        for (i, bpm) in [90.0, 100.0, 110.0, 120.0, 128.0, 140.0, 150.0, 160.0]
            .into_iter()
            .enumerate()
        {
            let (p, truth) = track_at(bpm, 30.0, 1.0, 7 + i as u64);
            let b = find(&p, &never).expect("a beat");
            assert!(
                (b.bpm - bpm).abs() / bpm < 0.02,
                "{bpm} BPM read as {:.2}",
                b.bpm
            );
            let (hit, right) = matches(&b.beats, &truth, frame / 2);
            assert!(
                hit as f64 >= truth.len() as f64 * 0.95,
                "{bpm} BPM: {hit} of {} beats found",
                truth.len()
            );
            assert!(
                right as f64 >= b.beats.len() as f64 * 0.95,
                "{bpm} BPM: {right} of {} found beats are real",
                b.beats.len()
            );
            // no beats in the silence before the music
            assert!(
                b.beats[0].sample + frame >= truth[0],
                "{bpm} BPM: a beat before the music"
            );
        }
    }

    #[test]
    fn the_bar_starts_on_the_accented_beat() {
        let never = AtomicBool::new(false);
        let (p, truth) = track_at(120.0, 24.0, 0.5, 3);
        let b = find(&p, &never).unwrap();
        let phase = bar_phase(&b, 4);
        // the first found beat that is a bar's first beat: a multiple of 4 from the truth's start
        let first = b.beats[phase].sample;
        let k = truth
            .iter()
            .position(|t| t.abs_diff(first) < 1000)
            .expect("a real beat");
        assert_eq!(k % 4, 0, "bars start on beat {} of the truth", k % 4);
    }

    #[test]
    fn silence_and_short_sounds_have_no_beat() {
        let never = AtomicBool::new(false);
        let quiet = Pcm {
            left: vec![0.0; RATE as usize * 10],
            right: None,
        };
        assert!(find(&quiet, &never).is_none());
        let short = Pcm {
            left: vec![0.1; RATE as usize],
            right: None,
        };
        assert!(find(&short, &never).is_none());
    }

    #[test]
    fn cancelling_stops_it() {
        let stop = AtomicBool::new(true);
        let (p, _) = track_at(120.0, 10.0, 0.0, 1);
        assert!(find(&p, &stop).is_none());
    }

    #[test]
    fn frames_round_to_the_nearest() {
        let b = Beats {
            bpm: 120.0,
            beats: vec![Beat {
                sample: 24_999,
                strength: 1.0,
                low: 1.0,
            }],
        };
        // 24 fps: 2000 samples a frame; 24 999 → 12.4995 → 12
        assert_eq!(b.frame(0, 24), Some(12));
        assert_eq!(b.frame(1, 24), None);
    }
}

/// Listening to a real file: `KRAYUMI_BEATS_FILE=song.mp3 cargo test -p krayumi-sound
/// beats_of_a_file -- --ignored --nocapture` prints the tempo and the first beats.
#[cfg(test)]
#[test]
#[ignore]
fn beats_of_a_file() {
    let path = std::env::var("KRAYUMI_BEATS_FILE").expect("KRAYUMI_BEATS_FILE");
    let bytes = std::fs::read(&path).unwrap();
    let ext = path.rsplit('.').next().unwrap_or("");
    let pcm = crate::decode::decode(&bytes, ext, None).unwrap();
    match find(&pcm, &AtomicBool::new(false)) {
        None => println!("no steady beat"),
        Some(b) => {
            println!(
                "{:.1} BPM, {} beats, bars on beat {}",
                b.bpm,
                b.beats.len(),
                bar_phase(&b, 4) + 1
            );
            for x in b.beats.iter().take(16) {
                println!(
                    "  {:.3} s  strength {:.2}  low {:.2}",
                    x.sample as f64 / RATE as f64,
                    x.strength,
                    x.low
                );
            }
        }
    }
}
