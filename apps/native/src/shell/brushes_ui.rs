//! The Brushes tab: the brush library as the current app's `BrushPicker.svelte` shows it.
//! A category (Favourites, Recent, My brushes, then the library's eleven) and a search over
//! every brush (name or author); a grid of the brushes, each a stroke drawn with it
//! ([`preview`]: drawn off the window's thread, kept), a star to keep it in Favourites, a
//! right-click menu (favourite, duplicate into My brushes; mine also rename and delete);
//! Import brushes… (`.myb`, `.abr`, `.brush`, `.brushset`, a picture); then the size (¼× to
//! Settings' largest, shown in pixels), the opacity and the tool's steady lines.
//!
//! Only the pictures of brushes on screen are asked for, so opening the tab draws a dozen,
//! not 312.

use std::sync::{Arc, Mutex};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::brushes::{self as br, mine, preview};
use crate::state::{State, Tool};

fn paper() -> [f32; 4] {
    krayumi_ui::theme::current().paper
}
fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}

/// The category menu's name, and the brush menu's.
pub const CATEGORY_MENU: &str = "panel/brush-category";
pub const BRUSH_MENU: &str = "panel/brush-menu";
const STAR: &str = "M12 3l2.7 5.6 6.1.8-4.5 4.2 1.1 6.1L12 16.8l-5.4 2.9 1.1-6.1-4.5-4.2 6.1-.8Z";

/// A tile: the picture and the name under it.
const TILE_W: f32 = 64.0;
const TILE_H: f32 = 90.0;
const PIC: f32 = 56.0;
const TILE_GAP: f32 = 6.0;

/// An import running off the window's thread: its answer once done.
type Importing = Arc<Mutex<Option<(Vec<(mine::Custom, br::import::Extras)>, Vec<String>)>>>;

/// The picker's own state.
#[derive(Debug, Clone, Default)]
pub struct Picker {
    /// "favourites", "recent", "mine" or a category's id ("": not chosen yet)
    pub category: String,
    pub query: String,
    /// the brush the open menu is for
    pub menu_for: String,
    /// One of My brushes being renamed, and the name so far
    pub renaming: Option<String>,
    draft: String,
    focus: bool,
    /// how the last import went
    pub note: String,
    /// the brush creator, while open (`shell/creator.rs`)
    pub creator: Option<crate::shell::creator::Creator>,
    /// the Texture & shape window
    pub texture: crate::shell::creator::TextureWin,
    /// the file dialog asked, an import reading
    asked: Option<Arc<Mutex<Asked>>>,
    importing: Option<Importing>,
    /// where each tile was drawn this pass (tests aim at them)
    #[cfg(test)]
    pub hits: Vec<(String, Rect)>,
    /// where the brush menu last opened
    #[cfg(test)]
    pub menu_at: (f32, f32),
    /// one of My brushes to delete once the person says so (Settings asks first), and
    /// whether the question showed at the last pass
    pub confirm_delete: Option<String>,
    confirm_was: bool,
}

/// The ids shown in the category (or the search), in order.
pub(crate) fn shown(s: &State) -> Vec<String> {
    let p = &s.panel.picker;
    if !p.query.trim().is_empty() {
        let q = p.query.trim().to_lowercase();
        let mut out: Vec<String> = br::search(&q)
            .into_iter()
            .map(|b| b.id.to_string())
            .collect();
        out.extend(
            mine::list()
                .into_iter()
                .filter(|b| b.name.to_lowercase().contains(&q))
                .map(|b| b.id),
        );
        return out;
    }
    in_kind(s, &p.category)
}

/// The brushes of one kind ("favourites", "recent", "mine", or a library category).
pub(crate) fn in_kind(s: &State, kind: &str) -> Vec<String> {
    match kind {
        "favourites" => s
            .settings
            .favourite_brushes
            .iter()
            .filter(|id| br::exists(id))
            .cloned()
            .collect(),
        "recent" => s
            .settings
            .recent_brushes
            .iter()
            .filter(|id| br::exists(id))
            .cloned()
            .collect(),
        "mine" => mine::list().into_iter().map(|b| b.id).collect(),
        c => br::in_category(c).map(|b| b.id.to_string()).collect(),
    }
}

