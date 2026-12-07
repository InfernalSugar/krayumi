//! "Krayumi closed unexpectedly": shown once at the start after a crash (`crate::crash`
//! wrote its report), or when the window opened again after the graphics device was lost.
//! It offers the work the recovery copies kept, the report (in a folder), and a bug report
//! with the crash in it, sent only if the person presses Send in that window.
//! Help › Crash reports… opens it on the latest report at any time.

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::crash::Crash;
use crate::shell::engine::files::{self, recovery};
use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

/// Help's menu item.
pub const ITEM: &str = "Crash reports…";
const NAME: &str = "dialog/crash";
const SIZE: (f32, f32) = (600.0, 400.0);
/// …after a lost device (less to say).
const LOST_SIZE: (f32, f32) = (600.0, 300.0);

/// The window's state (in [`State::crash`]).
#[derive(Debug, Clone, Default)]
pub struct CrashUi {
    pub open: bool,
    was: bool,
    /// the report shown (the last run's at the start; the latest, from Help)
    pub found: Option<Crash>,
    /// the window was opened again after the graphics device was lost
    pub lost_device: bool,
    /// opened from Help (not at the start)
    pub asked: bool,
}

/// Help › Crash reports…: the latest report, or word that there are none.
pub fn open_latest(s: &mut State) {
    s.crash.found = crate::crash::reports()
        .first()
        .and_then(|p| crate::crash::read(p));
    s.crash.lost_device = false;
    s.crash.asked = true;
    s.crash.open = true;
}

/// The bug report's text for a crash: a line, then the report (cut to fit).
pub fn report_text(c: &Crash) -> String {
    let head = "Krayumi closed by itself. The crash report:\n\n";
    let room = crate::bug_report::MAX_TEXT - head.chars().count() - 20;
    let mut body: String = c.text.chars().take(room).collect();
    if body.chars().count() < c.text.chars().count() {
        body.push_str("\n[…cut]");
    }
    format!("{head}{body}")
}

