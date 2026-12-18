//! Post your work, from the hub: only what was made in Krayumi. A card lists your projects
//! (the open one first); picking one opens the post window filled in from it (its picture, or
//! an animation's frames, its palette and brushes). A project that isn't open is opened first.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::hit;
use crate::shell::engine::files;
use crate::shell::kit;
use crate::state::{Action, State};

/// Opens the picker.
pub fn open(s: &mut State) {
    s.hub.post_open = true;
    crate::shell::tour::did(s, "hub:post your work");
}

/// The picker, over the hub, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.hub.post_open {
        return;
    }
    let t = f.theme();
    let w = 720.0f32.min(win.w - 32.0);
    let h = 560.0f32.min(win.h - 32.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let data = s.home.data.clone().unwrap_or_default();
    let open_now = s.project.path.clone();
    let mut list: Vec<(
        String,
        Option<std::path::PathBuf>,
        Option<crate::shell::engine::files::listing::Thumb>,
    )> = Vec::new();
    if open_now.is_some() || s.project.unsaved {
        list.push((format!("{} (open now)", s.project.name), None, None));
    }
    for p in data
        .recent
        .iter()
        .filter(|p| p.found && Some(&p.path) != open_now.as_ref())
        .take(8)
    {
        list.push((p.name.clone(), Some(p.path.clone()), p.thumb.clone()));
    }
    let mut close = false;
    let mut pick: Option<Option<std::path::PathBuf>> = None;
    f.overlay(|f| {
        f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(t.ink, 0.28)));
        f.block(win);
        f.put(
            Quad::rect(r.x, r.y + 10.0, r.w, r.h, alpha(t.ink, 0.2))
                .radius(26.0)
                .shadow(30.0),
        );
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(26.0));
        let x = r.x + 32.0;
        let l = f.lay_out(
            "Post your work",
            &Style::display(26.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, x, r.y + 28.0);
        kit::put_line(
            f,
            "Pick something you made in Krayumi. Only work made in Krayumi can be posted.",
            x,
            r.y + 28.0 + l.height + 6.0,
            13.5,
            kit::subtle(),
            500,
            Some(r.w - 64.0),
        );
        let cb = Rect::new(r.right() - 32.0 - 40.0, r.y + 24.0, 40.0, 40.0);
        if hit(f, "hub/post/close", cb, "Close", Role::Button).clicked {
            close = true;
        }
        f.put(
            Quad::rect(
                cb.x,
                cb.y,
                cb.w,
                cb.h,
                crate::shell::header::mix(t.card, t.ink, 0.05),
            )
            .radius(12.0),
        );
        f.icon(super::icons::CLOSE, cb.x + 11.0, cb.y + 11.0, 18.0, t.ink);
        let cols = if r.w > 600.0 { 3 } else { 2 };
        let gap = 14.0;
        let cw = (r.w - 64.0 - (cols - 1) as f32 * gap) / cols as f32;
        let y0 = r.y + 120.0;
        if list.is_empty() {
            kit::put_line(
                f,
                "Make something first: your projects show here.",
                x,
                y0,
                14.0,
                kit::subtle(),
                500,
                None,
            );
        }
        for (i, (name, path, thumb)) in list.iter().enumerate() {
            let tr = Rect::new(
                x + (i % cols) as f32 * (cw + gap),
                y0 + (i / cols) as f32 * 150.0,
                cw,
                136.0,
            );
            let res = hit(
                f,
                &format!("hub/post/pick/{i}"),
                tr,
                &format!("Post {name}"),
                Role::Button,
            );
            f.put(
                Quad::rect(
                    tr.x,
                    tr.y,
                    tr.w,
                    tr.h,
                    if res.hovered {
                        crate::shell::header::mix(t.card, t.ink, 0.04)
                    } else {
                        t.card
                    },
                )
                .radius(14.0)
                .border(1.0, t.line),
            );
            kit::thumb(
                f,
                &format!("hub/post/thumb/{i}"),
                Rect::new(tr.x + 8.0, tr.y + 8.0, tr.w - 16.0, 92.0),
                thumb.as_ref(),
                10.0,
            );
            kit::put_line(
                f,
                name,
                tr.x + 10.0,
                tr.y + 108.0,
                13.0,
                t.ink,
                600,
                Some(tr.w - 20.0),
            );
            if res.clicked {
                pick = Some(path.clone());
            }
        }
        let cw2 = kit::pill_width(f, "Cancel");
        if kit::pill(
            f,
            "hub/post/cancel",
            Rect::new(r.right() - 32.0 - cw2, r.bottom() - 28.0 - 40.0, cw2, 40.0),
            "Cancel",
            Kind::Secondary,
            true,
        ) {
            close = true;
        }
    });
    if kit::esc(f) {
        close = true;
    }
    if let Some(p) = pick {
        s.hub.post_open = false;
        match p {
            // the open project: its post window, over the hub
            None => s
                .actions
                .push(Action::File(crate::shell::engine::post::ITEM.into())),
            // another: opened, then its post window (once it's in)
            Some(path) => {
                s.actions.push(Action::File(format!(
                    "{}{}",
                    files::OPEN_RECENT,
                    path.to_string_lossy()
                )));
                s.hub.post_after_open = Some(path);
            }
        }
    }
    if close {
        s.hub.post_open = false;
    }
}

/// Each pass: a project opened to be posted is in, so its post window opens.
pub fn after_open(s: &mut State) {
    if let Some(p) = s.hub.post_after_open.clone()
        && s.project.path.as_ref() == Some(&p)
    {
        s.hub.post_after_open = None;
        s.actions
            .push(Action::File(crate::shell::engine::post::ITEM.into()));
    }
}