/// The category to open on: Favourites if there are any, else the picked brush's.
fn first_category(s: &State) -> String {
    let id = s.paint_brush();
    if br::is_custom(id) {
        return "mine".into();
    }
    if !s.settings.favourite_brushes.is_empty() {
        return "favourites".into();
    }
    br::bundled(id)
        .map_or(br::CATEGORIES[0].0, |b| b.category)
        .to_string()
}

fn category_name(c: &str) -> String {
    match c {
        "favourites" => "Favourites".into(),
        "recent" => "Recent".into(),
        "mine" => "My brushes".into(),
        c => br::CATEGORIES
            .iter()
            .find(|x| x.0 == c)
            .map_or("Brushes", |x| x.1)
            .to_string(),
    }
}

/// The tab's top: the category and the search, then the grid (as tall as `grid_h`), then
/// Import. Returns where the grid's part ends.
pub fn library(f: &mut Frame, body: Rect, grid_bottom: f32, s: &mut State) {
    let t = f.theme();
    if s.panel.picker.category.is_empty() {
        s.panel.picker.category = first_category(s);
    }
    poll_import(s);
    let h = 36.0;
    // the category: a button opening its menu
    let cw = 118.0;
    let cr = Rect::new(body.x, body.y, cw, h);
    let searching = !s.panel.picker.query.trim().is_empty();
    let label = if searching {
        "Every category".to_string()
    } else {
        category_name(&s.panel.picker.category)
    };
    let res = f.interact(id("panel/brush-category-button"), cr);
    f.put(
        Quad::rect(
            cr.x,
            cr.y,
            cr.w,
            cr.h,
            if res.hovered {
                alpha(t.ink, 0.1)
            } else {
                paper()
            },
        )
        .radius(12.0),
    );
    let l = f.lay_out(
        &label,
        &Style::body(13.0, t.ink).weight(600),
        Some(cw - 30.0),
    );
    f.put_text(&l, cr.x + 12.0, cr.y + (h - l.height) / 2.0);
    f.icon_stroked(
        "M6 9l6 6 6-6",
        cr.right() - 22.0,
        cr.y + 11.0,
        14.0,
        t.ink,
        2.2,
    );
    if res.clicked && !searching {
        f.open(CATEGORY_MENU, cr.x, cr.bottom() + 4.0);
    }
    if res.hovered && searching {
        f.tooltip(
            id("panel/brush-category-button"),
            "Searching every category",
            cr,
        );
    }
    // the search
    let sr = Rect::new(cr.right() + 8.0, body.y, body.w - cw - 8.0, h);
    let n = br::BRUSHES.len();
    let mut q = std::mem::take(&mut s.panel.picker.query);
    f.row_in(sr, 0.0, |f| {
        f.text_field(
            "panel/brush-search",
            &mut q,
            &format!("Search {n} brushes…"),
            sr.w,
        );
    });
    s.panel.picker.query = q;
    category_menu(f, s);

    // the grid
    let mut y = body.y + h + 10.0;
    if let Some(rid) = s.panel.picker.renaming.clone() {
        y = rename(f, s, &rid, Rect::new(body.x, y, body.w, h)) + 8.0;
    }
    // Import, under the grid
    let ih = 32.0;
    let note_h = if s.panel.picker.note.is_empty() {
        0.0
    } else {
        f.lay_out(
            &s.panel.picker.note,
            &Style::body(12.0, subtle()),
            Some(body.w),
        )
        .height
            + 6.0
    };
    // New, Edit…, Texture…, Import…: in a row of four, or two rows of two where the four
    // don't fit (a narrow panel): no word runs into the next
    let gap = 6.0;
    let w4 = (body.w - 3.0 * gap) / 4.0;
    let widest = ["New", "Edit…", "Texture…", "Import…", "Reading…"]
        .iter()
        .map(|l| crate::shell::kit::pill_width(f, l) - 36.0 + 12.0)
        .fold(0.0f32, f32::max);
    let two_rows = widest > w4;
    let buttons_h = if two_rows { 2.0 * ih + gap } else { ih };
    let grid = Rect::new(
        body.x,
        y,
        body.w,
        (grid_bottom - y - buttons_h - 8.0 - note_h).max(0.0),
    );
    grid_of(f, grid, s);
    let row = Rect::new(body.x, grid.bottom() + 8.0, body.w, buttons_h);
    let cell = |i: f32| {
        if two_rows {
            let w2 = (row.w - gap) / 2.0;
            let (c, r) = (i % 2.0, (i / 2.0).floor());
            Rect::new(row.x + c * (w2 + gap), row.y + r * (ih + gap), w2, ih)
        } else {
            Rect::new(row.x + i * (w4 + gap), row.y, w4, ih)
        }
    };
    if crate::shell::kit::pill(f, "panel/brush-new", cell(0.0), "New", Kind::Ghost, true) {
        s.panel.picker.creator = Some(crate::shell::creator::Creator::new(None));
    }
    let bid = s.paint_brush().to_string();
    let edit_r = cell(1.0);
    if crate::shell::kit::pill(f, "panel/brush-edit", edit_r, "Edit…", Kind::Ghost, true) {
        s.panel.picker.creator = Some(crate::shell::creator::Creator::new(Some(&bid)));
    }
    if f.interact(id("panel/brush-edit"), edit_r).hovered {
        let tip = if br::is_custom(&bid) {
            format!("Edit “{}”", br::name(&bid))
        } else {
            format!("Adjust “{}” and save as mine", br::name(&bid))
        };
        f.tooltip(id("panel/brush-edit"), &tip, edit_r);
    }
    let tex_r = cell(2.0);
    if crate::shell::kit::pill(
        f,
        "panel/brush-texture",
        tex_r,
        "Texture…",
        Kind::Ghost,
        true,
    ) {
        s.panel.picker.texture.open = true;
    }
    let ir = cell(3.0);
    let busy = s.panel.picker.asked.is_some() || s.panel.picker.importing.is_some();
    if crate::shell::kit::pill(
        f,
        "panel/brush-import",
        ir,
        if busy { "Reading…" } else { "Import…" },
        Kind::Ghost,
        !busy,
    ) {
        start_import(s);
    }
    if !s.panel.picker.note.is_empty() {
        let l = f.lay_out(
            &s.panel.picker.note,
            &Style::body(12.0, subtle()),
            Some(body.w),
        );
        f.put_text(&l, body.x, row.bottom() + 6.0);
    }
    if busy {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(50));
    }
}