/// The window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.crash.open && !s.crash.was {
        return;
    }
    let mut open = s.crash.open;
    let mut was = s.crash.was;
    let found = s.crash.found.clone();
    let lost = s.crash.lost_device;
    let asked = s.crash.asked;
    let copies = if asked || lost {
        0
    } else {
        recovery::list().len()
    };
    let heading = if lost {
        "The graphics card stopped responding"
    } else if found.is_none() {
        "Crash reports"
    } else if asked {
        "The last crash"
    } else {
        "Krayumi closed unexpectedly"
    };
    #[derive(PartialEq)]
    enum Do {
        Nothing,
        Recover,
        Report,
        Folder,
        Close,
    }
    let mut act = Do::Nothing;
    let size = if lost { LOST_SIZE } else { SIZE };
    kit::modal(f, NAME, &mut open, &mut was, win, size, heading, |f| {
        let t = f.theme();
        f.alloc(0.0, 4.0);
        if lost {
            kit::text(
                f,
                "Krayumi started it again and reopened your work from its last recovery copy, so nothing needed closing.",
                14.0,
                t.ink,
                600,
            );
            kit::text(
                f,
                "The copy is made every few seconds while there are unsaved changes (Settings › Files): check the last strokes you made, and save.",
                13.0,
                subtle(),
                500,
            );
        } else if let Some(c) = &found {
            if !asked {
                kit::text(
                    f,
                    "Sorry about that. Krayumi stopped because of a problem in the app, not anything you did.",
                    14.0,
                    t.ink,
                    600,
                );
            }
            // the reason, as the report has it
            let r = f.alloc(0.0, 0.0);
            let h = kit::text_height(f, &c.what, 12.0, 500, r.w - 24.0) + 20.0;
            let r = f.alloc(0.0, h);
            f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(12.0));
            kit::put_line(
                f,
                &c.what,
                r.x + 12.0,
                r.y + 10.0,
                12.0,
                t.ink,
                500,
                Some(r.w - 24.0),
            );
            if !asked {
                let line = match copies {
                    0 => "No unsaved work was waiting: everything had been saved.".to_string(),
                    1 => "The changes you hadn't saved were kept in a recovery copy.".to_string(),
                    n => format!("The changes you hadn't saved were kept in {n} recovery copies."),
                };
                kit::text(f, &line, 13.0, subtle(), 500);
            }
            kit::text(
                f,
                "A crash report was written on this computer. Nothing is sent unless you report it: you'll see the report before it goes.",
                13.0,
                subtle(),
                500,
            );
        } else {
            kit::text(
                f,
                "No crash reports: Krayumi hasn't closed unexpectedly.",
                14.0,
                t.ink,
                600,
            );
        }
        f.alloc(0.0, 8.0);
        // the buttons, in a row: the main one first
        let r = f.alloc(0.0, 44.0);
        let mut x = r.x;
        let mut pill = |f: &mut Frame, name: &str, text: &str, kind: Kind| -> bool {
            let w = kit::pill_width(f, text);
            let hit = kit::pill(
                f,
                &format!("{NAME}/{name}"),
                Rect::new(x, r.y, w, 44.0),
                text,
                kind,
                true,
            );
            x += w + 8.0;
            hit
        };
        if copies > 0 && pill(f, "recover", "Recover my work", Kind::Primary) {
            act = Do::Recover;
        }
        if (found.is_some() || lost) && pill(f, "report", "Report it…", Kind::Secondary) {
            act = Do::Report;
        }
        if found.is_some() && pill(f, "folder", "Show the report", Kind::Ghost) {
            act = Do::Folder;
        }
        let close_kind = if copies > 0 {
            Kind::Ghost
        } else {
            Kind::Primary
        };
        if pill(f, "close", "Close", close_kind) {
            act = Do::Close;
        }
    });
    match act {
        Do::Recover => {
            s.actions
                .push(Action::File(files::RECOVER_SHOW.to_string()));
            open = false;
        }
        Do::Report => {
            s.bug.show();
            s.bug.title = if lost {
                "The graphics card stopped responding".into()
            } else {
                "Krayumi closed unexpectedly".into()
            };
            s.bug.what = match &found {
                Some(c) if !lost => report_text(c),
                _ => {
                    "The graphics device was lost while I was working; Krayumi reopened the window."
                        .into()
                }
            };
            open = false;
        }
        Do::Folder => {
            if crate::shell::dialog::system_windows_allowed() {
                let d = crate::crash::dir();
                let _ = if cfg!(windows) {
                    std::process::Command::new("explorer").arg(&d).spawn()
                } else {
                    std::process::Command::new("xdg-open").arg(&d).spawn()
                };
            }
        }
        Do::Close => open = false,
        Do::Nothing => {}
    }
    if !open && s.crash.open {
        // (said once: the next start says nothing)
        if !s.crash.asked {
            crate::crash::seen();
        }
        s.crash.lost_device = false;
        s.crash.asked = false;
    }
    s.crash.open = open;
    s.crash.was = was;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_report_fits_a_bug_report() {
        let c = Crash {
            what: "boom".into(),
            text: "x".repeat(20_000),
            ..Default::default()
        };
        let t = report_text(&c);
        assert!(t.chars().count() <= crate::bug_report::MAX_TEXT);
        assert!(t.ends_with("[…cut]"));
        let short = Crash {
            text: "Where: a.rs:1".into(),
            ..Default::default()
        };
        assert!(report_text(&short).ends_with("Where: a.rs:1"));
    }

    /// After a lost device the window reopens the project's recovery copy if there is one,
    /// else its file.
    #[test]
    fn a_lost_device_reopens_the_recovery_copy_or_the_file() {
        use crate::shell::{Reopen, RunOptions, reopened};
        let d = std::env::temp_dir().join(format!("krayumi-reopen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let rec = d.join("copy.ppstudio");
        std::fs::write(&rec, b"x").unwrap();
        let file = d.join("mine.ppstudio");
        let o = reopened(
            RunOptions::default(),
            Reopen {
                recovery: Some(rec.clone()),
                path: Some(file.clone()),
            },
        );
        assert_eq!(o.recover, Some(rec.clone()));
        assert!(o.open.is_none() && o.lost_device);
        // (a copy that isn't there: the file)
        let o = reopened(
            o,
            Reopen {
                recovery: Some(d.join("gone.ppstudio")),
                path: Some(file.clone()),
            },
        );
        assert_eq!(o.open.as_deref(), Some(file.to_string_lossy().as_ref()));
        assert!(o.recover.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
