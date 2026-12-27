//! The Actions popover (#1148): the project button's popover, in place of the long project
//! menu. A row of icon tabs (Add, Canvas, Share, Video, Prefs, Help), each tab's items as
//! rounded groups, switches inline for what's on or off, and the long lists (View, Film,
//! Sound and video, colour spaces, recent files) as a page of their own inside it, with a
//! way back. Every item of the old menu has a place (a test checks it).

use std::cell::Cell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::corners::{
    FILM, FILM_SUB, HELP_SUB, PHONE, SOUND, SOUND_SUB, TOGETHER, VIEW_SUB,
};
use crate::shell::engine::files;
use crate::shell::header;
use crate::state::{State, Workspace};

/// Its width, and its rows' height.
pub const W: f32 = 380.0;
const ROW_H: f32 = 36.0;
const HEAD_H: f32 = 26.0;
const GROUP_GAP: f32 = 12.0;
const TAB_H: f32 = 52.0;
const TITLE_H: f32 = 30.0;
/// The popover's own padding (the shared popover's).
const PAD: f32 = krayumi_ui::ui::POPOVER_PAD;

/// What a row does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Do {
    /// one of the File menu's items
    File(&'static str),
    /// one of Help's
    Help(&'static str),
    /// one the project menu carried out itself (Live collaboration, the phone, a bug)
    Own(&'static str),
    /// a page of its own inside the popover
    Page(Page),
    /// on or off, inline
    Switch(Switch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    View,
    Film,
    Sound,
    Colours,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    Reference,
    Onion,
    Rulers,
    Dark,
    LeftHanded,
    BrushPill,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub label: &'static str,
    pub does: Do,
}

pub(crate) struct Group {
    pub head: &'static str,
    pub rows: Vec<Row>,
}

pub(crate) struct Tab {
    pub name: &'static str,
    pub icon: &'static str,
    pub groups: Vec<Group>,
}

const fn go(label: &'static str, item: &'static str) -> Row {
    Row {
        label,
        does: Do::File(item),
    }
}
const fn help(label: &'static str, item: &'static str) -> Row {
    Row {
        label,
        does: Do::Help(item),
    }
}
const fn page(label: &'static str, p: Page) -> Row {
    Row {
        label,
        does: Do::Page(p),
    }
}
const fn sw(label: &'static str, w: Switch) -> Row {
    Row {
        label,
        does: Do::Switch(w),
    }
}

/// The tabs as they are for `s`: Video only where there's film to make (#1141, #1143);
/// Save only when it isn't always saved (#1144); Versions with a file; Live collaboration when
/// it's on; recent files when there are some.
pub(crate) fn tabs(s: &State) -> Vec<Tab> {
    let has_file = s.project.path.is_some();
    let together = crate::shell::features::on(&s.settings, crate::shell::features::TOGETHER)
        || s.together.info.is_some();
    let subscriber = crate::looks::subscriber();
    let mut project = vec![
        go("Project settings", header::PROJECT_SETTINGS),
        go("New", "New…"),
        go("Open", "Open…"),
    ];
    if !s.project.recent.is_empty() {
        project.push(page("Open recent", Page::Recent));
    }
    if !s.settings.always_save {
        project.push(go("Save", files::SAVE));
    }
    project.push(go("Save as", "Save as…"));
    if has_file {
        project.push(go("Versions", files::VERSIONS));
    }
    let mut share = vec![
        go("Share link", crate::shell::engine::share::ITEM),
        go("Post to the community", crate::shell::engine::post::ITEM),
        go("Cloud projects", crate::shell::cloud_ui::ITEM),
    ];
    if together {
        share.push(Row {
            label: "Live collaboration",
            does: Do::Own(TOGETHER),
        });
    }
    let mut krayumi = vec![
        go("Start page", "Start page"),
        Row {
            label: "Report a bug",
            does: Do::Own(crate::shell::corners::BUG),
        },
        help("Crash reports", crate::shell::crash_ui::ITEM),
    ];
    if subscriber {
        krayumi.push(help("Suggest a feature", header::SUGGEST));
    }
    krayumi.push(help("About Krayumi", header::ABOUT));
    krayumi.push(go("Quit", "Quit"));
    let mut out = vec![
        Tab {
            name: "Add",
            icon: "M12 5v14 M5 12h14",
            groups: vec![
                Group {
                    head: "Bring in",
                    rows: vec![
                        go("A picture or file", "Import…"),
                        go("A linked picture", "Place linked picture…"),
                    ],
                },
                Group {
                    head: "From elsewhere",
                    rows: vec![Row {
                        label: "From your phone",
                        does: Do::Own(PHONE),
                    }],
                },
            ],
        },
        Tab {
            name: "Canvas",
            icon: "M4 4h16v16H4z M4 9h16 M9 4v16",
            groups: vec![
                Group {
                    head: "Size and colour",
                    rows: vec![
                        go("Canvas size", header::CANVAS_SIZE),
                        go("Crop to the selection", "Crop to selection"),
                        go("Redraw larger", crate::shell::engine::redraw::ITEM),
                        page("Colour space", Page::Colours),
                    ],
                },
                Group {
                    head: "Helpers",
                    rows: vec![
                        sw("Reference pictures", Switch::Reference),
                        sw("Onion skin", Switch::Onion),
                        sw("Rulers", Switch::Rulers),
                        page("View", Page::View),
                    ],
                },
                Group {
                    head: "This project",
                    rows: project,
                },
            ],
        },
        Tab {
            name: "Share",
            icon: "M12 3v12 M7 8l5-5 5 5 M5 14v6h14v-6",
            groups: vec![
                Group {
                    head: "Export",
                    rows: vec![
                        go("Export", "Export…"),
                        go("As SVG", files::SVG_ALL),
                        go("For screens", crate::shell::engine::screens::OPEN),
                        go("A copy for Procreate", "Save a copy as Procreate…"),
                        go("Print", crate::shell::engine::print::OPEN),
                    ],
                },
                Group {
                    head: "Share",
                    rows: share,
                },
            ],
        },
        Tab {
            name: "Video",
            icon: "M4 6h12v12H4z M16 10l5-3v10l-5-3",
            groups: vec![
                Group {
                    head: "Films",
                    rows: vec![
                        help("Time-lapse replay", crate::shell::engine::replay::ITEM),
                        go("A film of the drawing", "Film of the drawing…"),
                        page("Film tools", Page::Film),
                        page("Sound and video", Page::Sound),
                    ],
                },
                Group {
                    head: "Bring in frames",
                    rows: vec![
                        go("An image sequence", "Image sequence…"),
                        go("Frames from a video", "Video frames…"),
                    ],
                },
            ],
        },
        Tab {
            name: "Prefs",
            icon: "M4 21v-7 M4 10V3 M12 21v-9 M12 8V3 M20 21v-5 M20 12V3 M2 14h4 M10 8h4 M18 16h4",
            groups: vec![
                Group {
                    head: "Look and hands",
                    rows: vec![
                        sw("Dark interface", Switch::Dark),
                        sw("Brush name over the canvas", Switch::BrushPill),
                        sw("Left-handed", Switch::LeftHanded),
                    ],
                },
                Group {
                    head: "More",
                    rows: vec![
                        go("Recorded actions", "Actions…"),
                        help("Keyboard shortcuts", header::SHORTCUTS),
                        go("All settings", header::SETTINGS),
                    ],
                },
            ],
        },
        Tab {
            name: "Help",
            icon: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M9.5 9a2.5 2.5 0 1 1 4 2c-.9.6-1.5 1-1.5 2 M12 17h.01",
            groups: vec![
                Group {
                    head: "Learn",
                    rows: vec![
                        help("Help", header::HELP),
                        help("Guide mode", header::GUIDE),
                        help("Tours", header::TOURS),
                        help("Practice", header::PRACTICE),
                        help("Drills and lessons", crate::shell::engine::drills::OPEN),
                        help(
                            "Coach me through a drawing",
                            crate::shell::engine::guided::OPEN,
                        ),
                    ],
                },
                Group {
                    head: "Check",
                    rows: vec![
                        help("Drawing review", crate::shell::check_ui::ITEM),
                        help("Replays", crate::shell::engine::replay::ITEM),
                    ],
                },
                Group {
                    head: "Krayumi",
                    rows: krayumi,
                },
            ],
        },
    ];
    if crate::shell::features::drawing_only(&s.settings) {
        out.retain(|t| t.name != "Video");
    }
    out
}

/// A page's title and rows.
pub(crate) fn page_rows(s: &State, p: Page) -> (&'static str, Vec<(String, String)>) {
    // (label, what's picked, as the project menu's picks are spelled)
    let mut v = Vec::new();
    let title = match p {
        Page::View => {
            // (the classic interface's Panel and Tools have nothing to show here, nor
            // Timeline where the mode has none)
            let strip = s.workspace != Workspace::Draw;
            for (t, _) in header::VIEW_ITEMS {
                if t.is_empty()
                    || *t == header::PANEL_SHOWN
                    || *t == header::TOOLS_SHOWN
                    || (!strip && *t == header::TIMELINE_SHOWN)
                {
                    continue;
                }
                v.push((short(t), format!("{VIEW_SUB} › {t}")));
            }
            "View"
        }
        Page::Film => {
            for t in FILM {
                v.push((short(t), format!("{FILM_SUB} › {t}")));
            }
            "Film tools"
        }
        Page::Sound => {
            for t in SOUND {
                v.push((short(t), format!("{SOUND_SUB} › {t}")));
            }
            "Sound and video"
        }
        Page::Colours => {
            for t in [
                "Convert colours to Display P3",
                "Convert colours to sRGB",
                "Read the colours as the other space",
            ] {
                v.push((t.to_string(), t.to_string()));
            }
            "Colour space"
        }
        Page::Recent => {
            for p in s.project.recent.iter().take(header::RECENT_IN_MENU) {
                let name = p
                    .file_stem()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                v.push((
                    name,
                    format!("{}{}", files::OPEN_RECENT, p.to_string_lossy()),
                ));
            }
            "Open recent"
        }
    };
    (title, v)
}

/// An item's name without its "…" (#1146: short names).
fn short(t: &str) -> String {
    t.trim_end_matches('…').to_string()
}

/// What a row picks, spelled as the project menu's picks (see `corners::project_pick`).
pub(crate) fn pick_of(d: Do) -> Option<String> {
    match d {
        Do::File(x) | Do::Own(x) => Some(x.to_string()),
        Do::Help(x) => Some(format!("{HELP_SUB} › {x}")),
        Do::Page(_) | Do::Switch(_) => None,
    }
}

fn switch_on(s: &State, w: Switch) -> bool {
    match w {
        Switch::Reference => s.settings.reference.shown,
        Switch::Onion => s.onion,
        Switch::Rulers => s.settings.rulers,
        Switch::Dark => crate::shell::dark_theme(&s.settings, None),
        Switch::LeftHanded => s.settings.left_handed,
        Switch::BrushPill => s.settings.brush_pill,
    }
}

fn flip(s: &mut State, w: Switch) {
    match w {
        Switch::Reference => header::view_item(s, header::REFERENCE_SHOWN),
        Switch::Onion => header::view_item(s, "Onion skin"),
        Switch::Rulers => header::view_item(s, "Rulers"),
        Switch::Dark => {
            use crate::settings::Theme;
            s.settings.theme = if switch_on(s, w) {
                Theme::Light
            } else {
                Theme::Dark
            };
        }
        Switch::LeftHanded => s.settings.left_handed = !s.settings.left_handed,
        Switch::BrushPill => s.settings.brush_pill = !s.settings.brush_pill,
    }
}

thread_local! {
    /// The tab open (by name, so a tab hidden later doesn't shift it), and the page.
    static TAB: Cell<&'static str> = const { Cell::new("Canvas") };
    static PAGE: Cell<Option<Page>> = const { Cell::new(None) };
}

/// The tab open now.
pub(crate) fn tab_open() -> &'static str {
    TAB.with(Cell::get)
}

/// The rows' height for `groups`: heads, rows, gaps.
fn groups_h(groups: &[Group]) -> f32 {
    groups
        .iter()
        .map(|g| HEAD_H + g.rows.len() as f32 * ROW_H)
        .sum::<f32>()
        + GROUP_GAP * groups.len().saturating_sub(1) as f32
}

/// The popover `name`, anchored to the button `anchor`, if open: what's picked in it, as
/// the project menu's picks are spelled (the popover put away), or None.
pub fn draw(f: &mut Frame, s: &mut State, name: &str, anchor: Rect) -> Option<String> {
    if !f.is_open(name) {
        // (it opens on its tabs again, never on a page left open)
        PAGE.with(|p| p.set(None));
        return None;
    }
    let all = tabs(s);
    let mut tab = tab_open();
    if !all.iter().any(|t| t.name == tab) {
        tab = all[0].name;
    }
    let page = PAGE.with(Cell::get);
    let tallest = all.iter().map(|t| groups_h(&t.groups)).fold(0.0, f32::max);
    let body_want = match page {
        Some(p) => HEAD_H + page_rows(s, p).1.len() as f32 * ROW_H,
        None => tallest,
    };
    let h = PAD * 2.0 + TITLE_H + 12.0 + TAB_H + 14.0 + body_want;
    let mut picked: Option<String> = None;
    let mut new_tab = None;
    let mut new_page: Option<Option<Page>> = None;
    let mut flipped = None;
    // (where the shared popover puts it: the same place it works out)
    let r = krayumi_ui::ui::popover_place(f.window(), anchor, W, h).rect;
    f.popover_at(name, anchor, W, h, |f| {
        let t = f.theme();
        f.name_rect("window/Actions", r);
        let x = r.x + PAD;
        let w = r.w - PAD * 2.0;
        let mut y = r.y + PAD;
        // the title, or a page's way back and its title
        match page {
            None => {
                let l = f.lay_out("Actions", &Style::display(22.0, t.ink).weight(800), None);
                f.put_text(&l, x + 2.0, y + (TITLE_H - l.height) / 2.0);
            }
            Some(p) => {
                let back = Rect::new(x, y, 110.0, TITLE_H);
                let res = f.interact(id("actions/back"), back);
                f.describe(
                    "actions/back",
                    krayumi_ui::a11y::Role::Button,
                    "Back to Actions",
                );
                if res.hovered {
                    f.put(
                        Quad::rect(back.x, back.y, back.w, back.h, alpha(t.ink, 0.06)).radius(10.0),
                    );
                }
                f.icon_stroked(
                    "M15 6l-6 6 6 6",
                    back.x + 4.0,
                    back.y + 7.0,
                    20.0,
                    t.coral,
                    2.4,
                );
                let l = f.lay_out("Actions", &Style::body(14.0, t.coral).weight(600), None);
                f.put_text(&l, back.x + 28.0, back.y + (TITLE_H - l.height) / 2.0);
                let (title, _) = page_rows(s, p);
                let tl = f.lay_out(title, &Style::body(17.0, t.ink).weight(800), None);
                f.put_text(
                    &tl,
                    r.x + (r.w - tl.width) / 2.0,
                    y + (TITLE_H - tl.height) / 2.0,
                );
                if res.clicked {
                    new_page = Some(None);
                }
            }
        }
        y += TITLE_H + 12.0;
        // the tabs: icons with their names, the picked one in the accent (one highlight)
        let n = all.len() as f32;
        let gap = 6.0;
        let tw = (w - gap * (n - 1.0)) / n;
        for (i, tb) in all.iter().enumerate() {
            let tr = Rect::new(x + i as f32 * (tw + gap), y, tw, TAB_H);
            let wname = format!("actions/tab/{}", tb.name);
            let res = f.interact(id(&wname), tr);
            f.describe(&wname, krayumi_ui::a11y::Role::Tab, tb.name);
            let on = tb.name == tab && page.is_none();
            if let Some(nd) = f.node(id(&wname)) {
                nd.selected = Some(on);
            }
            let (bg, fg) = if on {
                (t.coral, t.on_coral)
            } else if res.hovered {
                (alpha(t.ink, 0.10), t.ink)
            } else {
                (alpha(t.ink, 0.05), t.label)
            };
            f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, bg).radius(12.0));
            f.icon_stroked(
                tb.icon,
                tr.x + (tr.w - 20.0) / 2.0,
                tr.y + 9.0,
                20.0,
                fg,
                2.0,
            );
            let l = f.lay_out(tb.name, &Style::body(11.5, fg).weight(700), None);
            f.put_text(&l, tr.x + (tr.w - l.width) / 2.0, tr.y + 34.0);
            if res.clicked {
                new_tab = Some(tb.name);
                new_page = Some(None);
            }
        }
        y += TAB_H + 14.0;
        // the body: the tab's groups, or the page's rows
        let body = Rect::new(x, y, w, (r.bottom() - PAD - y).max(0.0));
        let groups: &[Group] = match page {
            Some(_) => &[],
            None => all
                .iter()
                .find(|t| t.name == tab)
                .map_or(&[][..], |t| &t.groups[..]),
        };
        let content = match page {
            Some(p) => HEAD_H + page_rows(s, p).1.len() as f32 * ROW_H,
            None => groups_h(groups),
        };
        crate::shell::panel::list(
            f,
            "actions/body",
            body,
            |_, _| content,
            |f, lr| {
                let mut gy = lr.y;
                let mut draw_group = |f: &mut Frame,
                                      head: &str,
                                      rows: &mut dyn Iterator<
                    Item = (String, Option<Do>, Option<String>),
                >,
                                      gy: &mut f32| {
                    let hl = f.lay_out(
                        &head.to_uppercase(),
                        &Style::body(11.0, t.subtle).weight(700),
                        None,
                    );
                    f.put_text(&hl, lr.x + 4.0, *gy + HEAD_H - 8.0 - hl.height);
                    *gy += HEAD_H;
                    let rows: Vec<_> = rows.collect();
                    let gh = rows.len() as f32 * ROW_H;
                    f.put(Quad::rect(lr.x, *gy, lr.w, gh, alpha(t.ink, 0.05)).radius(14.0));
                    for (k, (label, does, pick)) in rows.into_iter().enumerate() {
                        let rr = Rect::new(lr.x, *gy + k as f32 * ROW_H, lr.w, ROW_H);
                        if k > 0 {
                            f.put(Quad::rect(rr.x + 14.0, rr.y, rr.w - 14.0, 1.0, t.line));
                        }
                        let wname = format!("actions/row/{label}");
                        let res = f.interact(id(&wname), rr);
                        let sw = match does {
                            Some(Do::Switch(w)) => Some(w),
                            _ => None,
                        };
                        let role = if sw.is_some() {
                            krayumi_ui::a11y::Role::Switch
                        } else {
                            krayumi_ui::a11y::Role::Button
                        };
                        f.describe(&wname, role, &label);
                        if res.hovered {
                            f.put(
                                Quad::rect(rr.x, rr.y, rr.w, rr.h, alpha(t.ink, 0.05))
                                    .radius(if k == 0 { 14.0 } else { 0.0 }),
                            );
                        }
                        let l = f.lay_out(
                            &label,
                            &Style::body(14.0, t.ink).weight(600),
                            Some(rr.w - 110.0),
                        );
                        f.put_text(&l, rr.x + 14.0, rr.y + (ROW_H - l.height) / 2.0);
                        match (sw, does) {
                            (Some(w), _) => {
                                let on = switch_on(s, w);
                                if let Some(nd) = f.node(id(&wname)) {
                                    nd.selected = Some(on);
                                }
                                let tr =
                                    Rect::new(rr.right() - 14.0 - 46.0, rr.y + 6.0, 46.0, 28.0);
                                f.put(
                                    Quad::rect(
                                        tr.x,
                                        tr.y,
                                        tr.w,
                                        tr.h,
                                        if on { t.coral } else { alpha(t.ink, 0.25) },
                                    )
                                    .radius(14.0),
                                );
                                let kx = if on { tr.x + 20.0 } else { tr.x + 2.0 };
                                f.put(
                                    Quad::rect(kx, tr.y + 2.0, 24.0, 24.0, [1.0; 4]).radius(12.0),
                                );
                                if res.clicked {
                                    flipped = Some(w);
                                }
                            }
                            (None, d) => {
                                // the shortcut, if it has one, then the way in
                                let hint = match d {
                                    Some(Do::File(x)) => header::FILE_ITEMS
                                        .iter()
                                        .find(|(i, _)| *i == x)
                                        .map(|(_, h)| *h)
                                        .unwrap_or(""),
                                    _ => "",
                                };
                                let mut right = rr.right() - 14.0;
                                f.icon_stroked(
                                    "M9 6l6 6-6 6",
                                    right - 14.0,
                                    rr.y + 13.0,
                                    14.0,
                                    t.subtle,
                                    2.2,
                                );
                                right -= 20.0;
                                if !hint.is_empty() {
                                    let hl = f.lay_out(
                                        hint,
                                        &Style::body(12.5, t.subtle).weight(600),
                                        None,
                                    );
                                    f.put_text(
                                        &hl,
                                        right - hl.width,
                                        rr.y + (ROW_H - hl.height) / 2.0,
                                    );
                                }
                                if res.clicked {
                                    match d {
                                        Some(Do::Page(p)) => new_page = Some(Some(p)),
                                        Some(d) => picked = pick_of(d),
                                        None => picked = pick.clone(),
                                    }
                                }
                            }
                        }
                    }
                    *gy += gh + GROUP_GAP;
                };
                match page {
                    Some(p) => {
                        let (title, rows) = page_rows(s, p);
                        let mut it = rows.into_iter().map(|(l, k)| (l, None, Some(k)));
                        draw_group(f, title, &mut it, &mut gy);
                    }
                    None => {
                        for g in groups {
                            let mut it = g
                                .rows
                                .iter()
                                .map(|r| (r.label.to_string(), Some(r.does), None));
                            draw_group(f, g.head, &mut it, &mut gy);
                        }
                    }
                }
            },
        );
    });
    if let Some(w) = flipped {
        flip(s, w);
    }
    if let Some(tb) = new_tab {
        TAB.with(|c| c.set(tb));
    }
    if let Some(p) = new_page {
        PAGE.with(|c| c.set(p));
        f.again_at(std::time::Instant::now());
    }
    if picked.is_some() {
        f.close();
        PAGE.with(|c| c.set(None));
    }
    picked
}

