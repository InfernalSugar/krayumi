//! The Help window (Help › Help…, F1): every feature by area, searchable. A card says what
//! the feature does, where it is (read from the app: the tool rail, the menus, the keys as
//! the user set them), how to use it, tips and related features. It opens on what you're
//! using: the current tool's card. (The catalogue: [`crate::shell::help`].)

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::help::{AREAS, Feature, catalogue};
use crate::shell::kit;
use crate::state::State;

/// The window's own state (in [`State`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HelpUi {
    pub open: bool,
    was: bool,
    /// the card showing (an entry's id)
    pub entry: Option<String>,
    pub search: String,
    /// the card's live preview
    pub player: crate::shell::demo::Player,
    /// the card the "where it is" preview plays for, and since when
    pub way_since: Option<(String, std::time::Instant)>,
}

impl HelpUi {
    /// Opens on entry `id` (None: as it was).
    pub fn show(&mut self, id: Option<&str>) {
        self.open = true;
        if let Some(id) = id {
            self.entry = Some(id.to_string());
            self.search.clear();
        }
    }
}

/// The entry for what's being used now: the current tool's.
pub fn context_entry(s: &State) -> Option<String> {
    let (name, _, _) = crate::shell::tools::tool_info(s.tool);
    catalogue()
        .covering(&format!("tool:{name}"))
        .next()
        .map(|f| f.id.clone())
}

/// Opens Help on what's being used (F1).
pub fn open_here(s: &mut State) {
    let id = context_entry(s);
    s.help.show(id.as_deref());
}

/// How well `f` answers `q` (0: not at all): its title first, then its keywords, summary
/// and steps; each word of the question must be found (a word may be a letter off).
pub fn score(f: &Feature, q: &str) -> u32 {
    let words: Vec<String> = q
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        return 0;
    }
    let title = f.title.to_lowercase();
    let keys = f.keywords.join(" ").to_lowercase();
    let body = format!("{} {} {}", f.summary, f.how.join(" "), f.tips.join(" ")).to_lowercase();
    let mut total = 0;
    for w in &words {
        let s = if title.starts_with(w.as_str()) {
            40
        } else if title.contains(w.as_str()) {
            30
        } else if keys.contains(w.as_str()) {
            20
        } else if body.contains(w.as_str()) {
            10
        } else if w.len() >= 4
            && title
                .split(|c: char| !c.is_alphanumeric())
                .chain(keys.split_whitespace())
                .any(|t| near(t, w))
        {
            8
        } else {
            return 0;
        };
        total += s;
    }
    total
}

/// Whether `a` and `b` are one letter apart (a letter changed, added, left out, or two
/// swapped).
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 || a.is_empty() {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        if i + 1 < a.len() && j + 1 < b.len() && a[i] == b[j + 1] && a[i + 1] == b[j] {
            i += 2;
            j += 2;
        } else if a.len() > b.len() {
            i += 1;
        } else if b.len() > a.len() {
            j += 1;
        } else {
            i += 1;
            j += 1;
        }
    }
    edits + (a.len() - i) + (b.len() - j) <= 1
}

/// The entries answering `q`, best first.
pub fn search(q: &str) -> Vec<&'static Feature> {
    let mut hits: Vec<(u32, &Feature)> = catalogue()
        .features
        .iter()
        .map(|f| (score(f, q), f))
        .filter(|h| h.0 > 0)
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    hits.into_iter().map(|h| h.1).collect()
}

