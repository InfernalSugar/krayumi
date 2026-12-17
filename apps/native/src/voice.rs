//! Voice commands (S15-T18): say "undo", "new layer", "bigger", "next frame"… and Krayumi
//! does it, with a small speech model running on this computer: nothing you say is sent
//! anywhere. Off unless turned on in Settings.
//!
//! - **The model** (whisper.cpp's tiny English model, quantised: 32 MB) is downloaded once,
//!   the first time it's turned on, from Hugging Face, checked against its SHA-256, and kept
//!   in the cache folder. That download is the only time voice commands go online.
//! - **Listening:** the microphone's sound is read in short blocks; speech is told from
//!   quiet by its loudness against the room's own ([`Ears`]); each thing said, once it ends,
//!   goes to the model on a thread of its own, steered towards the commands' words.
//! - **Commands:** what was heard is matched to [`COMMANDS`] (exactly, or close enough for
//!   a word heard a little wrong); each presses a shortcut, as the keyboard would, or does
//!   an action. Anything else heard is let go.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use crate::state::Action;

/// The speech model: its file, where it comes from, its size and its SHA-256.
pub const MODEL_FILE: &str = "ggml-tiny.en-q5_1.bin";
pub const MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en-q5_1.bin";
pub const MODEL_BYTES: u64 = 32_166_155;
pub const MODEL_SHA256: &str = "c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b";

/// The rate the model hears at.
pub const RATE: u32 = 16_000;

/// What a command does: a shortcut pressed (its id in `shortcuts::ACTIONS`), or an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Key(&'static str),
    Undo,
    Redo,
    NewLayer,
    NewDrawing,
    NextFrame,
    PreviousFrame,
}

/// A command: what to say (any of them), what it does, and its name in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub say: &'static [&'static str],
    pub does: Does,
    pub name: &'static str,
}

const fn key(say: &'static [&'static str], id: &'static str, name: &'static str) -> Command {
    act(say, Does::Key(id), name)
}

const fn act(say: &'static [&'static str], does: Does, name: &'static str) -> Command {
    Command { say, does, name }
}

/// Every command, as Settings lists them.
pub const COMMANDS: &[Command] = &[
    act(&["undo"], Does::Undo, "Undo"),
    act(&["redo"], Does::Redo, "Redo"),
    Command {
        say: &["new layer", "add a layer", "add layer"],
        does: Does::NewLayer,
        name: "A new layer",
    },
    key(&["brush", "pencil"], "brush", "The Brush"),
    key(&["eraser", "rubber"], "eraser", "The Eraser"),
    key(
        &[
            "eyedropper",
            "pick colour",
            "pick color",
            "colour picker",
            "color picker",
        ],
        "picker",
        "The Eyedropper",
    ),
    key(&["fill", "bucket"], "fill", "Fill"),
    key(
        &["bigger", "bigger brush", "brush bigger", "larger"],
        "bigger",
        "A bigger brush",
    ),
    key(
        &["smaller", "smaller brush", "brush smaller"],
        "smaller",
        "A smaller brush",
    ),
    act(&["next frame", "next"], Does::NextFrame, "The next frame"),
    act(
        &["previous frame", "last frame", "back", "previous"],
        Does::PreviousFrame,
        "The frame before",
    ),
    act(
        &["new frame", "new drawing"],
        Does::NewDrawing,
        "A new drawing after this one",
    ),
    key(&["play", "stop", "pause"], "play", "Play or stop"),
    key(&["onion skin", "onion"], "onion", "Onion skin on or off"),
    key(&["zoom in"], "zoom-in", "Zoom in"),
    key(&["zoom out"], "zoom-out", "Zoom out"),
    key(
        &["fit", "fit to screen", "fit the canvas"],
        "fit",
        "Fit the canvas",
    ),
    key(
        &["flip", "mirror", "flip the view"],
        "mirror",
        "Mirror the view",
    ),
    key(&["select all"], "select-all", "Select all"),
    key(&["deselect", "select none"], "deselect", "Deselect"),
    key(&["save"], "save", "Save"),
];

/// Words people put round a command that don't change it.
const FILLER: [&str; 9] = [
    "please", "the", "a", "an", "krayumi", "now", "uh", "um", "okay",
];