/// Help's Show me for one of the old File menu's items (`item`, as spelled there): the row
/// that does it now, its tab opened (so the row is there once the popover is), or None.
pub(crate) fn point_at(s: &State, item: &str) -> Option<String> {
    for tb in tabs(s) {
        for g in &tb.groups {
            for r in &g.rows {
                if matches!(r.does, Do::File(x) | Do::Help(x) | Do::Own(x) if x == item) {
                    TAB.with(|c| c.set(tb.name));
                    PAGE.with(|c| c.set(None));
                    return Some(format!("actions/row/{}", r.label));
                }
                // (one on a page inside it: that page opened)
                if let Do::Page(p) = r.does
                    && let Some((label, _)) = page_rows(s, p).1.into_iter().find(|(_, k)| k == item)
                {
                    TAB.with(|c| c.set(tb.name));
                    PAGE.with(|c| c.set(Some(p)));
                    return Some(format!("actions/row/{label}"));
                }
            }
        }
    }
    None
}

/// Help's Show me for one of the old View menu's items: the View row, on the Canvas tab.
pub(crate) fn point_at_view(_s: &State) -> Option<String> {
    TAB.with(|c| c.set("Canvas"));
    PAGE.with(|c| c.set(None));
    Some("actions/row/View".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn everything() -> State {
        let mut s = State::demo();
        s.project.path = Some("/tmp/a.krayumi".into());
        s.settings.always_save = false;
        s.settings.here_for.clear();
        crate::shell::features::set(&mut s.settings, crate::shell::features::TOGETHER, true);
        s
    }

    /// Every pick the tabs and pages can make.
    fn picks(s: &State) -> Vec<String> {
        let mut out = Vec::new();
        for tb in tabs(s) {
            for g in &tb.groups {
                for r in &g.rows {
                    match r.does {
                        Do::Page(p) => out.extend(page_rows(s, p).1.into_iter().map(|x| x.1)),
                        d => out.extend(pick_of(d)),
                    }
                }
            }
        }
        out
    }

    /// #1148's Done when: every item of the old project menu has a place.
    #[test]
    fn every_old_menu_item_has_a_place() {
        let s = everything();
        let p = picks(&s);
        for (item, _) in header::FILE_ITEMS {
            if item.is_empty() {
                continue;
            }
            assert!(
                p.iter().any(|x| x == item),
                "{item} has no place in Actions"
            );
        }
        for (item, _) in header::HELP_ITEMS {
            if item.is_empty() || *item == header::SUGGEST {
                continue;
            }
            let want = format!("{HELP_SUB} › {item}");
            assert!(p.contains(&want), "Help's {item} has no place");
        }
        for item in FILM {
            assert!(p.contains(&format!("{FILM_SUB} › {item}")), "{item}");
        }
        for item in SOUND {
            assert!(p.contains(&format!("{SOUND_SUB} › {item}")), "{item}");
        }
        for want in [TOGETHER, PHONE, crate::shell::corners::BUG] {
            assert!(p.iter().any(|x| x == want), "{want}");
        }
        // View's, through its page
        assert!(p.contains(&format!("{VIEW_SUB} › Rulers")));
        // Show me finds a page's row too, and opens that page
        assert_eq!(
            point_at(&s, "Convert colours to sRGB").as_deref(),
            Some("actions/row/Convert colours to sRGB")
        );
        assert_eq!(PAGE.with(Cell::get), Some(Page::Colours));
        PAGE.with(|c| c.set(None));
    }

    #[test]
    fn video_hides_for_drawing_only_and_names_are_short() {
        let mut s = everything();
        assert!(tabs(&s).iter().any(|t| t.name == "Video"));
        s.settings.here_for = vec!["draw".into()];
        assert!(!tabs(&s).iter().any(|t| t.name == "Video"));
        for tb in tabs(&s) {
            for g in &tb.groups {
                for r in &g.rows {
                    assert!(!r.label.ends_with('…'), "{} is long", r.label);
                }
            }
        }
    }

    /// No tab needs scrolling at 900 px high (#1148).
    #[test]
    fn no_tab_scrolls_at_900_high() {
        let s = everything();
        let room =
            900.0 - 16.0 - 40.0 - krayumi_ui::ui::ARROW_H - krayumi_ui::ui::POPOVER_GAP - 8.0;
        for tb in tabs(&s) {
            let h = PAD * 2.0 + TITLE_H + 12.0 + TAB_H + 14.0 + groups_h(&tb.groups);
            assert!(h <= room, "{} is {h} high, room {room}", tb.name);
        }
    }
}
