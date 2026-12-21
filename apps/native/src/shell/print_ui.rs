//! The Print card (S19-T16, #645): paper, way up, size, what's printed, colours, crop
//! marks; the first page as it'll print; Save as PDF… and Print….

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::print::{CLOSE, GO, PAPERS, PDF, PREFIX, SELECTION, WHAT, pdf_name};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 720.0;
const H: f32 = 560.0;
const LABEL_W: f32 = 110.0;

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
    let h = H.min(area.h - 16.0);
    let w = W.min(area.w - 32.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut ask = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Print", r);
        crate::shell::kit::card_seen(r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(28.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        let x = r.x + 18.0;
        let pv_w = 240.0;
        let iw = r.w - 36.0 - pv_w - 18.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
            l.height
        };
        kit::card_title(f, "Print", x, y);
        y += 34.0;
        let job = ui.job;
        // one row: its label and its choices
        let mut row = |f: &mut Frame, label: &str, name: &str, items: &[&str], at: usize| {
            let l = f.lay_out(label, &Style::body(13.0, t.ink).weight(700), None);
            f.put_text(&l, x, y + (34.0 - l.height) / 2.0);
            let mut i = at;
            let changed = kit::choices(
                f,
                name,
                Rect::new(x + LABEL_W, y, iw - LABEL_W, 34.0),
                items,
                &mut i,
            );
            y += 44.0;
            changed.then_some(i)
        };
        let papers: Vec<&str> = PAPERS.iter().map(|p| p.0).collect();
        if let Some(i) = row(f, "Paper", "print/paper", &papers, job.paper) {
            acts.push(format!("{PREFIX}paper {i}"));
        }
        if let Some(i) = row(
            f,
            "Way up",
            "print/orientation",
            &["Portrait", "Landscape"],
            job.landscape as usize,
        ) {
            acts.push(format!(
                "{PREFIX}landscape {}",
                if i == 1 { "on" } else { "off" }
            ));
        }
        let actual = format!("100 % at {} dpi", ui.dpi.round());
        if let Some(i) = row(
            f,
            "Size",
            "print/scale",
            &["Fit the page", actual.as_str()],
            if job.fit { 0 } else { 1 },
        ) {
            acts.push(format!("{PREFIX}fit {}", if i == 0 { "on" } else { "off" }));
        }
        if let Some(i) = row(f, "Print", "print/what", &WHAT, job.what) {
            acts.push(format!("{PREFIX}what {i}"));
        }
        // (as they are, or as each press that comes with the app prints them:
        // `Press::ALL`'s order)
        let colours = ["As they are", "FOGRA39", "GRACoL", "SWOP"];
        debug_assert_eq!(colour::print::Press::ALL.len() + 1, colours.len());
        if let Some(i) = row(f, "Colours", "print/proof", &colours, job.proof) {
            acts.push(format!("{PREFIX}proof {i}"));
        }
        put(f, "Crop marks", 13.0, t.ink, 700, x, y + 8.0);
        let mut marks = job.marks;
        if kit::switch(
            f,
            "print/marks",
            Rect::new(x + iw - 60.0, y, 60.0, 32.0),
            &mut marks,
        ) {
            acts.push(format!(
                "{PREFIX}marks {}",
                if marks { "on" } else { "off" }
            ));
        }
        y += 44.0;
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
        y += put(f, &said, 12.0, kit::subtle(), 600, x, y) + 6.0;
        if !ui.note.is_empty() {
            put(f, &ui.note, 12.0, t.ink, 600, x, y);
        }
        // the first page, as it'll print
        let well = Rect::new(r.right() - 18.0 - pv_w, r.y + 50.0, pv_w, r.h - 50.0 - 66.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.ink, 0.06)).radius(12.0));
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
        // Close, Save as PDF…, Print…
        let by = r.bottom() - 16.0 - 34.0;
        let mut bx = r.right() - 18.0;
        for (name, text, kind) in [
            ("print/print", "Print…", Kind::Primary),
            ("print/pdf", "Save as PDF…", Kind::Secondary),
            ("print/close", "Close", Kind::Secondary),
        ] {
            let bw = kit::pill_width(f, text);
            bx -= bw;
            if kit::pill(f, name, Rect::new(bx, by, bw, 34.0), text, kind, true) {
                match name {
                    "print/print" => acts.push(GO.into()),
                    "print/pdf" => ask = true,
                    _ => acts.push(CLOSE.into()),
                }
            }
            bx -= 8.0;
        }
    });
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
