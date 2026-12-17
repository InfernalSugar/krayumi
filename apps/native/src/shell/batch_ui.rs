//! The Batch export window (S23-T11), from the Cut tray's menu: a queue of projects (or
//! cuts of this one), each with its format and stage, where the files go, Start and Stop,
//! and how each one went. The queue runs on a thread of its own: the app goes on being used
//! while it exports (`engine/batch.rs`).

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::batch::{CLOSE, FORMATS, ItemState, PREFIX, STAGES};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 640.0;
const H: f32 = 560.0;
/// Items shown at a time.
const ROWS: usize = 7;

thread_local! {
    /// The dialog asked, and what for ("add" a project, or the "folder").
    static ASKED: RefCell<Option<(&'static str, Asked)>> = const { RefCell::new(None) };
}

fn poll(f: &mut Frame, s: &mut State) {
    let got = ASKED.with(|x| {
        let mut x = x.borrow_mut();
        let (what, a) = x.as_ref()?;
        let what = *what;
        let ans = a.answer();
        if ans.is_some() {
            *x = None;
        }
        Some((what, ans))
    });
    let Some((what, ans)) = got else { return };
    let Some(ans) = ans else {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
        return;
    };
    if let Some(p) = ans {
        s.actions.push(Action::Other(format!(
            "{PREFIX}{what} {}",
            p.to_string_lossy()
        )));
    }
}

fn ask(what: &'static str) {
    if ASKED.with(|x| x.borrow().is_some()) {
        return;
    }
    let a = if what == "folder" {
        dialog::ask_folder("Where the exported files go")
    } else {
        dialog::ask(Ask {
            title: "A project to add to the queue".into(),
            save: false,
            name: None,
            filters: vec![(
                "Krayumi project".into(),
                vec!["*.krayumi".into(), "*.ppstudio".into()],
            )],
        })
    };
    ASKED.with(|x| *x.borrow_mut() = Some((what, a)));
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    if !s.batch.open {
        return;
    }
    let r = Rect::new(
        area.x + (area.w - W) / 2.0,
        area.y + (area.h - H.min(area.h - 32.0)) / 2.0,
        W,
        H.min(area.h - 32.0),
    );
    let ui = s.batch.clone();
    let mut acts: Vec<String> = Vec::new();
    let mut want: Option<&'static str> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Batch export", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(18.0), 8.0, |f| {
            f.heading("Batch export");
            kit::text(
                f,
                "Each one is exported from its saved file, one after another, while you carry on. A failed one is reported and the rest go on.",
                12.0,
                kit::subtle(),
                500,
            );
            f.row(36.0, |f| {
                let idle = !ui.running;
                if f.button("batch/add", "Add a project…", Kind::Secondary).clicked && idle {
                    want = Some("add");
                }
                if f.button("batch/add-project", "Add this project", Kind::Secondary).clicked && idle {
                    acts.push(format!("{PREFIX}add-project"));
                }
                if f.button("batch/add-cuts", "Add its cuts", Kind::Secondary).clicked && idle {
                    acts.push(format!("{PREFIX}add-cuts"));
                }
                if f.button("batch/clear", "Clear", Kind::Ghost).clicked && idle {
                    acts.push(format!("{PREFIX}clear"));
                }
            });
            // the queue: name, format ›, stage ›, how it went, ×
            if ui.items.is_empty() {
                kit::text(f, "Nothing in the queue yet.", 13.0, kit::subtle(), 600);
            }
            for (k, it) in ui.items.iter().enumerate().take(ROWS) {
                f.row(34.0, |f| {
                    f.label(&crate::shell::strips::ellipsize(&it.label(), 26));
                    let fi = FORMATS.iter().position(|x| *x == it.format).unwrap_or(0);
                    if f.button(
                        &format!("batch/format/{k}"),
                        &format!("{} ›", it.format.extension().to_uppercase()),
                        Kind::Ghost,
                    )
                    .clicked
                        && !ui.running
                    {
                        acts.push(format!("{PREFIX}format {k} {}", fi + 1));
                    }
                    if f.button(
                        &format!("batch/stage/{k}"),
                        &format!("{} ›", STAGES[it.stage.min(STAGES.len() - 1)]),
                        Kind::Ghost,
                    )
                    .clicked
                        && !ui.running
                    {
                        acts.push(format!("{PREFIX}stage {k} {}", it.stage + 1));
                    }
                    let st = match &it.state {
                        ItemState::Waiting => "Waiting".to_string(),
                        ItemState::Running(d, n) if *n > 0 => format!("{d} / {n} frames"),
                        ItemState::Running(..) => "Starting…".into(),
                        ItemState::Done(_) => "Done ✓".into(),
                        ItemState::Failed(why) => {
                            format!("Failed: {}", crate::shell::strips::ellipsize(why, 40))
                        }
                        ItemState::Stopped => "Stopped".into(),
                    };
                    f.label(&st);
                    if f.button(&format!("batch/remove/{k}"), "×", Kind::Ghost).clicked
                        && !ui.running
                    {
                        acts.push(format!("{PREFIX}remove {k}"));
                    }
                });
            }
            if ui.items.len() > ROWS {
                kit::text(
                    f,
                    &format!("and {} more", ui.items.len() - ROWS),
                    12.0,
                    kit::subtle(),
                    600,
                );
            }
            let to = ui
                .folder
                .as_ref()
                .map_or_else(|| "beside each project".to_string(), |d| d.display().to_string());
            f.row(36.0, |f| {
                f.label(&format!(
                    "Save to: {}",
                    crate::shell::strips::ellipsize(&to, 44)
                ));
                if f.button("batch/folder", "Change…", Kind::Ghost).clicked {
                    want = Some("folder");
                }
            });
            if !ui.note.is_empty() {
                kit::text(f, &ui.note, 12.0, t.ink, 600);
            }
            f.row(40.0, |f| {
                if ui.running {
                    if f.button("batch/stop", "Stop", Kind::Secondary).clicked {
                        acts.push(format!("{PREFIX}stop"));
                    }
                } else if f.button("batch/start", "Start", Kind::Primary).clicked {
                    acts.push(format!("{PREFIX}start"));
                }
                if f.button("batch/close", "Close", Kind::Ghost).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
    });
    if let Some(w) = want {
        ask(w);
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