fn category_menu(f: &mut Frame, s: &mut State) {
    let mine_n = mine::list().len();
    let picked = f.menu(CATEGORY_MENU, |m| {
        // (sixty-odd categories: a short list that scrolls, not one the window's height)
        m.max_height(420.0);
        m.head("Brushes");
        m.item(
            "Favourites",
            &s.settings.favourite_brushes.len().to_string(),
        );
        m.item("Recent", "");
        m.item(
            "My brushes",
            &if mine_n > 0 {
                mine_n.to_string()
            } else {
                String::new()
            },
        );
        m.separator();
        for (c, name) in br::CATEGORIES {
            m.item(name, &br::in_category(c).count().to_string());
        }
    });
    if let Some(p) = picked {
        s.panel.picker.category = match p.as_str() {
            "Favourites" => "favourites".into(),
            "Recent" => "recent".into(),
            "My brushes" => "mine".into(),
            name => br::CATEGORIES
                .iter()
                .find(|c| c.1 == name)
                .map_or_else(|| s.panel.picker.category.clone(), |c| c.0.to_string()),
        };
    }
}

fn grid_of(f: &mut Frame, area: Rect, s: &mut State) {
    let t = f.theme();
    #[cfg(test)]
    s.panel.picker.hits.clear();
    let ids = shown(s);
    if ids.is_empty() {
        let text = match (
            s.panel.picker.query.trim().is_empty(),
            s.panel.picker.category.as_str(),
        ) {
            (false, _) => "No brushes match.",
            (_, "favourites") => "Right-click a brush, or tap its star, to keep it here.",
            (_, "recent") => "Brushes you pick show here.",
            (_, "mine") => {
                "Duplicate any brush to make it yours, or import brushes from another app."
            }
            _ => "No brushes here.",
        };
        let l = f.lay_out(text, &Style::body(13.0, subtle()), Some(area.w));
        f.put_text(&l, area.x, area.y + 8.0);
        return;
    }
    // (the scroll bar keeps 10 px)
    let cols = (((area.w - 10.0) + TILE_GAP) / (TILE_W + TILE_GAP))
        .floor()
        .max(1.0) as usize;
    let rows = ids.len().div_ceil(cols);
    let content_h = rows as f32 * (TILE_H + TILE_GAP) - TILE_GAP;
    let span = cols as f32 * (TILE_W + TILE_GAP) - TILE_GAP;
    let picked = s.paint_brush().to_string();
    let mut pending = false;
    let mut menu: Option<(String, (f32, f32))> = None;
    let mut toggle: Option<String> = None;
    let mut pick: Option<String> = None;
    let mut draw = |f: &mut Frame, r: Rect, pending: &mut bool, s: &mut State| {
        let x0 = r.x + ((r.w.min(area.w - 10.0)) - span).max(0.0) / 2.0;
        for (k, bid) in ids.iter().enumerate() {
            let (c, row) = (k % cols, k / cols);
            let tr = Rect::new(
                x0 + c as f32 * (TILE_W + TILE_GAP),
                r.y + row as f32 * (TILE_H + TILE_GAP),
                TILE_W,
                TILE_H,
            );
            // (only what's on screen: its picture is asked for then)
            if tr.bottom() < area.y || tr.y > area.bottom() {
                continue;
            }
            #[cfg(test)]
            s.panel.picker.hits.push((format!("brush/{bid}"), tr));
            let res = f.interact(id(&format!("panel/brush/{bid}")), tr);
            let on = *bid == picked;
            if on || res.hovered {
                let c = if on { paper() } else { alpha(paper(), 0.6) };
                f.put(Quad::rect(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, tr.h + 6.0, c).radius(12.0));
            }
            let pr = Rect::new(tr.x + (TILE_W - PIC) / 2.0, tr.y + 2.0, PIC, PIC);
            f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0, 1.0, 1.0, 1.0]).radius(10.0));
            match preview::get(bid) {
                Some(px) => {
                    let key = format!(
                        "brush/{bid}@{}",
                        if br::is_custom(bid) {
                            mine::generation()
                        } else {
                            0
                        }
                    );
                    f.picture_kept(&key, preview::SIDE, preview::SIDE, &px, pr);
                }
                None => *pending = true,
            }
            if on {
                f.put(
                    Quad::rect(pr.x - 1.5, pr.y - 1.5, pr.w + 3.0, pr.h + 3.0, [0.0; 4])
                        .radius(11.5)
                        .border(2.0, t.coral),
                );
            }
            let name = br::name(bid);
            let l = f.lay_out(
                &name,
                &Style::body(11.0, t.ink).weight(600),
                Some(TILE_W + 4.0),
            );
            f.put_text(
                &l,
                tr.x + (TILE_W - l.width.min(TILE_W + 4.0)) / 2.0,
                pr.bottom() + 4.0,
            );
            // the star: a favourite's always shows, the others' on hover
            let fav = br::is_favourite(s, bid);
            let star = Rect::new(pr.right() - 20.0, pr.y + 2.0, 18.0, 18.0);
            let sres = f.interact(id(&format!("panel/brush-star/{bid}")), star);
            f.describe(
                &format!("panel/brush-star/{bid}"),
                krayumi_ui::a11y::Role::Switch,
                &format!("Favourite: {}", br::name(bid)),
            );
            if let Some(n) = f.node(id(&format!("panel/brush-star/{bid}"))) {
                n.toggled = Some(fav);
            }
            if fav || res.hovered || sres.hovered {
                let c = if fav { t.coral } else { alpha(t.ink, 0.45) };
                f.icon_stroked(STAR, star.x + 2.0, star.y + 2.0, 14.0, c, 2.0);
                if fav {
                    f.icon(STAR, star.x + 2.0, star.y + 2.0, 14.0, t.coral);
                }
            }
            if sres.clicked {
                toggle = Some(bid.clone());
            } else if res.clicked {
                pick = Some(bid.clone());
            }
            if res.context {
                menu = Some((bid.clone(), (f.pointer().x, f.pointer().y)));
            }
            if res.hovered {
                let who = br::bundled(bid).map_or("My brushes", |b| b.author);
                f.tooltip(
                    id(&format!("panel/brush/{bid}")),
                    &format!("{name} · {who}"),
                    tr,
                );
            }
        }
    };
    if content_h <= area.h + 0.5 {
        draw(
            f,
            Rect::new(area.x, area.y, area.w, content_h),
            &mut pending,
            s,
        );
    } else {
        f.column_in(area, 0.0, |f| {
            f.scroll_area("panel/brushes", area.h, content_h, |f| {
                let r = f.alloc(0.0, content_h);
                draw(f, r, &mut pending, s);
            })
        });
    }
    let (_, drawing) = preview::take_new();
    if pending || drawing {
        // (pictures come off their thread: look again soon)
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(40));
    }
    if let Some(b) = toggle {
        br::toggle_favourite(s, &b);
    }
    if let Some(b) = pick {
        br::pick(s, &b);
    }
    if let Some((b, (x, y))) = menu {
        s.panel.picker.menu_for = b;
        let sc = f.remaining();
        let at = (x.min(sc.right() - 230.0), y.min(sc.bottom() - 240.0));
        f.open(BRUSH_MENU, at.0, at.1);
        #[cfg(test)]
        {
            s.panel.picker.menu_at = at;
        }
    }
}

