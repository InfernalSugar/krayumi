//! Export › For games and the web: the target (TexturePacker / Phaser, Godot 4, Unity,
//! Lottie), the size, what it writes, Export…, and what the last export did.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::game_export::{CLOSE, DO, TARGETS};
use crate::shell::kit;
use crate::state::{Action, State};

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.game_export.open {
        return;
    }
    let w = 560.0;
    let h = kit::card_h(f, "window/For games and the web", 320.0);
    let r = Rect::new(
        win.x + (win.w - w) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        w,
        h,
    );
    let mut g = s.game_export.clone();
    let mut act: Option<String> = None;
    let x = kit::card(
        f,
        "window/For games and the web",
        r,
        "For games and the web",
        |f| {
            kit::text(
                f,
                "Every frame of every cut in this scene, each cut an animation named after it, set up for the engine.",
                14.0,
                kit::subtle(),
                500,
            );
            let names: Vec<&str> = TARGETS.iter().map(|x| x.0).collect();
            let mut at = g.target.min(TARGETS.len() - 1);
            if kit::labelled_choices(f, "game/target", "For", &names, &mut at) {
                g.target = at;
            }
            kit::text(
                f,
                &format!("Writes {}.", TARGETS[at].1),
                14.0,
                kit::subtle(),
                600,
            );
            if at < 3 {
                let mut k = (g.scale.clamp(1, 4) - 1) as usize;
                if kit::labelled_choices(f, "game/scale", "Size", &["×1", "×2", "×3", "×4"], &mut k)
                {
                    g.scale = k as u32 + 1;
                }
            }
            if !g.note.is_empty() {
                kit::text(f, &g.note, 13.0, kit::subtle(), 600);
            }
            match kit::footer(
                f,
                &[
                    ("game/close", "Close", Kind::Secondary),
                    ("game/export", "Export…", Kind::Primary),
                ],
            ) {
                Some(0) => act = Some(CLOSE.into()),
                Some(_) => act = Some(format!("{DO}{at}")),
                None => {}
            }
        },
    );
    if x || kit::esc(f) {
        act = Some(CLOSE.into());
    }
    if g.scale == 0 {
        g.scale = 1;
    }
    s.game_export = g;
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