const MAX: (f32, f32) = (1040.0, 720.0);
const LIST_W: f32 = 280.0;

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.help.open;
    let mut was = s.help.was;
    let size = (
        MAX.0.min(win.w - 48.0).max(560.0),
        MAX.1.min(win.h - 48.0).max(420.0),
    );
    let inner = kit::modal_content(win, size);
    let keys = s.settings.keys.clone();
    let mut pick: Option<String> = None;
    // the card's Show me (where the feature is, lit up)
    let show = s
        .help
        .entry
        .as_deref()
        .and_then(|id| catalogue().get(id))
        .and_then(|x| crate::shell::spotlight::plan(x, s));
    let mut show_me = false;
    let try_spot = s
        .help
        .entry
        .as_deref()
        .and_then(|id| catalogue().get(id))
        .and_then(|x| crate::shell::spotlight::try_it(x, s));
    let mut try_me = false;
    let practice = s
        .help
        .entry
        .as_deref()
        .and_then(crate::shell::tour::practice_for);
    let mut practise = false;
    // the card's live preview, played on to now
    let still = s.settings.reduce_motion;
    let preview: Option<Preview> = s
        .help
        .entry
        .as_deref()
        .and_then(|id| catalogue().get(id))
        .and_then(|x| x.demo.clone())
        .and_then(|d| {
            let g = s.help.player.play(&d, still)?;
            let (w, h) = g.0.size();
            Some(Preview {
                w,
                h,
                rgba: g.0.picture.clone(),
                pointer: g.0.pointer,
                caption: g.0.caption.clone(),
                ended: g.0.ended,
            })
        });
    let mut replay = false;
    // no demo: the way there, played (from when the card opened)
    let way = match (
        &preview,
        s.help.entry.as_deref().and_then(|id| catalogue().get(id)),
    ) {
        (None, Some(x)) => crate::shell::path_preview::way(x, s).map(|w| {
            let now = std::time::Instant::now();
            let since = match &s.help.way_since {
                Some((id, at)) if *id == x.id => *at,
                _ => {
                    s.help.way_since = Some((x.id.clone(), now));
                    now
                }
            };
            (w, now.duration_since(since).as_secs_f32())
        }),
        _ => None,
    };
    let h = &mut s.help;
    if h.entry.is_none() {
        h.entry = catalogue().features.first().map(|f| f.id.clone());
    }
    kit::modal(
        f,
        "dialog/help",
        &mut open,
        &mut was,
        win,
        size,
        "Help",
        |f| {
            let t = f.theme();
            let _ = f.alloc(0.0, inner.h);
            // ---- left: search, then the areas and their features (or what the search found)
            let left = Rect::new(inner.x, inner.y, LIST_W, inner.h);
            f.column_in(left, 8.0, |f| {
                f.text_field("help/search", &mut h.search, "Search help", LIST_W);
                let rows: Vec<(bool, String, String)> = if h.search.trim().is_empty() {
                    let mut v = Vec::new();
                    for (area, name) in AREAS {
                        let list: Vec<&Feature> = catalogue()
                            .features
                            .iter()
                            .filter(|x| x.area == *area)
                            .collect();
                        if list.is_empty() {
                            continue;
                        }
                        v.push((true, String::new(), name.to_string()));
                        v.extend(list.iter().map(|x| (false, x.id.clone(), x.title.clone())));
                    }
                    v
                } else {
                    search(&h.search)
                        .iter()
                        .map(|x| (false, x.id.clone(), x.title.clone()))
                        .collect()
                };
                let row_h = |head: bool| if head { 30.0 } else { 34.0 };
                let content: f32 = rows.iter().map(|r| row_h(r.0) + 2.0).sum::<f32>() + 8.0;
                let list_h = inner.h - 52.0;
                if rows.is_empty() {
                    let l = f.lay_out(
                        "Nothing found. Try another word.",
                        &Style::body(13.0, kit::subtle()),
                        Some(LIST_W),
                    );
                    let r = f.alloc(LIST_W, l.height);
                    f.put_text(&l, r.x, r.y);
                }
                f.scroll_area("help/list", list_h, content, |f| {
                    for (head, eid, title) in &rows {
                        if *head {
                            let r = f.alloc(LIST_W - 12.0, 28.0);
                            let l = f.lay_out(
                                &title.to_uppercase(),
                                &Style::body(11.0, kit::subtle()).weight(700),
                                None,
                            );
                            f.put_text(&l, r.x + 10.0, r.bottom() - l.height - 2.0);
                            continue;
                        }
                        let r = f.alloc(LIST_W - 12.0, 32.0);
                        let res = f.interact(krayumi_ui::ui::id(&format!("help/item/{eid}")), r);
                        let on = h.entry.as_deref() == Some(eid.as_str());
                        if on || res.hovered {
                            f.put(
                                Quad::rect(
                                    r.x,
                                    r.y,
                                    r.w,
                                    r.h,
                                    if on { t.line } else { alpha(t.ink, 0.05) },
                                )
                                .radius(10.0),
                            );
                        }
                        let l = f.lay_out(
                            title,
                            &Style::body(14.0, t.ink).weight(if on { 700 } else { 500 }),
                            None,
                        );
                        f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                        if res.clicked {
                            pick = Some(eid.clone());
                        }
                    }
                });
            });
            // ---- right: the card
            let right = Rect::new(
                inner.x + LIST_W + 24.0,
                inner.y,
                inner.w - LIST_W - 24.0,
                inner.h,
            );
            f.put(Quad::rect(right.x - 12.0, right.y, 1.0, right.h, t.line));
            let Some(x) = h.entry.as_deref().and_then(|id| catalogue().get(id)) else {
                return;
            };
            let cw = right.w - 16.0;
            f.column_in(right, 10.0, |f| {
                let content = card_height(f, x, cw, &keys)
                    + preview.as_ref().map_or(0.0, |p| preview_height(f, p, cw))
                    + way.as_ref().map_or(0.0, |_| WAY_H + 12.0);
                f.scroll_area("help/card", right.h, content, |f| {
                    card(
                        f,
                        x,
                        cw,
                        &keys,
                        &mut pick,
                        preview.as_ref(),
                        &mut replay,
                        way.as_ref().map(|(w, t)| (w, *t, still)),
                    );
                });
                // Show me, at the card's top right
                if show.is_some() {
                    let bw = kit::pill_width(f, "Show me");
                    let b = Rect::new(right.right() - bw - 16.0, right.y, bw, 40.0);
                    if kit::pill(f, "help/show-me", b, "Show me", Kind::Primary, true) {
                        show_me = true;
                    }
                    let mut left = b.x;
                    if try_spot.is_some() {
                        let tw = kit::pill_width(f, "Try it");
                        let tb = Rect::new(b.x - 8.0 - tw, b.y, tw, 40.0);
                        left = tb.x;
                        if kit::pill(f, "help/try-it", tb, "Try it", Kind::Secondary, true) {
                            try_me = true;
                        }
                    }
                    if practice.is_some() {
                        let pw = kit::pill_width(f, "Practice");
                        let pb = Rect::new(left - 8.0 - pw, b.y, pw, 40.0);
                        if kit::pill(f, "help/practice", pb, "Practice", Kind::Secondary, true) {
                            practise = true;
                        }
                    }
                }
            });
        },
    );
    let h = &mut s.help;
    if let Some(p) = pick {
        h.entry = Some(p);
    }
    h.open = open;
    h.was = was;
    if replay {
        s.help.player.restart();
    }
    // (a preview playing: the next frame soon)
    if s.help.open && (preview.is_some() || way.is_some()) && !still {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(33));
    }
    if practise && let Some((set, at)) = practice {
        f.close();
        s.help.was = false;
        crate::shell::tour::practise(s, set, at);
        return;
    }
    if try_me && let Some(spot) = try_spot {
        f.close();
        s.help.was = false;
        crate::shell::spotlight::start(s, spot);
        return;
    }
    if show_me && let Some(spot) = show {
        f.close();
        s.help.was = false;
        crate::shell::spotlight::start(s, spot);
    }
}

