//! Resources: the packs the Krayumi team makes, for subscribers. One Get button on each,
//! whatever it holds (brushes, palettes, poses, masks, templates, textures…): it goes into the
//! library, and the app brings it on the next sync (at once, after Get).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::Deserialize;
use serde_json::json;

use super::pack::{From, PackRef, Source};
use super::pages::scrolled;
use super::widgets::{self, Finder, GET_W};
use super::{Page, hit, margins, page_head};
use crate::shell::kit;
use crate::state::State;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct List {
    #[serde(default)]
    pub subscribed: bool,
    #[serde(default)]
    pub packs: Vec<Item>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Item {
    pub shelf: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub items: u32,
    #[serde(default)]
    pub month: Option<String>,
    #[serde(default)]
    pub got: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ResourcesUi {
    pub list: Option<List>,
    pub note: String,
    pub kind: usize,
    pub finder: Finder,
    asked: Option<Instant>,
    /// Gets and removals sent, waiting for their answer (their keys)
    pending: HashSet<String>,
}

/// The kind chips: (shown word, the website's kinds it covers).
pub const KINDS: [(&str, &[&str]); 7] = [
    ("All", &[]),
    ("Brushes", &["brushes"]),
    ("Palettes", &["palettes"]),
    ("Poses", &["poses"]),
    ("Masks", &["gamut-masks", "screentones"]),
    ("Templates", &["templates", "projects", "guides"]),
    ("Textures", &["papers", "image-hoses"]),
];

/// Asks for the list (on opening, and again after five minutes).
pub fn refresh(s: &mut State, force: bool) {
    let stale = s
        .hub
        .resources
        .asked
        .is_none_or(|t| t.elapsed() > Duration::from_secs(300));
    if (force || stale) && !s.hub.net.busy("resources") {
        s.hub.resources.asked = Some(Instant::now());
        s.hub.net.get("resources", "/api/app/resources");
    }
}

/// Takes answers in: the list, and Gets (the packs come on a sync after).
pub fn take(s: &mut State) {
    if let Some(r) = s.hub.net.take("resources") {
        match r.and_then(|v| serde_json::from_value::<List>(v).map_err(|e| e.to_string())) {
            Ok(l) => {
                s.hub.resources.list = Some(l);
                s.hub.resources.note.clear();
            }
            Err(e) => s.hub.resources.note = e,
        }
    }
    let pending: Vec<String> = s.hub.resources.pending.iter().cloned().collect();
    for key in pending {
        if let Some(r) = s.hub.net.take(&key) {
            s.hub.resources.pending.remove(&key);
            match r {
                Ok(_) => crate::shell::account_ui::sync_now(s),
                Err(e) => {
                    s.hub.resources.note = e;
                    refresh(s, true);
                }
            }
        }
    }
}

/// Get (or take back) one pack: shown at once, sent, synced.
pub fn set_got(s: &mut State, shelf: &str, id: &str, got: bool) {
    if let Some(l) = s.hub.resources.list.as_mut()
        && let Some(p) = l.packs.iter_mut().find(|p| p.id == id && p.shelf == shelf)
    {
        p.got = got;
    }
    let key = format!("resources/get/{shelf}/{id}");
    s.hub.resources.pending.insert(key.clone());
    s.hub.net.post(
        &key,
        "/api/app/resources",
        json!({ "shelf": shelf, "id": id, "got": got }),
    );
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    refresh(s, false);
    take(s);
    let t = f.theme();
    let m = margins(area);
    let (head, right) = page_head(
        f,
        m,
        "Resources",
        "Packs made by the Krayumi team. Included with your subscription.",
        s,
    );
    let subscribed =
        s.hub.resources.list.as_ref().is_some_and(|l| l.subscribed) || crate::looks::subscriber();
    // the badge, then search and Filter
    let mut end = right;
    if subscribed {
        let l = f.lay_out("Subscribed", &Style::body(13.0, t.ink).weight(600), None);
        let bw = l.width + 40.0;
        let b = Rect::new(end - bw, head.y + (head.h - 34.0) / 2.0, bw, 34.0);
        f.put(
            Quad::rect(b.x, b.y, b.w, b.h, t.card)
                .radius(17.0)
                .border(1.0, t.line),
        );
        f.put(Quad::rect(b.x + 14.0, b.y + 13.0, 8.0, 8.0, [0.18, 0.49, 0.31, 1.0]).radius(4.0));
        f.put_text(&l, b.x + 28.0, b.y + (34.0 - l.height) / 2.0);
        end = b.x - 12.0;
    }
    let mut fd = s.hub.resources.finder.clone();
    if m.w >= 900.0 {
        widgets::finder(
            f,
            "hub/resources/find",
            end,
            head.y + (head.h - 44.0) / 2.0,
            &mut fd,
            "Posted",
            Some("Only what's not in my library"),
            "Search resources",
        );
    }
    s.hub.resources.finder = fd;
    let mut y = head.bottom() + 28.0;
    if !subscribed && s.hub.resources.list.is_some() {
        let b = Rect::new(m.x, y, m.w, 76.0);
        f.put(Quad::rect(b.x, b.y, b.w, b.h, t.ink).radius(18.0));
        let l = f.lay_out(
            "Resources come with a Krayumi subscription",
            &Style::body(16.0, t.on_ink).weight(700),
            None,
        );
        f.put_text(&l, b.x + 24.0, b.y + 16.0);
        kit::put_line(
            f,
            "Every pack here, plus a new one each month. The app itself stays free.",
            b.x + 24.0,
            b.y + 42.0,
            13.0,
            krayumi_ui::theme::alpha(t.on_ink, 0.7),
            500,
            None,
        );
        let sw = kit::pill_width(f, "Subscribe") + 16.0;
        if kit::pill(
            f,
            "hub/resources/subscribe",
            Rect::new(b.right() - 20.0 - sw, b.y + 18.0, sw, 40.0),
            "Subscribe",
            Kind::Primary,
            true,
        ) {
            crate::shell::account_ui::open_in_browser(&format!(
                "{}/subscribe",
                crate::community::site()
            ));
        }
        y += b.h + 24.0;
    }
    let words: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
    let mut kind = s.hub.resources.kind;
    y += widgets::chips(f, "hub/resources/kind", m.x, y, m.w, &words, &mut kind) + 28.0;
    s.hub.resources.kind = kind;
    let Some(list) = s.hub.resources.list.clone() else {
        let busy = s.hub.net.busy("resources");
        let note = s.hub.resources.note.clone();
        if widgets::waiting(f, "hub/resources/wait", m.x, y, m.w, s, busy, &note) {
            s.hub.resources.note.clear();
            refresh(s, true);
        }
        return;
    };
    let fd = s.hub.resources.finder.clone();
    let covers = KINDS[kind].1;
    let mut items: Vec<Item> = list
        .packs
        .into_iter()
        .filter(|p| covers.is_empty() || covers.contains(&p.kind.as_str()))
        .filter(|p| {
            fd.matches(&format!(
                "{} {} {}",
                p.name,
                p.description,
                widgets::kind_word(&p.kind)
            ))
        })
        .filter(|p| !(fd.hide_got && p.got))
        .collect();
    // (Krayumi's order is the newest first already; "popular" keeps it)
    if fd.sort == 2 {
        items.sort_by_key(|a| a.name.to_lowercase());
    }
    let cols = widgets::columns(m.w);
    let gap = 28.0;
    let cw = (m.w - (cols - 1) as f32 * gap) / cols as f32;
    let ch = 150.0 + 12.0 + 40.0;
    let rows = items.len().div_ceil(cols);
    let view = Rect::new(m.x, y, m.w, (m.bottom() - y).max(0.0));
    let total = rows as f32 * (ch + 32.0);
    let mut open: Option<Item> = None;
    let mut toggle: Option<(String, String, bool)> = None;
    if items.is_empty() {
        kit::put_line(
            f,
            "Nothing here matches.",
            m.x,
            y,
            14.0,
            kit::subtle(),
            500,
            None,
        );
    }
    scrolled(f, "hub/resources/scroll", view, total, |f, y0| {
        for (i, p) in items.iter().enumerate() {
            let r = Rect::new(
                m.x + (i % cols) as f32 * (cw + gap),
                y0 + (i / cols) as f32 * (ch + 32.0),
                cw,
                ch,
            );
            let pv = Rect::new(r.x, r.y, r.w, 150.0);
            widgets::preview(f, &format!("hub/res/{}", p.id), pv, &p.kind, None, &[]);
            let count = if p.items > 0 {
                format!("{} {}", p.items, widgets::kind_word(&p.kind).to_lowercase())
            } else {
                widgets::kind_word(&p.kind).to_string()
            };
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
            if hit(
                f,
                &format!("hub/res/open/{}", p.id),
                pv,
                &format!("Open {}", p.name),
                Role::Button,
            )
            .clicked
            {
                open = Some(p.clone());
            }
            let nl = f.lay_out(
                &p.name,
                &Style::body(14.0, t.ink).weight(600),
                Some(r.w - GET_W - 12.0),
            );
            f.put_text(&nl, r.x, pv.bottom() + 12.0);
            kit::put_line(
                f,
                &format!("{} · Krayumi", widgets::kind_word(&p.kind)),
                r.x,
                pv.bottom() + 14.0 + nl.height,
                12.0,
                kit::subtle(),
                500,
                None,
            );
            let gb = Rect::new(r.right() - GET_W, pv.bottom() + 12.0, GET_W, 36.0);
            if widgets::get_button(
                f,
                &format!("hub/res/get/{}", p.id),
                gb,
                p.got,
                subscribed || p.got,
            ) {
                toggle = Some((p.shelf.clone(), p.id.clone(), !p.got));
            }
        }
    });
    if let Some((shelf, id, got)) = toggle {
        set_got(s, &shelf, &id, got);
    }
    if let Some(p) = open {
        s.hub.go(Page::Pack(PackRef {
            from: From::Resources,
            source: Source::Resource {
                shelf: p.shelf,
                id: p.id,
            },
        }));
    }
    if !s.hub.resources.note.is_empty() && s.hub.resources.list.is_some() {
        kit::put_line(
            f,
            &s.hub.resources.note.clone(),
            m.x,
            m.bottom() - 18.0,
            12.0,
            t.coral,
            600,
            None,
        );
    }
}
