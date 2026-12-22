//! Krayumi, native.
//!
//!   krayumi                                  the app (the shell, Phase 2)
//!   krayumi --help | --version               this text, or the version (no window)
//!   krayumi path.krayumi                     …with that project open
//!   krayumi --export a.krayumi b.krayumi     each project exported in turn (no window): every
//!               [--format mp4] [--stage final]   scene, as mp4, gif, png, webm, mov or apng, the
//!               [--out-dir folder]               final picture (or --stage all); beside each
//!                                                project unless --out-dir; exit 1 if any failed
//!   krayumi --render animate --out a.png     a workspace drawn off-screen, as PNG
//!                                              (--high-contrast: in high contrast)
//!               [--size 1440x900] [--scale 1]    (no window anywhere: for checks); or the
//!                                                app's own windows: home (the start page),
//!                                                new, settings, about, licences
//!   krayumi --pen-check [--replay 10] …      Phase 1's pen check (see pencheck.rs)
//!   krayumi --perf-check [--json p.json]     the performance budgets: 1080p, 32 layers at
//!                                                24 frames a second, and memory (no window;
//!                                                exit 1 when one is missed: perfcheck.rs)
//!   krayumi --devtools-replay s.json …       a recorded stroke run again, timed (local
//!               [--repeat 3] [--hold 600]        builds with devtools only: docs/DEVTOOLS.md)
//!               [--drag 60]
//!   krayumi --quit-after 5 --stats s.json    the app, closing after 5 s and saving how
//!                                                it ran (startup, each frame: its input,
//!                                                when shown; the view; the state): for checks
//!               [--save-doc d.png]               …and the document as a PNG on quitting
//!               [--workspace draw]               …starting in that workspace
//!               [--host] [--join pp1-…]          …hosting a session (the invite printed to
//!               [--name Ana]                     stdout) or joining one, as Ana: checks
//!                                                only (no relay: the same machine or network)
//!               [--start-page]                   …on the start page (checks otherwise start
//!                                                on the demo project)

mod pencheck;

use krayumi_native::{shell, state};

/// Options that take a value, and those that don't.
const WITH_VALUE: &[&str] = &[
    "--render",
    "--room",
    "--format",
    "--stage",
    "--out-dir",
    "--size",
    "--scale",
    "--out",
    "--quit-after",
    "--stats",
    "--save-doc",
    "--workspace",
    "--join",
    "--name",
    "--devtools-replay",
    "--repeat",
    "--hold",
    "--drag",
];
const ON_THEIR_OWN: &[&str] = &["--host", "--start-page", "--high-contrast", "--export"];

/// What's wrong with the command line, if anything: an option the app doesn't know, one
/// missing its value, or an argument that isn't a project. (Anything unknown stops here,
/// before a window could open.)
fn check_args(a: &[String]) -> Result<(), String> {
    let mut i = 0;
    while i < a.len() {
        let x = a[i].as_str();
        if WITH_VALUE.contains(&x) {
            if a.get(i + 1).is_none_or(|v| v.starts_with("--")) {
                return Err(format!("{x} needs a value"));
            }
            i += 2;
            continue;
        }
        if ON_THEIR_OWN.contains(&x) || krayumi_native::paths::is_project_file(x) {
            i += 1;
            continue;
        }
        return Err(if x.starts_with('-') {
            format!("unknown option {x}")
        } else {
            format!("{x} isn't a project (.krayumi)")
        });
    }
    Ok(())
}