/// Section headings in the card.
fn section(f: &mut Frame, text: &str) {
    let l = f.lay_out(text, &Style::body(12.0, kit::subtle()).weight(700), None);
    let r = f.alloc(0.0, l.height + 4.0);
    f.put_text(&l, r.x, r.y + 4.0);
}

fn para(f: &mut Frame, text: &str, w: f32, x_off: f32, style: &Style) -> f32 {
    let l = f.lay_out(text, style, Some(w - x_off));
    let r = f.alloc(w, l.height);
    f.put_text(&l, r.x + x_off, r.y);
    l.height
}

/// The card's height (laid out as [`card`] lays it out).
fn card_height(f: &mut Frame, x: &Feature, w: f32, keys: &crate::shell::shortcuts::Keymap) -> f32 {
    let t = f.theme();
    let body = Style::body(15.0, t.ink);
    let mut hgt = f
        .lay_out(
            &x.title,
            &Style::display(26.0, t.ink).weight(800),
            Some(w - 340.0),
        )
        .height
        + 10.0;
    hgt += f.lay_out(&x.summary, &body, Some(w)).height + 10.0;
    let chips = crate::shell::help::where_chips(&x.at, keys);
    hgt += 20.0 + chip_rows(f, &chips, w) * 40.0 + 10.0;
    if !x.how.is_empty() {
        hgt += 20.0;
        for step in &x.how {
            hgt += f.lay_out(step, &body, Some(w - 34.0)).height + 10.0;
        }
    }
    if !x.tips.is_empty() {
        hgt += 20.0;
        for tip in &x.tips {
            hgt += f.lay_out(tip, &body, Some(w - 22.0)).height + 10.0;
        }
    }
    if x.how.is_empty() {
        hgt += 40.0;
    }
    if !x.related.is_empty() {
        hgt += 20.0 + 54.0;
    }
    hgt + 24.0
}

