//! The Print card (S19-T16, #645): paper, way up, size, what's printed, colours, crop
//! marks; the first page as it'll print; Save as PDF… and Print….

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::print::{CLOSE, GO, PAPERS, PDF, PREFIX, SELECTION, WHAT, pdf_name};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;
const H: f32 = 560.0;

thread_local! {
    /// The PDF's name asked for.
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

fn poll(f: &mut Frame, s: &mut State) {
    let ans = ASKED.with(|x| {
        let mut x = x.borrow_mut();
        let a = x.as_ref()?.answer();
        if a.is_some() {
            *x = None;
        }
        Some(a)
    });
    match ans {
        Some(None) => {
            f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
        }
        Some(Some(Some(path))) => {
            s.actions.push(Action::Other(format!(
                "{PDF}{}",
                pdf_name(&path).to_string_lossy()
            )));
        }
        _ => {}
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    let Some(ui) = s.print.clone() else {
        return;
    };
    let w = W.min(area.w - 32.0);
    let h = kit::card_h(f, "window/Print", H);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        kit::card_centre_y(f, area, h),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut ask = false;
    let closed = kit::card(f, "window/Print", r, "Print", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let job = ui.job;
        // the first page, as it'll print
        let wr = f.alloc(iw, 220.0);
        let well = Rect::new(wr.x, wr.y, iw, 220.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.ink, 0.06)).radius(16.0));
        f.name_rect("print/preview", well);
        let (pw, ph) = ui.preview_size;
        if pw > 0 && ph > 0 && ui.preview.len() == (pw * ph * 4) as usize {
            let k = ((well.w - 20.0) / pw as f32).min((well.h - 20.0) / ph as f32);
            let (dw, dh) = (pw as f32 * k, ph as f32 * k);
            let pr = Rect::new(
                well.x + (well.w - dw) / 2.0,
                well.y + (well.h - dh) / 2.0,
                dw,
                dh,
            );
            f.picture("print/page", pw, ph, ui.preview.as_slice(), pr);
            f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, [0.0; 4]).border(1.0, t.line));
        }
        // the paper: a pop-up button (more than a few sizes)
        let pr = f.alloc(0.0, 44.0);
        kit::put_line(
            f,
            "Paper",
            pr.x,
            pr.y + 13.0,
            14.0,
            kit::subtle(),
            600,
            None,
        );
        let papers: Vec<&str> = PAPERS.iter().map(|p| p.0).collect();
        let now = papers.get(job.paper).copied().unwrap_or("A4");
        if let Some(i) = kit::popup_button(
            f,
            "print/paper",
            Rect::new(pr.right() - 220.0, pr.y, 220.0, 44.0),
            now,
            &papers,
        ) {
            acts.push(format!("{PREFIX}paper {i}"));
        }
        let mut i = job.landscape as usize;
        if kit::labelled_choices(
            f,
            "print/orientation",
            "Way up",
            &["Portrait", "Landscape"],
            &mut i,
        ) {
            acts.push(format!(
                "{PREFIX}landscape {}",
                if i == 1 { "on" } else { "off" }
            ));
        }
        let actual = format!("100 % at {} dpi", ui.dpi.round());
        let mut i = if job.fit { 0 } else { 1 };
        if kit::labelled_choices(
            f,
            "print/scale",
            "Size",
            &["Fit the page", actual.as_str()],
            &mut i,
        ) {
            acts.push(format!("{PREFIX}fit {}", if i == 0 { "on" } else { "off" }));
        }
        let mut i = job.what;
        if kit::labelled_choices(f, "print/what", "Print", &WHAT, &mut i) {
            acts.push(format!("{PREFIX}what {i}"));
        }
        // (as they are, or as each press that comes with the app prints them:
        // `Press::ALL`'s order)
        let colours = ["As they are", "FOGRA39", "GRACoL", "SWOP"];
        debug_assert_eq!(colour::print::Press::ALL.len() + 1, colours.len());
        let mut i = job.proof;
        if kit::labelled_choices(f, "print/proof", "Colours", &colours, &mut i) {
            acts.push(format!("{PREFIX}proof {i}"));
        }
        let mut marks = job.marks;
        if f.toggle_hint("print/marks", "Crop marks", "", &mut marks)
            .changed
        {
            acts.push(format!(
                "{PREFIX}marks {}",
                if marks { "on" } else { "off" }
            ));
        }
        // what the card says
        let mut said = format!("{} page{}", ui.pages, if ui.pages == 1 { "" } else { "s" });
        if job.proof > 0 {
            said.push_str(" · colours as the press prints them");
        }
        if ui.cut && !job.fit {
            said.push_str(" · at 100 % the drawing is bigger than the page: it's cut to it");
        }
        if job.what == SELECTION && !ui.has_selection {
            said.push_str(" · no selection: the whole frame");
        }
        kit::text(f, &said, 13.0, kit::subtle(), 600);
        if !ui.note.is_empty() {
            kit::text(f, &ui.note, 13.0, t.ink, 600);
        }
        match kit::footer(
            f,
            &[
                ("print/close", "Close", Kind::Secondary),
                ("print/pdf", "Save as PDF…", Kind::Secondary),
                ("print/print", "Print…", Kind::Primary),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(1) => ask = true,
            Some(_) => acts.push(GO.into()),
            None => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
    if ask && ASKED.with(|x| x.borrow().is_none()) {
        let name = if s.project.name.trim().is_empty() {
            "drawing.pdf".to_string()
        } else {
            format!("{}.pdf", s.project.name.trim())
        };
        let a = dialog::ask(Ask {
            title: "Save the print as a PDF".into(),
            save: true,
            name: Some(name),
            filters: vec![("PDF".into(), vec!["*.pdf".into()])],
        });
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