/// The brush menu's items for brush `bid`.
pub fn menu_items(s: &State, bid: &str) -> Vec<&'static str> {
    let mut items = vec![if br::is_favourite(s, bid) {
        "Remove from favourites"
    } else {
        "Add to favourites"
    }];
    items.push(if br::is_custom(bid) {
        "Edit…"
    } else {
        "Adjust and save as mine…"
    });
    items.push("Duplicate");
    if br::is_custom(bid) {
        items.extend(["Rename…", "-", "Delete"]);
    }
    items
}

/// The brush menu, when open.
pub fn brush_menu(f: &mut Frame, s: &mut State) {
    let bid = s.panel.picker.menu_for.clone();
    if !f.is_open(BRUSH_MENU) {
        return;
    }
    let items = menu_items(s, &bid);
    let picked = f.menu(BRUSH_MENU, |m| {
        m.head(&br::name(&bid));
        for it in &items {
            match *it {
                "-" => m.separator(),
                "Delete" => {
                    m.danger(it, "");
                }
                it => {
                    m.item(
                        it,
                        if it.ends_with("favourites") {
                            "☆"
                        } else {
                            ""
                        },
                    );
                }
            }
        }
    });
    if let Some(item) = picked {
        menu_picked(s, &bid, &item);
    }
}