/// How many rows the chips take `w` wide.
fn chip_rows(f: &mut Frame, chips: &[String], w: f32) -> f32 {
    let mut rows = 1.0;
    let mut x = 0.0;
    for c in chips {
        let cw = f
            .lay_out(c, &Style::body(13.0, [0.0; 4]).weight(600), None)
            .width
            + 24.0;
        if x > 0.0 && x + cw > w {
            rows += 1.0;
            x = 0.0;
        }
        x += cw + 8.0;
    }
    rows
}

/// The "where it is" preview's height in the card.
const WAY_H: f32 = 210.0;

/// A preview's frame, as the card shows it.
pub struct Preview {
    w: u32,
    h: u32,
    rgba: std::sync::Arc<Vec<u8>>,
    pointer: Option<(f32, f32, bool)>,
    caption: String,
    ended: bool,
}

/// The preview's size in a card `w` wide: (width, height of the picture).
fn preview_box(p: &Preview, w: f32) -> (f32, f32) {
    let k = (w / p.w as f32).min(240.0 / p.h as f32);
    (p.w as f32 * k, p.h as f32 * k)
}

fn preview_height(f: &mut Frame, p: &Preview, w: f32) -> f32 {
    let (_, h) = preview_box(p, w);
    let cap = f
        .lay_out(&p.caption, &Style::body(13.0, kit::subtle()), Some(w))
        .height;
    h + 8.0 + cap.max(16.0) + 16.0
}

/// The live preview: the demo's picture, the pointer where the hand is, its caption (with
/// ▶ when reduce motion stopped it).
fn preview(f: &mut Frame, p: &Preview, w: f32, replay: &mut bool) {
    let t = f.theme();
    let (pw, ph) = preview_box(p, w);
    let r = f.alloc(w, ph);
    let pic = Rect::new(r.x, r.y, pw, ph);
    f.picture("help/demo", p.w, p.h, &p.rgba, pic);
    f.put(Quad::rect(pic.x, pic.y, pic.w, pic.h, [0.0; 4]).border(1.0, t.line));
    if let Some((x, y, down)) = p.pointer.filter(|_| !p.ended) {
        let (sx, sy) = (pic.x + x / p.w as f32 * pw, pic.y + y / p.h as f32 * ph);
        if down {
            f.put(Quad::rect(sx - 14.0, sy - 14.0, 28.0, 28.0, alpha(t.coral, 0.25)).radius(14.0));
        }
        f.put(
            Quad::rect(
                sx - 7.0,
                sy - 7.0,
                14.0,
                14.0,
                if down { t.coral } else { t.card },
            )
            .radius(7.0)
            .border(2.0, t.ink),
        );
    }
    if p.ended {
        let bw = kit::pill_width(f, "▶ Play");
        if kit::pill(
            f,
            "help/demo-play",
            Rect::new(pic.right() - bw - 10.0, pic.bottom() - 50.0, bw, 40.0),
            "▶ Play",
            Kind::Secondary,
            true,
        ) {
            *replay = true;
        }
    }
    let cap = f.lay_out(&p.caption, &Style::body(13.0, kit::subtle()), Some(w));
    let r = f.alloc(w, cap.height.max(16.0));
    f.put_text(&cap, r.x, r.y);
}

