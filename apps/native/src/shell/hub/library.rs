//! My Library: everything got from Resources (Krayumi's) and the Hub (the community's), in one
//! place. Each can be removed (Undo, for a moment); a community item names its maker, with a
//! link to their profile.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::Deserialize;
use serde_json::json;

use super::pack::{From, PackRef, Source};
use super::pages::scrolled;
use super::widgets::{self, Finder};
use super::{Page, hit, icons, margins, page_head};
use crate::shell::kit;
use crate::state::State;

/// Where an item came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Resources: Krayumi's (its shelf, `brushes` or `content`)
    Krayumi { shelf: String },
    /// a community brush pack (the Hub's brushes)
    Brushes,
    /// another kind from the Hub
    Hub,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub count: u32,
    pub origin: Origin,
    pub by: String,
    pub by_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubListed {
    id: String,
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    creator: String,
    #[serde(default)]
    creator_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct HubLib {
    #[serde(default)]
    packs: Vec<HubListed>,
}

#[derive(Debug, Clone, Default)]
pub struct LibraryUi {
    hub: Option<Vec<HubListed>>,
    asked: Option<Instant>,
    pub finder: Finder,
    /// 0 all, 1 from Krayumi, 2 from the community
    pub source: usize,
    pub kind: usize,
    /// removed a moment ago (Undo puts it back), and when
    pub undo: Option<(Item, Instant)>,
    pub note: String,
    pending: std::collections::HashSet<String>,
}

pub fn refresh(s: &mut State, force: bool) {
    let stale = s
        .hub
        .library
        .asked
        .is_none_or(|t| t.elapsed() > Duration::from_secs(300));
    if (force || stale) && !s.hub.net.busy("library/hub") {
        s.hub.library.asked = Some(Instant::now());
        s.hub.net.get("library/hub", "/api/app/hub/library");
    }
    super::resources::refresh(s, force);
}

/// Everything in the library now.
pub fn items(s: &State) -> Vec<Item> {
    let mut out = Vec::new();
    // (krayumi.com not heard from: Krayumi's packs already on this computer)
    if s.hub.resources.list.is_none() {
        for p in crate::packs::library()
            .packs
            .iter()
            .filter(|p| p.tier == packs::Tier::Subscription)
        {
            out.push(Item {
                id: p.id.clone(),
                name: p.name.clone(),
                kind: p.kind.id().to_string(),
                count: p.items.names().len() as u32,
                origin: Origin::Krayumi {
                    shelf: "content".to_string(),
                },
                by: String::new(),
                by_id: String::new(),
            });
        }
    }
    if let Some(l) = &s.hub.resources.list {
        for p in l.packs.iter().filter(|p| p.got) {
            out.push(Item {
                id: p.id.clone(),
                name: p.name.clone(),
                kind: p.kind.clone(),
                count: p.items,
                origin: Origin::Krayumi {
                    shelf: p.shelf.clone(),
                },
                by: String::new(),
                by_id: String::new(),
            });
        }
    }
    for (id, p) in crate::community::load_installed().packs {
        out.push(Item {
            id,
            name: p.name,
            kind: "brushes".into(),
            count: p.brushes.len() as u32,
            origin: Origin::Brushes,
            by: p.creator,
            by_id: String::new(),
        });
    }
    if let Some(h) = &s.hub.library.hub {
        for p in h {
            let count = crate::packs::library()
                .packs
                .iter()
                .find(|x| x.id == p.id)
                .map_or(0, |x| x.items.len() as u32);
            out.push(Item {
                id: p.id.clone(),
                name: p.name.clone(),
                kind: p.kind.clone(),
                count,
                origin: Origin::Hub,
                by: p.creator.clone(),
                by_id: p.creator_id.clone(),
            });
        }
    }
    out
}

/// Takes an item out of the library (or puts it back), then syncs.
pub fn set_kept(s: &mut State, it: &Item, keep: bool) {
    match &it.origin {
        Origin::Krayumi { shelf } => super::resources::set_got(s, shelf, &it.id, keep),
        Origin::Brushes | Origin::Hub => {
            let source = if it.origin == Origin::Brushes {
                "brushes"
            } else {
                "hub"
            };
            let key = format!("library/keep/{}", it.id);
            s.hub.library.pending.insert(key.clone());
            s.hub.net.post(
                &key,
                "/api/app/hub/get",
                json!({ "source": source, "id": it.id, "on": keep }),
            );
            if let Some(h) = s.hub.library.hub.as_mut()
                && !keep
            {
                h.retain(|p| p.id != it.id);
            }
        }
    }
}

/// Takes answers in (each pass, on any page: a Get from a pack's page too).
pub fn take(s: &mut State) {
    if let Some(r) = s.hub.net.take("library/hub") {
        match r.and_then(|v| serde_json::from_value::<HubLib>(v).map_err(|e| e.to_string())) {
            Ok(l) => s.hub.library.hub = Some(l.packs),
            Err(e) => s.hub.library.note = e,
        }
    }
    // (a removal or an Undo answered: bring the packs, then look again)
    let mut synced = false;
    for key in s.hub.library.pending.clone() {
        if let Some(r) = s.hub.net.take(&key) {
            s.hub.library.pending.remove(&key);
            if let Err(e) = r {
                s.hub.library.note = e;
            }
            synced = true;
        }
    }
    if synced {
        crate::shell::account_ui::sync_now(s);
        refresh(s, true);
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    refresh(s, false);
    let t = f.theme();
    let m = margins(area);
    let (head, right) = page_head(
        f,
        m,
        "My Library",
        "Everything you got from Resources and the Hub, in one place.",
        s,
    );
    let mut fd = s.hub.library.finder.clone();
    if m.w >= 820.0 {
        widgets::finder(
            f,
            "hub/library/find",
            right,
            head.y + (head.h - 44.0) / 2.0,
            &mut fd,
            "Added to my library",
            None,
            "Search your library",
        );
    }
    s.hub.library.finder = fd.clone();
    let mut y = head.bottom() + 28.0;
    // where from, then what kind
    let mut source = s.hub.library.source;
    let sw = widgets::chips(
        f,
        "hub/library/source",
        m.x,
        y,
        m.w,
        &["All", "Official", "From the community"],
        &mut source,
    );
    if source == 1 && s.hub.library.source != 1 {
        crate::shell::tour::did(s, "hub:official");
    }
    s.hub.library.source = source;
    y += sw + 14.0;
    let words: Vec<&str> = super::resources::KINDS.iter().map(|k| k.0).collect();
    let mut kind = s.hub.library.kind;
    y += widgets::chips(f, "hub/library/kind", m.x, y, m.w, &words, &mut kind) + 28.0;
    s.hub.library.kind = kind;
    let covers = super::resources::KINDS[kind].1;
    let mut list: Vec<Item> = items(s)
        .into_iter()
        .filter(|i| match source {
            1 => matches!(i.origin, Origin::Krayumi { .. }),
            2 => !matches!(i.origin, Origin::Krayumi { .. }),
            _ => true,
        })
        .filter(|i| covers.is_empty() || covers.contains(&i.kind.as_str()))
        .filter(|i| {
            fd.matches(&format!(
                "{} {} {}",
                i.name,
                i.by,
                widgets::kind_word(&i.kind)
            ))
        })
        .collect();
    if fd.sort == 2 {
        list.sort_by_key(|a| a.name.to_lowercase());
    }
    // (not heard from krayumi.com: what's on this computer is shown, and why the rest isn't)
    let unheard = s.hub.resources.list.is_none() && s.hub.library.hub.is_none();
    if unheard {
        let busy = s.hub.net.busy("library/hub") || s.hub.net.busy("resources");
        let note = if s.hub.library.note.is_empty() {
            s.hub.resources.note.clone()
        } else {
            s.hub.library.note.clone()
        };
        if busy && !list.is_empty() {
            // (the list shows; it fills in when the answer comes)
        } else if busy || list.is_empty() || !note.is_empty() || !s.account.linked {
            if widgets::waiting(f, "hub/library/wait", m.x, y, m.w, s, busy, &note) {
                s.hub.library.note.clear();
                s.hub.resources.note.clear();
                refresh(s, true);
            }
            y += if busy { 34.0 } else { 96.0 };
        }
    } else if list.is_empty() {
        kit::put_line(
            f,
            "Nothing here yet. Get something from Resources or the Hub.",
            m.x,
            y,
            14.0,
            kit::subtle(),
            500,
            Some(m.w),
        );
    }
    let cols = widgets::columns(m.w);
    let gap = 28.0;
    let cw = (m.w - (cols - 1) as f32 * gap) / cols as f32;
    let ch = 150.0 + 12.0 + 44.0;
    let rows = list.len().div_ceil(cols);
    let view = Rect::new(m.x, y, m.w, (m.bottom() - y).max(0.0));
    let mut open: Option<Item> = None;
    let mut remove: Option<Item> = None;
    let mut profile: Option<String> = None;
    scrolled(
        f,
        "hub/library/scroll",
        view,
        rows as f32 * (ch + 32.0),
        |f, y0| {
            for (i, it) in list.iter().enumerate() {
                let r = Rect::new(
                    m.x + (i % cols) as f32 * (cw + gap),
                    y0 + (i / cols) as f32 * (ch + 32.0),
                    cw,
                    ch,
                );
                let pv = Rect::new(r.x, r.y, r.w, 150.0);
                widgets::preview(f, &format!("hub/lib/{}", it.id), pv, &it.kind, None, &[]);
                if it.count > 0 {
                    let count = format!(
                        "{} {}",
                        it.count,
                        widgets::kind_word(&it.kind).to_lowercase()
                    );
                    let cl = f.lay_out(&count, &Style::body(11.0, t.ink).weight(700), None);
                    f.put(
                        Quad::rect(
                            pv.x + 10.0,
                            pv.y + 10.0,
                            cl.width + 16.0,
                            22.0,
                            crate::shell::header::mix(t.card, t.ink, 0.06),
                        )
                        .radius(11.0),
                    );
                    f.put_text(&cl, pv.x + 18.0, pv.y + 10.0 + (22.0 - cl.height) / 2.0);
                }
                if hit(
                    f,
                    &format!("hub/lib/open/{}", it.id),
                    pv,
                    &format!("Open {}", it.name),
                    Role::Button,
                )
                .clicked
                {
                    open = Some(it.clone());
                }
                let nl = f.lay_out(
                    &it.name,
                    &Style::body(14.0, t.ink).weight(600),
                    Some(r.w - 48.0),
                );
                f.put_text(&nl, r.x, pv.bottom() + 12.0);
                let sy = pv.bottom() + 16.0 + nl.height;
                match &it.origin {
                    Origin::Krayumi { .. } => {
                        kit::put_line(f, "Official", r.x, sy, 12.0, kit::subtle(), 600, None);
                    }
                    _ => {
                        let by = format!(
                            "by {}",
                            if it.by.is_empty() {
                                "its maker"
                            } else {
                                &it.by
                            }
                        );
                        let bl = f.lay_out(&by, &Style::body(12.0, t.ink).weight(600), None);
                        let br = Rect::new(r.x, sy - 2.0, bl.width, bl.height + 4.0);
                        let res = hit(
                            f,
                            &format!("hub/lib/by/{}", it.id),
                            br,
                            &format!("{by}: their profile"),
                            Role::Button,
                        );
                        f.put_text(&bl, r.x, sy);
                        if res.hovered && !it.by_id.is_empty() {
                            f.put(Quad::rect(br.x, sy + bl.height + 1.0, bl.width, 1.0, t.ink));
                        }
                        if res.clicked && !it.by_id.is_empty() {
                            profile = Some(it.by_id.clone());
                        }
                    }
                }
                let rb = Rect::new(r.right() - 36.0, pv.bottom() + 12.0, 36.0, 36.0);
                let res = hit(
                    f,
                    &format!("hub/lib/remove/{}", it.id),
                    rb,
                    &format!("Remove {} from my library", it.name),
                    Role::Button,
                );
                f.put(
                    Quad::rect(
                        rb.x,
                        rb.y,
                        rb.w,
                        rb.h,
                        if res.hovered {
                            crate::shell::header::mix(t.card, t.ink, 0.05)
                        } else {
                            t.card
                        },
                    )
                    .radius(10.0)
                    .border(1.0, t.line),
                );
                f.icon(icons::TRASH, rb.x + 9.0, rb.y + 9.0, 18.0, kit::subtle());
                if res.clicked {
                    remove = Some(it.clone());
                }
            }
        },
    );
    if let Some(it) = remove {
        set_kept(s, &it, false);
        s.hub.library.undo = Some((it, Instant::now()));
    }
    if let Some(id) = profile {
        crate::shell::account_ui::open_in_browser(&format!(
            "{}/artists/{id}",
            crate::community::site()
        ));
    }
    if let Some(it) = open {
        let source = match &it.origin {
            Origin::Krayumi { shelf } => Source::Resource {
                shelf: shelf.clone(),
                id: it.id.clone(),
            },
            Origin::Brushes => Source::Hub {
                brushes: true,
                id: it.id.clone(),
            },
            Origin::Hub => Source::Hub {
                brushes: false,
                id: it.id.clone(),
            },
        };
        s.hub.go(Page::Pack(PackRef {
            from: From::Library,
            source,
        }));
    }
    // the Undo, for a few seconds
    if let Some((it, at)) = s.hub.library.undo.clone() {
        if at.elapsed() > Duration::from_secs(6) {
            s.hub.library.undo = None;
        } else {
            f.again_at(at + Duration::from_secs(6));
            let text = format!("Removed {} from your library", it.name);
            let l = f.lay_out(&text, &Style::body(13.5, t.on_ink).weight(500), None);
            let w = l.width + 110.0;
            let b = Rect::new(m.x + (m.w - w) / 2.0, area.bottom() - 28.0 - 48.0, w, 48.0);
            f.overlay(|f| {
                f.put(
                    Quad::rect(b.x, b.y + 4.0, b.w, b.h, t.shadow(0.2))
                        .radius(14.0)
                        .shadow(14.0),
                );
                f.put(Quad::rect(b.x, b.y, b.w, b.h, t.ink).radius(14.0));
                f.put_text(&l, b.x + 18.0, b.y + (48.0 - l.height) / 2.0);
            });
            if kit::pill(
                f,
                "hub/lib/undo",
                Rect::new(b.right() - 82.0, b.y + 8.0, 70.0, 32.0),
                "Undo",
                Kind::Ghost,
                true,
            ) {
                set_kept(s, &it, true);
                s.hub.library.undo = None;
            }
        }
    }
    let _ = y;
}