/// What was heard, as words: lower case, letters and digits, filler dropped.
pub fn words(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    clean
        .split_whitespace()
        .filter(|w| !FILLER.contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// How alike two strings are (1: the same; Levenshtein, over the longer).
fn alike(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// The command what was heard asks for: one of its phrases exactly, or the closest one
/// when it's close enough (a word heard a little wrong). None for anything else.
pub fn command_for(text: &str) -> Option<&'static Command> {
    let heard = words(text);
    if heard.is_empty() {
        return None;
    }
    if let Some(c) = COMMANDS
        .iter()
        .find(|c| c.say.iter().any(|p| words(p) == heard))
    {
        return Some(c);
    }
    let heard = heard.as_str();
    let (best, score) = COMMANDS
        .iter()
        .flat_map(|c| c.say.iter().map(move |p| (c, alike(&words(p), heard))))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    (score >= 0.8).then_some(best)
}

/// The words the model is steered towards (its prompt): every phrase.
pub fn prompt() -> String {
    let mut v: Vec<&str> = COMMANDS
        .iter()
        .flat_map(|c| c.say.iter().copied())
        .collect();
    v.dedup();
    let mut p = v.join(". ");
    p.push('.');
    p
}

/// Telling speech from quiet, at [`RATE`]: 20 ms blocks, the room's level followed while
/// it's quiet; speech starts when a block is clearly louder than the room for two blocks
/// running (the 200 ms before it kept), and ends after half a second of quiet (or 4 s).
#[derive(Debug, Clone)]
pub struct Ears {
    /// the room's level (RMS) while quiet
    floor: f32,
    /// the last blocks heard, kept to start a phrase with
    before: std::collections::VecDeque<Vec<f32>>,
    /// a block left over (shorter than one)
    part: Vec<f32>,
    /// the phrase being heard, and the loud blocks before it began
    speech: Option<Vec<f32>>,
    loud: u32,
    quiet: u32,
    /// the phrase's blocks louder than the room (a click has a few: not a phrase)
    voiced: u32,
}

impl Default for Ears {
    fn default() -> Ears {
        Ears {
            floor: 0.004,
            before: Default::default(),
            part: Vec::new(),
            speech: None,
            loud: 0,
            quiet: 0,
            voiced: 0,
        }
    }
}

const BLOCK: usize = (RATE / 50) as usize;
const BEFORE_BLOCKS: usize = 10;
const END_QUIET: u32 = 25;
const LONGEST: usize = (RATE * 4) as usize;
/// The fewest loud blocks a phrase has (160 ms: one short word).
const SHORTEST: u32 = 8;

impl Ears {
    /// Samples heard (at [`RATE`]); each phrase that ended in them.
    pub fn hear(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.part.extend_from_slice(samples);
        let mut out = Vec::new();
        while self.part.len() >= BLOCK {
            let block: Vec<f32> = self.part.drain(..BLOCK).collect();
            if let Some(p) = self.block(block) {
                out.push(p);
            }
        }
        out
    }

    fn block(&mut self, block: Vec<f32>) -> Option<Vec<f32>> {
        let rms = (block.iter().map(|v| v * v).sum::<f32>() / block.len() as f32).sqrt();
        let start = (self.floor * 3.5).max(0.012);
        let keep = (self.floor * 2.0).max(0.008);
        let Some(mut said) = self.speech.take() else {
            if rms > start {
                self.loud += 1;
            } else {
                self.loud = 0;
                // (the room's own level, followed slowly)
                self.floor = (self.floor * 0.95 + rms * 0.05).clamp(0.0005, 0.05);
            }
            self.before.push_back(block);
            if self.loud >= 2 {
                let mut s = Vec::new();
                for b in self.before.drain(..) {
                    s.extend(b);
                }
                self.speech = Some(s);
                self.quiet = 0;
                self.voiced = self.loud;
            } else {
                while self.before.len() > BEFORE_BLOCKS {
                    self.before.pop_front();
                }
            }
            return None;
        };
        said.extend_from_slice(&block);
        if rms < keep {
            self.quiet += 1;
        } else {
            self.quiet = 0;
            self.voiced += 1;
        }
        if self.quiet < END_QUIET && said.len() < LONGEST {
            // (still being said)
            self.speech = Some(said);
            return None;
        }
        let voiced = self.voiced;
        self.loud = 0;
        self.quiet = 0;
        self.voiced = 0;
        (voiced >= SHORTEST).then_some(said)
    }
}

/// Where the model is kept.
pub fn model_path() -> std::path::PathBuf {
    crate::paths::cache_dir().join("voice").join(MODEL_FILE)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Whether `bytes` are the model (its size and SHA-256).
pub fn is_model(bytes: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    bytes.len() as u64 == MODEL_BYTES && hex(&Sha256::digest(bytes)) == MODEL_SHA256
}

/// What the listener says.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// getting the model: bytes so far (of [`MODEL_BYTES`])
    Fetching(u64),
    /// the model is ready and the microphone is listened to
    Listening,
    /// something said, as the model heard it, and the command it is (none: not one)
    Said(String, Option<&'static Command>),
    /// it stopped: why
    Failed(String),
}

/// The listener: a thread with the model, fed the microphone's samples.
pub struct Listener {
    pub rx: Receiver<Heard>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    /// Starts listening to `input` (samples at `rate`, taken from what it keeps), getting
    /// the model first if it isn't here. `wake` is called after each thing it says.
    pub fn start(
        input: Arc<krayumi_sound::record::Shared>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Listener {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let thread = std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || {
                let say = |h: Heard| {
                    let _ = tx.send(h);
                    wake();
                };
                if let Err(e) = listen(&input, &st, &say) {
                    say(Heard::Failed(e));
                }
            })
            .ok();
        Listener { rx, stop, thread }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The model's file: the one kept, or downloaded now (checked) and kept.
fn model(stop: &AtomicBool, say: &dyn Fn(Heard)) -> Result<std::path::PathBuf, String> {
    let path = model_path();
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == MODEL_BYTES) {
        return Ok(path);
    }
    say(Heard::Fetching(0));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut r = agent
        .get(MODEL_URL)
        .call()
        .map_err(|e| format!("couldn't get the speech model: {e}"))?;
    let mut rd = r
        .body_mut()
        .with_config()
        .limit(MODEL_BYTES + 1024)
        .reader();
    let mut bytes = Vec::with_capacity(MODEL_BYTES as usize);
    let mut buf = vec![0u8; 1 << 16];
    let mut told = 0u64;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let n = std::io::Read::read(&mut rd, &mut buf)
            .map_err(|e| format!("the speech model's download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() as u64 - told > 1 << 20 {
            told = bytes.len() as u64;
            say(Heard::Fetching(told));
        }
    }
    if !is_model(&bytes) {
        return Err("the speech model that came isn't the right one".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::paths::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The thread's work: the model loaded, then the microphone heard and phrases told.
fn listen(
    input: &krayumi_sound::record::Shared,
    stop: &AtomicBool,
    say: &dyn Fn(Heard),
) -> Result<(), String> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    let path = model(stop, say)?;
    // (whisper.cpp's own messages kept off the terminal)
    whisper_rs::install_logging_hooks();
    let ctx = WhisperContext::new_with_params(&path, WhisperContextParameters::default())
        .map_err(|e| format!("the speech model didn't load: {e}"))?;
    let mut state = ctx
        .create_state()
        .map_err(|e| format!("the speech model didn't start: {e}"))?;
    let prompt = prompt();
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 4) as i32;
    // (what was kept before is old: from now on)
    input.kept.lock().unwrap_or_else(|e| e.into_inner()).clear();
    say(Heard::Listening);
    let mut ears = Ears::default();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(60));
        if input.failed.load(Ordering::Relaxed) {
            return Err("the microphone stopped".into());
        }
        let block = std::mem::take(&mut *input.kept.lock().unwrap_or_else(|e| e.into_inner()));
        if block.is_empty() {
            continue;
        }
        let rate = input.rate.load(Ordering::Relaxed).max(1);
        let at16 = if rate == RATE {
            block
        } else {
            krayumi_sound::decode::resample(&block, rate, RATE)
        };
        for mut phrase in ears.hear(&at16) {
            // (the model wants a second at least)
            if phrase.len() < RATE as usize + RATE as usize / 10 {
                phrase.resize(RATE as usize + RATE as usize / 10, 0.0);
            }
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_language(Some("en"));
            params.set_n_threads(threads);
            params.set_no_context(true);
            params.set_single_segment(true);
            params.set_no_timestamps(true);
            params.set_suppress_blank(true);
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            params.set_initial_prompt(&prompt);
            if state.full(params, &phrase).is_err() {
                continue;
            }
            let text: String = state
                .as_iter()
                .filter_map(|seg| seg.to_str_lossy().ok().map(|t| t.into_owned()))
                .collect::<Vec<_>>()
                .join(" ");
            let text = text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            say(Heard::Said(text.clone(), command_for(&text)));
        }
    }
    Ok(())
}

/// What a command does, done to the shell: a shortcut pressed as its key, or an action.
pub fn run(c: &Command, key_taps: &mut Vec<&'static str>, actions: &mut Vec<Action>) {
    match c.does {
        Does::Key(id) => key_taps.push(id),
        Does::Undo => actions.push(Action::Undo),
        Does::Redo => actions.push(Action::Redo),
        Does::NewLayer => actions.push(Action::NewLayer),
        Does::NewDrawing => actions.push(Action::NewDrawing),
        Does::NextFrame => actions.push(Action::NextFrame),
        Does::PreviousFrame => actions.push(Action::PreviousFrame),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_heard_finds_its_command() {
        let name = |t: &str| command_for(t).map(|c| c.name);
        assert_eq!(name("Undo."), Some("Undo"));
        assert_eq!(name(" Redo!"), Some("Redo"));
        assert_eq!(name("New layer, please."), Some("A new layer"));
        assert_eq!(name("next frame"), Some("The next frame"));
        assert_eq!(name("Zoom in."), Some("Zoom in"));
        assert_eq!(name("pick color"), Some("The Eyedropper"));
        // a word heard a little wrong
        assert_eq!(name("Brush bigga"), Some("A bigger brush"));
        assert_eq!(name("Eraser."), Some("The Eraser"));
        // anything else is let go
        assert_eq!(name("Thank you."), None);
        assert_eq!(name("What a lovely day it is"), None);
        assert_eq!(name(""), None);
        assert_eq!(name("..."), None);
    }

    #[test]
    fn every_command_presses_a_real_shortcut() {
        for c in COMMANDS {
            if let Does::Key(id) = c.does {
                assert!(
                    crate::shell::shortcuts::ACTIONS.iter().any(|a| a.id == id),
                    "{id} isn't a shortcut"
                );
            }
            // each of its phrases finds it (no two commands share a phrase)
            for p in c.say {
                assert_eq!(command_for(p).map(|x| x.name), Some(c.name), "{p}");
            }
        }
        assert!(prompt().contains("new layer") && prompt().ends_with('.'));
    }

    fn tone(secs: f32, amp: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize)
            .map(|i| (i as f32 / RATE as f32 * 220.0 * std::f32::consts::TAU).sin() * amp)
            .collect()
    }

    fn hiss(secs: f32, amp: f32) -> Vec<f32> {
        let mut x = 12345u32;
        (0..(secs * RATE as f32) as usize)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 8) as f32 / (1u32 << 24) as f32 * 2.0 * amp - amp
            })
            .collect()
    }

    /// A phrase said in a quiet room is heard once, whole (with a little before it); the
    /// room's hiss and a click aren't phrases.
    #[test]
    fn a_phrase_is_told_from_the_quiet() {
        let mut ears = Ears::default();
        let mut got = Vec::new();
        // (in small blocks, as the microphone hands them over)
        let mut feed = |s: Vec<f32>, got: &mut Vec<Vec<f32>>| {
            for chunk in s.chunks(441) {
                got.extend(ears.hear(chunk));
            }
        };
        feed(hiss(1.0, 0.003), &mut got);
        assert!(got.is_empty());
        feed(tone(0.6, 0.2), &mut got);
        feed(hiss(1.0, 0.003), &mut got);
        assert_eq!(got.len(), 1);
        let secs = got[0].len() as f32 / RATE as f32;
        assert!((0.8..1.6).contains(&secs), "{secs} s");
        // a click is too short to be said
        feed(tone(0.06, 0.3), &mut got);
        feed(hiss(1.0, 0.003), &mut got);
        assert_eq!(got.len(), 1);
        // talking on and on is cut at 4 s
        feed(tone(6.0, 0.2), &mut got);
        assert!(got.len() >= 2 && got[1].len() <= LONGEST + BLOCK * (BEFORE_BLOCKS + 1));
    }

    #[test]
    fn the_model_is_checked_before_it_is_kept() {
        assert!(!is_model(b"not a model"));
        assert_eq!(MODEL_SHA256.len(), 64);
        assert!(model_path().ends_with(MODEL_FILE));
    }
}
