//! Export › For games and the web: the target (TexturePacker / Phaser, Godot 4, Unity,
//! Lottie), the size, what it writes, Export…, and what the last export did.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::game_export::{CLOSE, DO, TARGETS};
use crate::shell::kit;
use crate::state::{Action, State};

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.game_export.open {
        return;
    }
    let w = 560.0;
    // (the size tabs only for the atlas targets; a line for the last export's note)
    let h = if s.game_export.target < 3 {
        300.0
    } else {
        250.0
    } + if s.game_export.note.is_empty() {
        0.0
    } else {
        40.0
    };
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut g = s.game_export.clone();
    let mut act: Option<String> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/For games and the web", r);
        f.put(Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14)).radius(22.0).shadow(18.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(22.0).border(1.0, t.line));
        f.column_in(r.inset(20.0), 10.0, |f| {
            f.heading("For games and the web");
            kit::text(
                f,
                "Every frame of every cut in this scene, each cut an animation named after it, set up for the engine.",
                13.0,
                kit::subtle(),
                500,
            );
            let names: Vec<&str> = TARGETS.iter().map(|x| x.0).collect();
            let mut at = g.target.min(TARGETS.len() - 1);
            if f.tabs("game/target", &names, &mut at).changed {
                g.target = at;
            }
            kit::text(f, &format!("Writes {}.", TARGETS[at].1), 13.0, t.ink, 600);
            if at < 3 {
                let mut k = (g.scale.clamp(1, 4) - 1) as usize;
                if f.tabs("game/scale", &["×1", "×2", "×3", "×4"], &mut k).changed {
                    g.scale = k as u32 + 1;
                }
            }
            if !g.note.is_empty() {
                kit::text(f, &g.note, 12.0, kit::subtle(), 600);
            }
            f.row(36.0, |f| {
                if f.button("game/export", "Export…", Kind::Primary).clicked {
                    act = Some(format!("{DO}{at}"));
                }
                if f.button("game/close", "Close", Kind::Secondary).clicked || crate::shell::kit::esc(f) {
                    act = Some(CLOSE.into());
                }
            });
        });
    });
    if g.scale == 0 {
        g.scale = 1;
    }
    s.game_export = g;
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
