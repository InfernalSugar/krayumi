//! Voice commands in the app (S15-T18): listening while Settings has them on (the
//! microphone picked, or the system's own), what's heard done, and their part of Settings ›
//! General: what it's doing, the microphone it listens to (and the others to pick), and
//! every command with what it does. The listening itself is [`crate::voice`].

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use krayumi_sound::record::{self, Input, Recorder};
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::settings::Settings;
use crate::shell::kit;
use crate::state::State;
use crate::voice::{self, COMMANDS, Heard, Listener, MODEL_BYTES};

/// "Voice: <words>": the words done as if heard (the help's preview, and checks).
pub const SAY: &str = "Voice: ";

/// Listening now: the microphone (kept open on this thread), the listener, and which input.
struct On {
    _mic: Recorder,
    listener: Listener,
    input: Option<String>,
}

/// What Settings shows: what it's doing, the last thing heard, the microphone in use.
#[derive(Debug, Clone, Default)]
struct Status {
    doing: String,
    heard: String,
    mic: String,
    /// it couldn't start with these (Settings unchanged since: not tried again)
    failed_with: Option<Option<String>>,
}

thread_local! {
    static ON: RefCell<Option<On>> = const { RefCell::new(None) };
    static STATUS: RefCell<Status> = RefCell::new(Status::default());
    static WAKE: RefCell<Option<Arc<dyn Fn() + Send + Sync>>> = const { RefCell::new(None) };
    /// the inputs found, and when (listed again every few seconds while Settings shows them)
    static INPUTS: RefCell<(Option<Instant>, Vec<Input>, Option<String>)> =
        const { RefCell::new((None, Vec::new(), None)) };
}

/// The window's wake-up, so what's heard is done at once (set once at start).
pub fn set_waker(wake: Arc<dyn Fn() + Send + Sync>) {
    WAKE.with(|w| *w.borrow_mut() = Some(wake));
}

/// Whether it's listening.
pub fn listening() -> bool {
    ON.with(|o| o.borrow().is_some())
}

fn set_doing(t: impl Into<String>) {
    STATUS.with(|s| s.borrow_mut().doing = t.into());
}

/// A microphone's name: the one picked, or the system's own.
fn mic_name(input: &Option<String>) -> String {
    match input {
        Some(id) => record::inputs()
            .into_iter()
            .find(|i| &i.id == id)
            .map_or_else(|| id.clone(), |i| i.name),
        None => record::default_input_name().map_or_else(
            || "The system's own microphone".to_string(),
            |n| format!("{n} (the system's own)"),
        ),
    }
}

/// Listening started or stopped to match Settings (and started again on another input),
/// then what it heard done. Whether anything happened.
pub fn tick(s: &mut State) -> bool {
    let want = s.settings.voice_commands;
    let input = s.settings.voice_input.clone();
    let running_on = ON.with(|o| o.borrow().as_ref().map(|on| on.input.clone()));
    match (want, running_on) {
        (false, Some(_)) => {
            ON.with(|o| *o.borrow_mut() = None);
            STATUS.with(|st| *st.borrow_mut() = Status::default());
        }
        (false, None) => {
            STATUS.with(|st| st.borrow_mut().failed_with = None);
        }
        (true, Some(now)) if now != input => {
            ON.with(|o| *o.borrow_mut() = None);
            start(input);
        }
        (true, None) => {
            if STATUS.with(|st| st.borrow().failed_with.as_ref() != Some(&input)) {
                start(input);
            }
        }
        _ => {}
    }
    let heard: Vec<Heard> = ON.with(|o| {
        o.borrow()
            .as_ref()
            .map(|on| on.listener.rx.try_iter().collect())
            .unwrap_or_default()
    });
    let any = !heard.is_empty();
    for h in heard {
        match h {
            Heard::Fetching(got) => set_doing(format!(
                "Getting the speech model (once): {} of {} MB",
                got / 1_000_000,
                MODEL_BYTES / 1_000_000
            )),
            Heard::Listening => set_doing("Listening"),
            Heard::Said(text, command) => {
                let line = match command {
                    Some(c) => {
                        voice::run(c, &mut s.key_taps, &mut s.actions);
                        format!("Heard “{text}”: {}", c.name)
                    }
                    None => format!("Heard “{text}” (not a command)"),
                };
                if command.is_some() {
                    s.project.note = line.clone();
                }
                STATUS.with(|st| st.borrow_mut().heard = line);
            }
            Heard::Failed(why) => {
                let input = ON.with(|o| o.borrow_mut().take().map(|on| on.input));
                STATUS.with(|st| {
                    let mut st = st.borrow_mut();
                    st.doing = format!("Stopped: {why}");
                    st.failed_with = input;
                });
            }
        }
    }
    any
}