/// The usage: this file's own header.
fn usage() -> String {
    include_str!("main.rs")
        .lines()
        .take_while(|l| l.starts_with("//!"))
        .map(|l| l.trim_start_matches("//!").strip_prefix(' ').unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The settings' names from before the app was called Krayumi (PENCILPILOT_HOME …) still
/// work: each is read as its new name (KRAYUMI_HOME …) when that isn't set.
const LEGACY_ENV_PREFIX: &str = "PENCILPILOT_";

fn old_settings_names() {
    for (k, v) in std::env::vars_os() {
        let Some(rest) = k.to_str().and_then(|k| k.strip_prefix(LEGACY_ENV_PREFIX)) else {
            continue;
        };
        let now = format!("KRAYUMI_{rest}");
        if std::env::var_os(&now).is_none() {
            // SAFETY: at the very start, before any thread is made
            unsafe { std::env::set_var(now, v) };
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // (before any thread starts: what the threads decoding and styling ahead free is kept
    // for everyone, not held thread by thread)
    #[cfg(target_os = "linux")]
    krayumi_window::memory::share_freed_memory();
    old_settings_names();
    // a panic writes a crash report; the next start shows it
    krayumi_native::crash::install();
    // the layers may take half the computer's memory
    brush::set_default_memory_budget(krayumi_native::sysmem::layer_budget());
    krayumi_native::paths::move_old_folders();
    // (drawings a crashed run left on disk past its memory for frames)
    {
        use krayumi_native::shell::engine::frames::store::clear_left_behind;
        clear_left_behind(&krayumi_native::paths::cache_dir().join("frames"));
        let own = krayumi_native::settings::load().frames_folder;
        if !own.trim().is_empty() {
            clear_left_behind(std::path::Path::new(own.trim()));
        }
    }
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.iter().any(|x| x == "--help" || x == "-h") {
        println!("{}", usage());
        return Ok(());
    }
    if a.iter().any(|x| x == "--version" || x == "-V") {
        println!("krayumi {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let val = |name: &str| {
        a.iter()
            .position(|x| x == name)
            .and_then(|i| a.get(i + 1))
            .cloned()
    };
    if a.iter().any(|x| x == "--pen-check") {
        return pencheck::run();
    }
    if a.iter().any(|x| x == "--perf-check") {
        if let Err(e) = krayumi_native::perfcheck::run(val("--json")) {
            eprintln!("krayumi: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if let Err(e) = check_args(&a) {
        eprintln!("krayumi: {e}\n\n{}", usage());
        std::process::exit(2);
    }
    // the app's log: this run's notable events, for a bug report to carry if asked
    krayumi_native::applog::start();
    if let Some(stroke) = val("--devtools-replay") {
        #[cfg(feature = "devtools")]
        {
            let n = |k: &str| val(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            return krayumi_native::devtools::replay_cli(
                &stroke,
                krayumi_native::devtools::ReplayOptions {
                    repeat: n("--repeat").max(1) as u32,
                    hold_ms: n("--hold"),
                    drag: n("--drag") as u32,
                },
            );
        }
        #[cfg(not(feature = "devtools"))]
        return Err(format!(
            "{stroke}: this build has no devtools (a local build with --features devtools has)"
        )
        .into());
    }
    if a.iter().any(|x| x == "--export") {
        // (each project named, one after another; a line each)
        let paths: Vec<std::path::PathBuf> = a
            .iter()
            .filter(|x| krayumi_native::paths::is_project_file(x))
            .map(std::path::PathBuf::from)
            .collect();
        let dir = val("--out-dir").map(std::path::PathBuf::from);
        return shell::engine::batch::command_line(
            &paths,
            &val("--format").unwrap_or_else(|| "mp4".into()),
            &val("--stage").unwrap_or_else(|| "final".into()),
            dir.as_deref(),
        )
        .map_err(Into::into);
    }
    // a room on Krayumi's server (S17-T06): no window
    if let Some(dir) = val("--room") {
        return krayumi_native::room::run(std::path::Path::new(&dir)).map_err(Into::into);
    }
    if let Some(ws) = val("--render") {
        let mut s = match shell::screen_state(&ws) {
            Some(s) => s,
            None => {
                let mut s = state::State::demo();
                s.workspace = state::Workspace::parse(&ws).ok_or_else(|| {
                    format!(
                        "no workspace or window {ws}: animate, draw, colour, review, home, \
                         new, settings, settings-pen, settings-brushes, about, licences, brushes, \
                         brushes-paint, brushes-search or brushes-favourites"
                    )
                })?;
                s
            }
        };
        let (w, h) = val("--size")
            .and_then(|v| {
                v.split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            })
            .unwrap_or((1440, 900));
        let scale = val("--scale").and_then(|v| v.parse().ok()).unwrap_or(1.0);
        let out = val("--out").unwrap_or_else(|| format!("{ws}.png"));
        if a.iter().any(|x| x == "--high-contrast") {
            s.settings.high_contrast = true;
        }
        return shell::render_png(&mut s, w, h, scale, &out);
    }
    let workspace = match val("--workspace") {
        Some(ws) => Some(
            state::Workspace::parse(&ws)
                .ok_or_else(|| format!("no workspace {ws}: animate, draw, colour or review"))?,
        ),
        None => None,
    };
    // the system's own windows (file dialog, file manager) only for a normal start, never for
    // a check (which closes itself or records how it ran)
    let check = a.iter().any(|x| x == "--quit-after" || x == "--stats");
    if !check {
        shell::dialog::allow_system_windows();
        // (and the system's sound output: a check plays to a silent one)
        shell::engine::sound::allow_sound();
    }
    // drawing together without the interface: for checks only (they never use a relay)
    let together = if a.iter().any(|x| x == "--host") {
        Some(shell::engine::together::net::Start::Host)
    } else {
        val("--join").map(shell::engine::together::net::Start::Join)
    };
    if together.is_some() && !check {
        return Err("--host and --join are for checks: with --quit-after or --stats".into());
    }
    // (local builds with devtools: the recording starts with the app)
    #[cfg(feature = "devtools")]
    krayumi_native::devtools::start();
    shell::run_window(shell::RunOptions {
        quit_after: val("--quit-after").and_then(|v| v.parse::<f64>().ok()),
        stats: val("--stats"),
        save_doc: val("--save-doc"),
        workspace,
        open: a
            .iter()
            .find(|x| krayumi_native::paths::is_project_file(x))
            .cloned(),
        together,
        name: val("--name"),
        start_page: a.iter().any(|x| x == "--start-page"),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::check_args;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn anything_unknown_is_refused_before_a_window() {
        assert!(check_args(&args("")).is_ok());
        assert!(check_args(&args("a.krayumi")).is_ok());
        // (an older project, from before the rename, still opens)
        assert!(check_args(&args("a.ppstudio")).is_ok());
        assert!(check_args(&args("A.KRAYUMI")).is_ok());
        assert!(check_args(&args("--quit-after 5 --stats s.json --host --name Ana")).is_ok());
        assert!(check_args(&args("--frobnicate")).is_err());
        assert!(check_args(&args("notes.txt")).is_err());
        assert!(check_args(&args("--stats")).is_err(), "a value is missing");
        assert!(
            check_args(&args("--stats --host")).is_err(),
            "a value is missing"
        );
    }
}