/// What a brush menu item does.
pub fn menu_picked(s: &mut State, bid: &str, item: &str) {
    match item {
        "Add to favourites" | "Remove from favourites" => br::toggle_favourite(s, bid),
        "Edit…" | "Adjust and save as mine…" => {
            s.panel.picker.creator = Some(crate::shell::creator::Creator::new(Some(bid)));
        }
        "Duplicate" => {
            if let Some(c) = mine::duplicate(bid) {
                br::pick(s, &c.id);
                s.panel.picker.category = "mine".into();
                s.panel.picker.query.clear();
            }
        }
        "Rename…" => {
            s.panel.picker.renaming = Some(bid.to_string());
            s.panel.picker.draft = br::name(bid);
            s.panel.picker.focus = true;
        }
        "Delete" if s.settings.ask_to_delete => {
            s.panel.picker.confirm_delete = Some(bid.to_string());
        }
        "Delete" | "Delete for good" if mine::delete(bid) => {
            s.settings.favourite_brushes.retain(|x| x != bid);
            s.settings.recent_brushes.retain(|x| x != bid);
            s.settings.brush_sizes.remove(bid);
            if s.brush_id == bid {
                s.brush_id = br::DEFAULT_BRUSH.into();
            }
            if s.eraser_id == bid {
                s.eraser_id = br::DEFAULT_ERASER.into();
            }
            if s.smudge_id == bid {
                s.smudge_id = br::DEFAULT_BRUSH.into();
            }
        }
        _ => {}
    }
}

