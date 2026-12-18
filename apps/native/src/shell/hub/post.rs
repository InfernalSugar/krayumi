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
    let mut share: Option<packs::Pack> = None;
    let mut tab = s.hub.post_tab;
    let own = own_packs();
    let note = s.hub.share_note.clone();
    let sharing = s.hub.net.busy("hub/publish");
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
        // your projects, or your packs (palettes, masks, templates…: shared in the Hub)
        let mut tx = x;
        for (i, name) in ["Your projects", "Your packs"].iter().enumerate() {
            let w = kit::pill_width(f, name) - 4.0;
            if super::widgets::chip(f, &format!("hub/post/tab/{i}"), Rect::new(tx, r.y + 96.0, w, 34.0), name, tab == i) {
                tab = i;
            }
            tx += w + 6.0;
        }
        let cols = if r.w > 600.0 { 3 } else { 2 };
        let gap = 14.0;
        let cw = (r.w - 64.0 - (cols - 1) as f32 * gap) / cols as f32;
        let y0 = r.y + 150.0;
        if tab == 1 {
            let line = if own.is_empty() {
                "Packs you make in Krayumi (palettes, masks, templates, textures, poses) show here."
            } else {
                "Share one in the Hub: anyone can Get it, credited to you. Every picture in it is checked first."
            };
            kit::put_line(f, line, x, y0, 13.0, kit::subtle(), 500, Some(r.w - 64.0));
            for (i, p) in own.iter().enumerate() {
                let rr = Rect::new(x, y0 + 34.0 + i as f32 * 58.0, r.w - 64.0, 50.0);
                f.put(Quad::rect(rr.x, rr.y, rr.w, rr.h, t.card).radius(12.0).border(1.0, t.line));
                kit::put_line(f, &p.name, rr.x + 16.0, rr.y + 8.0, 14.0, t.ink, 600, Some(rr.w - 160.0));
                let what = format!("{} · {} items", super::widgets::kind_word(p.kind.id()), p.items.len());
                kit::put_line(f, &what, rr.x + 16.0, rr.y + 28.0, 12.0, kit::subtle(), 500, None);
                let sw = kit::pill_width(f, "Share");
                if kit::pill(f, &format!("hub/post/share/{i}"), Rect::new(rr.right() - 10.0 - sw, rr.y + 7.0, sw, 36.0), "Share", Kind::Primary, !sharing) {
                    share = Some(p.clone());
                }
            }
            let status = if sharing { "Sharing…" } else { &note };
            kit::put_line(f, status, x, r.bottom() - 28.0 - 28.0, 13.0, t.ink, 600, Some(r.w - 200.0));
        } else if list.is_empty() {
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
        for (i, (name, path, thumb)) in list.iter().enumerate().filter(|_| tab == 0) {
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
    s.hub.post_tab = tab;
    if let Some(p) = share {
        share_pack(s, &p);
    }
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

/// Your own packs that the Hub takes (in your packs folder; not Krayumi's, not the Hub's).
pub fn own_packs() -> Vec<packs::Pack> {
    let mine = crate::paths::packs_dir();
    const KINDS: [&str; 6] = [
        "palettes",
        "templates",
        "gamut-masks",
        "papers",
        "screentones",
        "poses",
    ];
    crate::packs::library()
        .packs
        .iter()
        .filter(|p| p.dir.starts_with(&mine) && KINDS.contains(&p.kind.id()))
        .cloned()
        .collect()
}

/// Sends a pack of yours to the Hub: its files (JSON and PNG), its pack.json marked as a
/// community pack, and its picture as the cover.
pub fn share_pack(s: &mut State, p: &packs::Pack) {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut files = serde_json::Map::new();
    let Ok(rd) = std::fs::read_dir(&p.dir) else {
        s.hub.share_note = "Its folder couldn't be read.".into();
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if !(name.ends_with(".png") || name.ends_with(".json")) || !path.is_file() {
            continue;
        }
        let Ok(mut bytes) = std::fs::read(&path) else {
            continue;
        };
        if name == "pack.json"
            && let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&bytes)
        {
            v["tier"] = "community".into();
            bytes = serde_json::to_vec(&v).unwrap_or(bytes);
        }
        files.insert(name, b64.encode(&bytes).into());
    }
    let thumb = p
        .preview
        .as_ref()
        .and_then(|x| std::fs::read(x).ok())
        .filter(|b| b.len() <= 300_000)
        .map(|b| b64.encode(b));
    s.hub.share_note.clear();
    s.hub.share_name = p.name.clone();
    s.hub.net.post(
        "hub/publish",
        "/api/app/hub/publish",
        serde_json::json!({ "files": files, "thumb": thumb }),
    );
}

/// The Hub's answer to a share (each pass).
pub fn take(s: &mut State) {
    if let Some(r) = s.hub.net.take("hub/publish") {
        s.hub.share_note = match r {
            Ok(_) => format!("{} is in the Hub.", s.hub.share_name),
            Err(e) => e,
        };
    }
}
