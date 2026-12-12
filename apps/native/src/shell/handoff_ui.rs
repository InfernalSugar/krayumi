//! The Hand off to an editor window (S23-T23): each cut as its own file, its sound, and the
//! edit lists, into a folder beside the project; progress while it runs, and where it went.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::handoff::{CLOSE, PICTURES, PREFIX, folder_for};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 460.0;
const H: f32 = 400.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if !s.handoff.open {
        return;
    }
    let h = s.handoff.clone();
    let folder = folder_for(s);
    let cuts: usize = s.cuts.scenes.iter().map(|sc| sc.cuts.len()).sum();
    let saved = s.project.path.is_some() && !s.project.unsaved;
    let r = Rect::new(
        canvas.x + (canvas.w - W) / 2.0,
        canvas.y + (canvas.h - H).max(0.0) / 2.0,
        W,
        H.min(canvas.h - 16.0).max(200.0),
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Hand off to an editor", r);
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
        f.column_in(r.inset(18.0), 10.0, |f| {
            f.heading("Hand off to an editor");
            kit::text(
                f,
                &format!(
                    "Each of the {cuts} cuts as its own file, the sound clips, and edit lists that rebuild the film in DaVinci Resolve, Premiere or Kdenlive: OpenTimelineIO (.otio), Final Cut XML (.xml) and an EDL."
                ),
                12.0,
                kit::subtle(),
                500,
            );
            kit::text(f, "Each cut as", 13.0, t.ink, 700);
            let names: Vec<&str> = PICTURES.iter().map(|p| p.1).collect();
            let mut i = h.picture.min(PICTURES.len() - 1);
            if f.tabs("handoff/picture", &names, &mut i).changed {
                acts.push(format!("{PREFIX}picture {i}"));
            }
            let into = match (&folder, saved) {
                (Some(d), true) => format!("Into: {}", d.display()),
                _ => "Save the project first: the cuts are read from its file.".to_string(),
            };
            kit::text(f, &into, 12.0, kit::subtle(), 600);
            if h.running {
                kit::text(
                    f,
                    &format!("Cut {} of {}…", (h.done + 1).min(h.total.max(1)), h.total.max(1)),
                    13.0,
                    t.ink,
                    700,
                );
            }
            if !h.note.is_empty() {
                kit::text(f, &h.note, 12.0, t.ink, 600);
            }
            f.row(36.0, |f| {
                if h.running {
                    if f.button("handoff/stop", "Stop", Kind::Secondary).clicked {
                        acts.push(format!("{PREFIX}stop"));
                    }
                } else if f.button("handoff/start", "Hand off", Kind::Primary).clicked {
                    acts.push(format!("{PREFIX}start"));
                }
                if !h.running
                    && h.out.is_some()
                    && h.note.starts_with("Done")
                    && f.button("handoff/show", "Show in folder", Kind::Secondary)
                        .clicked
                {
                    acts.push(format!("{PREFIX}show"));
                }
                if f.button("handoff/close", "Close", Kind::Secondary).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
    });
    if f.escape_pressed() && !h.running {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
