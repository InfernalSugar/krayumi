//! A pack's own page: what's in it and who made it, with Get (or In library and Remove).
//! Opened from Resources, My Library or the Hub; Back goes there.

use std::collections::HashMap;

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::Deserialize;
use serde_json::json;

use super::pages::scrolled;
use super::widgets;
use super::{Page, card, eyebrow, hit, icons, margins};
use crate::shell::kit;
use crate::state::State;

/// The page a pack was opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Resources,
    Library,
    Community,
}

impl From {
    pub fn key(self) -> &'static str {
        match self {
            From::Resources => "resources",
            From::Library => "library",
            From::Community => "community",
        }
    }
    pub fn page(self) -> Page {
        match self {
            From::Resources => Page::Resources,
            From::Library => Page::Library,
            From::Community => Page::Community,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            From::Resources => "Resources",
            From::Library => "My Library",
            From::Community => "The Hub",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// one of Krayumi's (Resources): its shelf and id
    Resource { shelf: String, id: String },
    /// the community's (the Hub): a brush pack, or another kind
    Hub { brushes: bool, id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRef {
    pub from: From,
    pub source: Source,
}

/// A Hub pack as its page shows it (the website's answer).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Detail {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub items: u32,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub owner_id: String,
    #[serde(default)]
    pub gets: u32,
    #[serde(default, deserialize_with = "flag")]
    pub got: bool,
    #[serde(default)]
    pub names: Vec<String>,
}

fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_bool().unwrap_or_else(|| v.as_i64().unwrap_or(0) != 0))
}

#[derive(Debug, Clone, Default)]
pub struct PackUi {
    details: HashMap<String, Result<Detail, String>>,
    /// following the maker (as the website last said)
    following: HashMap<String, bool>,
}