#[allow(clippy::too_many_arguments)]
fn card(
    f: &mut Frame,
    x: &Feature,
    w: f32,
    keys: &crate::shell::shortcuts::Keymap,
    pick: &mut Option<String>,
    shown: Option<&Preview>,
    replay: &mut bool,
    way: Option<(&crate::shell::path_preview::Way, f32, bool)>,
) {
    let t = f.theme();
    let body = Style::body(15.0, t.ink);
    para(
        f,
        &x.title,
        w - 340.0,
        0.0,
        &Style::display(26.0, t.ink).weight(800),
    );
    para(f, &x.summary, w, 0.0, &body);
    if let Some(p) = shown {
        preview(f, p, w, replay);
    }
    if let Some((way, t, still)) = way {
        let r = f.alloc(w, WAY_H);
        let pw = w.min(WAY_H * 360.0 / 220.0 * 1.15);
        crate::shell::path_preview::draw(f, Rect::new(r.x, r.y, pw, WAY_H), way, t, still);
    }
    // where it is
    section(f, "WHERE");
    let chips = crate::shell::help::where_chips(&x.at, keys);
    let rows = chip_rows(f, &chips, w);
    let area = f.alloc(w, rows * 40.0);
    let (mut cx, mut cy) = (area.x, area.y);
    for c in &chips {
        let l = f.lay_out(c, &Style::body(13.0, t.ink).weight(600), None);
        let cw = l.width + 24.0;
        if cx > area.x && cx + cw > area.x + w {
            cx = area.x;
            cy += 40.0;
        }
        f.put(Quad::rect(cx, cy, cw, 32.0, t.line).radius(16.0));
        f.put_text(&l, cx + 12.0, cy + (32.0 - l.height) / 2.0);
        cx += cw + 8.0;
    }
    if !x.how.is_empty() {
        section(f, "HOW");
        for (i, step) in x.how.iter().enumerate() {
            let hgt = f.lay_out(step, &body, Some(w - 34.0)).height;
            let r = f.alloc(w, hgt);
            f.put(Quad::rect(r.x, r.y + 1.0, 22.0, 22.0, t.coral).radius(11.0));
            let n = f.lay_out(
                &(i + 1).to_string(),
                &Style::body(12.0, t.on_coral).weight(700),
                None,
            );
            f.put_text(
                &n,
                r.x + (22.0 - n.width) / 2.0,
                r.y + 1.0 + (22.0 - n.height) / 2.0,
            );
            let l = f.lay_out(step, &body, Some(w - 34.0));
            f.put_text(&l, r.x + 34.0, r.y);
        }
    }
    if !x.tips.is_empty() {
        section(f, "TIPS");
        for tip in &x.tips {
            let hgt = f.lay_out(tip, &body, Some(w - 22.0)).height;
            let r = f.alloc(w, hgt);
            f.put(Quad::rect(r.x + 4.0, r.y + 8.0, 6.0, 6.0, t.ink).radius(3.0));
            let l = f.lay_out(tip, &body, Some(w - 22.0));
            f.put_text(&l, r.x + 22.0, r.y);
        }
    }
    if x.how.is_empty() {
        para(
            f,
            "The steps for this are being written.",
            w,
            0.0,
            &Style::body(13.0, kit::subtle()),
        );
    }
    if !x.related.is_empty() {
        section(f, "SEE ALSO");
        f.row(44.0, |f| {
            for r in &x.related {
                if let Some(rf) = catalogue().get(r)
                    && f.button(&format!("help/related/{r}"), &rf.title, Kind::Secondary)
                        .clicked
                {
                    *pick = Some(r.clone());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_by_title_keyword_and_a_letter_off() {
        assert_eq!(search("brush")[0].id, "tool.brush");
        assert_eq!(search("bucket")[0].id, "tool.fill", "a keyword");
        assert_eq!(search("erasr")[0].id, "tool.eraser", "a letter left out");
        assert_eq!(search("smugde")[0].id, "tool.smudge", "two letters swapped");
        assert!(search("zzqqxx").is_empty());
        assert!(search("onion skin").iter().any(|f| f.id == "anim.onion"));
    }

    #[test]
    fn f1_opens_on_the_tool_in_use() {
        let mut s = State::demo();
        s.tool = crate::state::Tool::Gradient;
        open_here(&mut s);
        assert!(s.help.open);
        assert_eq!(s.help.entry.as_deref(), Some("tool.gradient"));
    }

    #[test]
    fn where_shows_the_keys_as_set() {
        use crate::shell::help::where_chips;
        let mut keys = crate::shell::shortcuts::defaults();
        let at = vec!["tool:Brush".to_string(), "key:brush".to_string()];
        assert_eq!(where_chips(&at, &keys), ["Tool rail › Brush", "B · Brush"]);
        keys.insert("brush".into(), "Ctrl+B".into());
        assert_eq!(where_chips(&at, &keys)[1], "Ctrl+B · Brush");
        let at = vec!["window:Export".to_string(), "file:Export…".to_string()];
        assert_eq!(where_chips(&at, &keys), ["File › Export…"]);
    }
}