fn start(input: Option<String>) {
    let mic = mic_name(&input);
    match Recorder::open(input.as_deref()) {
        Ok(rec) => {
            rec.start(Instant::now());
            let wake = WAKE
                .with(|w| w.borrow().clone())
                .unwrap_or_else(|| Arc::new(|| {}));
            let listener = Listener::start(rec.shared.clone(), wake);
            STATUS.with(|st| {
                *st.borrow_mut() = Status {
                    doing: if std::fs::metadata(voice::model_path()).is_ok() {
                        "Loading the speech model".into()
                    } else {
                        "Getting the speech model (once)".into()
                    },
                    mic,
                    ..Status::default()
                }
            });
            ON.with(|o| {
                *o.borrow_mut() = Some(On {
                    _mic: rec,
                    listener,
                    input,
                })
            });
        }
        Err(why) => STATUS.with(|st| {
            *st.borrow_mut() = Status {
                doing: format!("Can't listen: {why}"),
                mic,
                failed_with: Some(input),
                ..Status::default()
            }
        }),
    }
}

/// "Voice: <words>" done as if heard.
pub fn apply(s: &mut State, name: &str) -> bool {
    let Some(words) = name.strip_prefix(SAY) else {
        return false;
    };
    if let Some(c) = voice::command_for(words) {
        voice::run(c, &mut s.key_taps, &mut s.actions);
        s.project.note = format!("Heard “{}”: {}", words.trim(), c.name);
    }
    true
}

/// The inputs found (listed again every few seconds), and the system's own's name.
fn inputs() -> (Vec<Input>, Option<String>) {
    INPUTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.0.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            *c = (
                Some(Instant::now()),
                record::inputs(),
                record::default_input_name(),
            );
        }
        (c.1.clone(), c.2.clone())
    })
}

/// Settings › General's part when voice commands are on: what it's doing, the microphone in
/// use and the others to pick, and every command.
pub fn settings_part(f: &mut Frame, st: &mut Settings) {
    let t = f.theme();
    let status = STATUS.with(|s| s.borrow().clone());
    let model_here = std::fs::metadata(voice::model_path()).is_ok();
    if !model_here {
        kit::text(
            f,
            &format!(
                "The first time, it downloads its speech model ({} MB) from Hugging Face; after that it works offline, and nothing you say leaves this computer.",
                MODEL_BYTES / 1_000_000
            ),
            12.0,
            kit::subtle(),
            500,
        );
    }
    if !status.doing.is_empty() {
        kit::text(f, &status.doing, 13.0, t.ink, 700);
    }
    if !status.heard.is_empty() {
        kit::text(f, &status.heard, 12.0, kit::subtle(), 600);
    }
    // the microphone: the one in use, then the choice
    let (found, own) = inputs();
    let in_use = if status.mic.is_empty() {
        match &st.voice_input {
            Some(id) => found
                .iter()
                .find(|i| &i.id == id)
                .map_or_else(|| id.clone(), |i| i.name.clone()),
            None => own.clone().map_or_else(
                || "The system's own microphone".into(),
                |n| format!("{n} (the system's own)"),
            ),
        }
    } else {
        status.mic.clone()
    };
    kit::text(f, &format!("Microphone in use: {in_use}"), 13.0, t.ink, 600);
    let mut rows: Vec<(Option<String>, String)> = vec![(
        None,
        own.map_or_else(
            || "The system's own".into(),
            |n| format!("The system's own ({n})"),
        ),
    )];
    rows.extend(
        found
            .iter()
            .take(8)
            .map(|i| (Some(i.id.clone()), i.name.clone())),
    );
    for (k, (id, name)) in rows.iter().enumerate() {
        let picked = *id == st.voice_input;
        let r = f.alloc(0.0, 34.0);
        let rr = Rect::new(r.x, r.y + 2.0, r.w.min(520.0), 30.0);
        if kit::pill(
            f,
            &format!("settings/voice-input/{k}"),
            rr,
            &format!("{} {name}", if picked { "●" } else { "○" }),
            if picked { Kind::Secondary } else { Kind::Ghost },
            true,
        ) && !picked
        {
            st.voice_input = id.clone();
        }
    }
    // every command
    f.alloc(0.0, 4.0);
    kit::text(f, "What you can say", 13.0, t.ink, 700);
    for c in COMMANDS {
        let said = c
            .say
            .iter()
            .map(|p| format!("“{p}”"))
            .collect::<Vec<_>>()
            .join(", ");
        kit::text(f, &format!("{said}: {}", c.name), 12.0, kit::subtle(), 500);
    }
}

/// (checks) what Settings shows as doing
#[cfg(test)]
pub fn doing() -> String {
    STATUS.with(|s| s.borrow().doing.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;

    #[test]
    fn words_said_do_their_command() {
        let mut s = State::demo();
        assert!(apply(&mut s, "Voice: undo"));
        assert!(apply(&mut s, "Voice: new layer, please"));
        assert!(apply(&mut s, "Voice: bigger"));
        assert!(apply(&mut s, "Voice: what a nice day"));
        assert_eq!(s.actions, [Action::Undo, Action::NewLayer]);
        assert_eq!(s.key_taps, ["bigger"]);
        assert!(s.project.note.contains("A bigger brush"));
        assert!(!apply(&mut s, "Draw together"));
    }

    #[test]
    fn off_in_settings_nothing_listens() {
        let mut s = State::demo();
        s.settings.voice_commands = false;
        assert!(!tick(&mut s));
        assert!(!listening());
        assert_eq!(doing(), "");
    }
}