fn detail_key(brushes: bool, id: &str) -> String {
    format!("pack/{}/{id}", if brushes { "brushes" } else { "hub" })
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State, p: &PackRef) {
    let t = f.theme();
    let m = margins(area);
    // Back, and the bell
    let back = p.from.name().to_string();
    let bl = f.lay_out(&back, &Style::body(14.0, t.ink).weight(600), None);
    let br = Rect::new(m.x, m.y, bl.width + 26.0, 36.0);
    let res = hit(
        f,
        "hub/pack/back",
        br,
        &format!("Back to {back}"),
        Role::Button,
    );
    f.icon(icons::BACK, br.x, br.y + 9.0, 18.0, t.ink);
    f.put_text(&bl, br.x + 24.0, br.y + (36.0 - bl.height) / 2.0);
    if res.clicked || (kit::esc(f) && !f.any_open()) {
        s.hub.go(p.from.page());
        return;
    }
    super::bell::button(f, Rect::new(m.right() - 44.0, m.y - 4.0, 44.0, 44.0), s);
    // what's known about it
    let (name, desc, kind, count, krayumi, got, by, by_id, names, gets) = match &p.source {
        Source::Resource { shelf, id } => {
            super::resources::refresh(s, false);
            super::resources::take(s);
            let it = s
                .hub
                .resources
                .list
                .as_ref()
                .and_then(|l| l.packs.iter().find(|x| &x.id == id && &x.shelf == shelf))
                .cloned();
            let local = crate::packs::library()
                .packs
                .iter()
                .find(|x| &x.id == id)
                .map(|x| x.items.names())
                .unwrap_or_default();
            match it {
                Some(it) => (
                    it.name,
                    it.description,
                    it.kind,
                    it.items,
                    true,
                    it.got,
                    String::new(),
                    String::new(),
                    local,
                    0,
                ),
                None => {
                    kit::put_line(
                        f,
                        "Loading…",
                        m.x,
                        m.y + 80.0,
                        14.0,
                        kit::subtle(),
                        500,
                        None,
                    );
                    return;
                }
            }
        }
        Source::Hub { brushes, id } => {
            let key = detail_key(*brushes, id);
            if let Some(r) = s.hub.net.take(&key) {
                s.hub.pack.details.insert(
                    key.clone(),
                    r.and_then(|v| serde_json::from_value::<Detail>(v).map_err(|e| e.to_string())),
                );
            }
            if !s.hub.pack.details.contains_key(&key) && !s.hub.net.busy(&key) {
                let q = if *brushes { "?source=brushes" } else { "" };
                s.hub.net.get(&key, &format!("/api/app/hub/pack/{id}{q}"));
            }
            match s.hub.pack.details.get(&key).cloned() {
                Some(Ok(d)) => {
                    let mut names = d.names.clone();
                    if names.is_empty() {
                        names = crate::packs::library()
                            .packs
                            .iter()
                            .find(|x| x.id == d.id)
                            .map(|x| x.items.names())
                            .unwrap_or_default();
                    }
                    (
                        d.name,
                        d.description,
                        d.kind,
                        d.items,
                        false,
                        d.got,
                        d.by,
                        d.owner_id,
                        names,
                        d.gets,
                    )
                }
                Some(Err(e)) => {
                    kit::put_line(f, &e, m.x, m.y + 80.0, 14.0, kit::subtle(), 500, Some(m.w));
                    return;
                }
                None => {
                    kit::put_line(
                        f,
                        "Loading…",
                        m.x,
                        m.y + 80.0,
                        14.0,
                        kit::subtle(),
                        500,
                        None,
                    );
                    return;
                }
            }
        }
    };
    let view = Rect::new(m.x, m.y + 64.0, m.w, (m.h - 64.0).max(0.0));
    let wide = m.w >= 980.0;
    let hero_h = 236.0;
    let cols = widgets::columns(m.w);
    let rows = names.len().div_ceil(cols).max(1);
    let total =
        if wide { hero_h } else { hero_h * 2.0 + 260.0 } + 48.0 + 40.0 + rows as f32 * 62.0 + 40.0;
    let mut toggle: Option<bool> = None;
    let mut follow: Option<bool> = None;
    scrolled(f, "hub/pack/scroll", view, total, |f, y0| {
        let mut y = y0;
        let pw = if wide { 380.0 } else { m.w };
        let pv = Rect::new(m.x, y, pw, hero_h);
        widgets::preview(f, &format!("hub/pack/{name}"), pv, &kind, None, &[]);
        let (tx, ty, tw) = if wide {
            (m.x + pw + 40.0, y, m.w - pw - 40.0 - 340.0)
        } else {
            (m.x, y + hero_h + 24.0, m.w)
        };
        let mut yy = ty;
        let count_word = if count > 0 {
            format!(
                "{} · {count} {}",
                widgets::kind_word(&kind),
                widgets::kind_word(&kind).to_lowercase()
            )
        } else {
            widgets::kind_word(&kind).to_string()
        };
        yy += eyebrow(f, &count_word, tx, yy) + 10.0;
        let l = f.lay_out(&name, &Style::display(34.0, t.ink).weight(800), Some(tw));
        f.put_text(&l, tx, yy);
        f.describe_area(
            "hub/pack/title",
            Role::Heading,
            &name,
            Rect::new(tx, yy, l.width, l.height),
        );
        yy += l.height + 10.0;
        if !desc.is_empty() {
            let dl = f.lay_out(
                &desc,
                &Style::body(14.5, t.ink).weight(500),
                Some(tw.min(560.0)),
            );
            f.put_text(&dl, tx, yy);
            yy += dl.height + 10.0;
        }
        let meta = if krayumi {
            "Part of your subscription".to_string()
        } else if gets > 0 {
            format!("In {gets} libraries")
        } else {
            String::new()
        };
        if !meta.is_empty() {
            kit::put_line(f, &meta, tx, yy, 12.5, kit::subtle(), 500, None);
            yy += 24.0;
        }
        yy += 10.0;
        if widgets::get_button(f, "hub/pack/get", Rect::new(tx, yy, 120.0, 40.0), got, true) {
            toggle = Some(!got);
        }
        if got {
            let rw = kit::pill_width(f, "Remove from my library") + 16.0;
            if kit::pill(
                f,
                "hub/pack/remove",
                Rect::new(tx + 132.0, yy, rw, 40.0),
                "Remove from my library",
                Kind::Secondary,
                true,
            ) {
                toggle = Some(false);
            }
        }
        // who made it
        let mr = if wide {
            Rect::new(m.right() - 300.0, y, 300.0, hero_h)
        } else {
            Rect::new(m.x, yy + 64.0, m.w, 220.0)
        };
        card(f, mr);
        let x = mr.x + 22.0;
        let mut my = mr.y + 22.0;
        my += eyebrow(f, "Made by", x, my) + 12.0;
        if krayumi {
            f.put(Quad::rect(x, my, 48.0, 48.0, t.coral).radius(14.0));
            f.icon(
                crate::shell::header::PENCIL,
                x + 14.0,
                my + 14.0,
                20.0,
                t.on_coral,
            );
            kit::put_line(
                f,
                "The Krayumi team",
                x + 60.0,
                my + 4.0,
                15.0,
                t.ink,
                700,
                None,
            );
            kit::put_line(
                f,
                "Included with your subscription",
                x + 60.0,
                my + 26.0,
                12.0,
                kit::subtle(),
                500,
                None,
            );
            my += 64.0;
            kit::put_line(
                f,
                "Made for Krayumi and kept up to date.",
                x,
                my,
                13.0,
                kit::subtle(),
                500,
                Some(mr.w - 44.0),
            );
        } else {
            f.put(
                Quad::rect(
                    x,
                    my,
                    48.0,
                    48.0,
                    crate::shell::header::mix(t.coral, t.paper, 0.5),
                )
                .radius(24.0),
            );
            let initial = by
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            let il = f.lay_out(&initial, &Style::body(18.0, t.ink).weight(700), None);
            f.put_text(
                &il,
                x + (48.0 - il.width) / 2.0,
                my + (48.0 - il.height) / 2.0,
            );
            kit::put_line(f, &by, x + 60.0, my + 12.0, 15.0, t.ink, 700, None);
            my += 64.0;
            let half = (mr.w - 44.0 - 8.0) / 2.0;
            if kit::pill(
                f,
                "hub/pack/profile",
                Rect::new(x, my, half, 36.0),
                "View profile",
                Kind::Secondary,
                !by_id.is_empty(),
            ) {
                crate::shell::account_ui::open_in_browser(&format!(
                    "{}/artists/{by_id}",
                    crate::community::site()
                ));
            }
            let on = s.hub.pack.following.get(&by).copied().unwrap_or(false);
            if kit::pill(
                f,
                "hub/pack/follow",
                Rect::new(x + half + 8.0, my, half, 36.0),
                if on { "Following" } else { "Follow" },
                if on { Kind::Secondary } else { Kind::Primary },
                !by.is_empty(),
            ) {
                follow = Some(!on);
            }
        }
        y = if wide {
            y + hero_h + 48.0
        } else {
            mr.bottom() + 40.0
        };
        // what's inside
        let hl = f.lay_out(
            "What's inside",
            &Style::display(20.0, t.ink).weight(800),
            None,
        );
        f.put_text(&hl, m.x, y);
        y += 40.0;
        if names.is_empty() {
            let msg = if got {
                "It shows here once it's on this computer."
            } else {
                "Get it to see everything inside."
            };
            kit::put_line(f, msg, m.x, y, 13.0, kit::subtle(), 500, None);
        }
        let gap = 16.0;
        let cw = (m.w - (cols - 1) as f32 * gap) / cols as f32;
        for (i, n) in names.iter().enumerate() {
            let r = Rect::new(
                m.x + (i % cols) as f32 * (cw + gap),
                y + (i / cols) as f32 * 62.0,
                cw,
                50.0,
            );
            card(f, r);
            kit::put_line(
                f,
                n,
                r.x + 16.0,
                r.y + 15.0,
                13.0,
                t.ink,
                600,
                Some(r.w - 32.0),
            );
        }
    });
    if let Some(on) = follow {
        s.hub.pack.following.insert(by.clone(), on);
        s.hub.net.post(
            &format!("follow/{by}"),
            "/api/app/follows",
            json!({ "name": by, "on": on }),
        );
    }
    if let Some(g) = toggle {
        match &p.source {
            Source::Resource { shelf, id } => {
                super::resources::set_got(s, &shelf.clone(), &id.clone(), g)
            }
            Source::Hub { brushes, id } => {
                let key = detail_key(*brushes, id);
                if let Some(Ok(d)) = s.hub.pack.details.get_mut(&key) {
                    d.got = g;
                }
                let it = super::library::Item {
                    id: id.clone(),
                    name: name.clone(),
                    kind: kind.clone(),
                    count,
                    origin: if *brushes {
                        super::library::Origin::Brushes
                    } else {
                        super::library::Origin::Hub
                    },
                    by: by.clone(),
                    by_id: by_id.clone(),
                };
                super::library::set_kept(s, &it, g);
            }
        }
    }
}
