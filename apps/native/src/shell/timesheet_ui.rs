//! The Timesheets window (S23-T09), from the Cut tray's menu: the open cut's exposure sheet
//! out as XDTS (for Clip Studio, OpenToonz, TVPaint) or as a printable PDF, and an XDTS
//! sheet's timing in. The system's file dialog is asked here; the engine does the rest
//! (`engine/timesheet.rs`) and says how it went.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::timesheet::{CLOSE, PREFIX};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 400.0;
const H: f32 = 380.0;

thread_local! {
    /// The file dialog asked, and what for ("xdts", "pdf" or "import").
    static ASKED: RefCell<Option<(&'static str, Asked)>> = const { RefCell::new(None) };
}

fn ask(what: &'static str, s: &State) {
    let base = format!("{} {}", s.cuts.open_scene().name, s.cuts.open_cut().name)
        .replace(['/', '\\'], "-");
    let a = match what {
        "xdts" => Ask {
            title: "Save the timesheet as XDTS".into(),
            save: true,
            name: Some(format!("{base}.xdts")),
            filters: vec![("XDTS timesheet".into(), vec!["*.xdts".into()])],
        },
        "pdf" => Ask {
            title: "Save the timesheet as PDF".into(),
            save: true,
            name: Some(format!("{base} timesheet.pdf")),
            filters: vec![("PDF".into(), vec!["*.pdf".into()])],
        },
        _ => Ask {
            title: "An XDTS timesheet to take the timing from".into(),
            save: false,
            name: None,
            filters: vec![("XDTS timesheet".into(), vec!["*.xdts".into()])],
        },
    };
    let asked = dialog::ask(a);
    ASKED.with(|x| *x.borrow_mut() = Some((what, asked)));
}

/// The dialog's answer, when it comes: the engine asked to write or read the file.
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
    let Some((what, ans)) = got else {
        return;
    };
    let Some(ans) = ans else {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
        return;
    };
    let Some(mut path) = ans else {
        return;
    };
    let ext = if what == "pdf" { "pdf" } else { "xdts" };
    if what != "import"
        && path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case(ext))
    {
        path.set_extension(ext);
    }
    s.actions.push(Action::Other(format!(
        "{PREFIX}{what} {}",
        path.to_string_lossy()
    )));
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    poll(f, s);
    if !s.timesheet.open {
        return;
    }
    let r = Rect::new(
        canvas.right() - W - 16.0,
        crate::shell::kit::card_top(f, canvas),
        W,
        H.min(crate::shell::kit::card_room(f)),
    );
    let mut act: Option<&'static str> = None;
    let mut close = false;
    let note = s.timesheet.note.clone();
    let what = format!(
        "{} · {}: {} frames, {} layers.",
        s.cuts.open_scene().name,
        s.cuts.open_cut().name,
        s.frames,
        s.sheet.tracks.iter().filter(|t| t.layer != 0).count()
    );
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Timesheets", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(18.0), 10.0, |f| {
            f.heading("Timesheets");
            kit::text(f, &what, 12.0, kit::subtle(), 500);
            kit::text(
                f,
                "XDTS opens in Clip Studio Paint, OpenToonz and TVPaint. Importing sets the timing of layers named as the sheet's tracks.",
                12.0,
                kit::subtle(),
                500,
            );
            if f.button("timesheet/xdts", "Export XDTS…", Kind::Primary).clicked {
                act = Some("xdts");
            }
            if f.button("timesheet/pdf", "Export a printable PDF…", Kind::Secondary)
                .clicked
            {
                act = Some("pdf");
            }
            if f.button("timesheet/import", "Import timing from XDTS…", Kind::Secondary)
                .clicked
            {
                act = Some("import");
            }
            if !note.is_empty() {
                kit::text(f, &note, 12.0, t.ink, 600);
            }
            if f.button("timesheet/close", "Close", Kind::Ghost).clicked {
                close = true;
            }
        });
    });
    // (one file dialog at a time)
    if let Some(what) = act
        && ASKED.with(|x| x.borrow().is_none())
    {
        ask(what, s);
    }
    if close || f.escape_pressed() {
        s.actions.push(Action::Other(CLOSE.into()));
    }
}