/// "Delete this brush?" (Settings' ask before deleting one of My brushes): Delete or Keep.
pub fn confirm_delete(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(bid) = s.panel.picker.confirm_delete.clone() else {
        s.panel.picker.confirm_was = false;
        return;
    };
    let mut open = true;
    let mut was = s.panel.picker.confirm_was;
    let mut answer = None;
    let name = br::name(&bid);
    crate::shell::kit::modal(
        f,
        "dialog/delete-brush",
        &mut open,
        &mut was,
        win,
        (440.0, 230.0),
        "Delete this brush?",
        |f| {
            let t = f.theme();
            crate::shell::kit::text(
                f,
                &format!("“{name}” goes from My brushes for good."),
                14.0,
                t.ink,
                500,
            );
            f.alloc(0.0, 12.0);
            f.row(44.0, |f| {
                f.then_right();
                if f.button("delete-brush/yes", "Delete", Kind::Primary)
                    .clicked
                {
                    answer = Some(true);
                }
                if f.button("delete-brush/no", "Keep it", Kind::Ghost).clicked {
                    answer = Some(false);
                }
            });
        },
    );
    s.panel.picker.confirm_was = was;
    if !open || answer.is_some() {
        s.panel.picker.confirm_delete = None;
        s.panel.picker.confirm_was = false;
        if answer == Some(true) {
            menu_picked(s, &bid, "Delete for good");
        }
    }
}

/// The name field of a brush being renamed; returns its bottom.
fn rename(f: &mut Frame, s: &mut State, bid: &str, r: Rect) -> f32 {
    let name = "panel/brush-rename";
    if std::mem::take(&mut s.panel.picker.focus) {
        let n = s.panel.picker.draft.len();
        f.focus(name, n);
    }
    let mut draft = std::mem::take(&mut s.panel.picker.draft);
    f.row_in(r, 0.0, |f| {
        f.text_field(name, &mut draft, "Brush name", r.w);
    });
    let done = f.typing() && f.take_key("Return", false);
    if done || !f.typing() {
        f.unfocus();
        let keep = done || !f.escaped();
        if keep && !draft.trim().is_empty() {
            mine::rename(bid, &draft);
        }
        s.panel.picker.renaming = None;
    } else {
        s.panel.picker.draft = draft;
    }
    r.bottom()
}

fn start_import(s: &mut State) {
    let exts: Vec<String> = br::import::EXTENSIONS
        .iter()
        .map(|e| format!("*.{e}"))
        .collect();
    let a = dialog::ask(Ask {
        title: "Import brushes".into(),
        save: false,
        name: None,
        filters: vec![("Brushes and pictures".into(), exts)],
    });
    s.panel.picker.note.clear();
    s.panel.picker.asked = Some(Arc::new(Mutex::new(a)));
}

/// The import's dialog answered: the file is read off the window's thread; once read, the
/// first brush is picked and My brushes shows.
/// Brush files (dropped on the window) imported as Import… imports one, off the window's
/// thread.
pub fn import_paths(s: &mut State, paths: Vec<std::path::PathBuf>) {
    let slot: Importing = Arc::new(Mutex::new(None));
    let out = slot.clone();
    std::thread::spawn(move || {
        let r = br::import::import_files(&paths);
        if let Ok(mut o) = out.lock() {
            *o = Some(r);
        }
    });
    s.panel.picker.importing = Some(slot);
}

fn poll_import(s: &mut State) {
    let answer = s
        .panel
        .picker
        .asked
        .as_ref()
        .and_then(|a| a.lock().ok().and_then(|a| a.answer()));
    if let Some(answer) = answer {
        s.panel.picker.asked = None;
        if let Some(path) = answer {
            let slot: Importing = Arc::new(Mutex::new(None));
            let out = slot.clone();
            std::thread::spawn(move || {
                let r = br::import::import_files(&[path]);
                if let Ok(mut o) = out.lock() {
                    *o = Some(r);
                }
            });
            s.panel.picker.importing = Some(slot);
        }
    }
    let done = s
        .panel
        .picker
        .importing
        .as_ref()
        .and_then(|i| i.lock().ok().and_then(|mut i| i.take()));
    if let Some((added, errors)) = done {
        s.panel.picker.importing = None;
        s.panel.picker.note = br::import::note(added.len(), &errors);
        // (each one's taper and glaze, kept in Settings)
        br::import::keep_extras(&mut s.settings, &added);
        if let Some((first, _)) = added.first() {
            // (imported brushes paint with the Brush)
            if s.tool == Tool::Eraser {
                s.tool = Tool::Brush;
            }
            br::pick(s, &first.id);
            s.panel.picker.category = "mine".into();
            s.panel.picker.query.clear();
        }
    }
}
