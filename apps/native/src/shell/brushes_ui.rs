//! The Brushes tab: the brush library as the current app's `BrushPicker.svelte` shows it.
//! A category (Favourites, Recent, My brushes, then the library's eleven) and a search over
//! every brush (name or author); a grid of the brushes, each a stroke drawn with it
//! ([`preview`]: drawn off the window's thread, kept), a star to keep it in Favourites, a
//! right-click menu (favourite, duplicate into My brushes, combine two into a dual brush, reset,
//! your own sets; mine also rename and delete); Import brushes… (`.myb`, `.abr`, `.brush`,
//! `.brushset`, `.gbr`, `.vbr`, `.kpp`, `.bundle`, a set file, a picture); then the size (¼× to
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
type Importing = Arc<Mutex<Option<br::import::Imports>>>;

/// A brush being dragged (#1127): which, where the press was, whether it has moved.
#[derive(Debug, Clone, Default)]
pub struct BrushDrag {
    pub id: String,
    pub y0: f32,
    pub moving: bool,
}

/// A brush dragged and let go over `target` (a kind of the library: a set or Favourites),
/// or onto `at` in the set open (reordering it). Whether anything changed.
pub(crate) fn drop_brush(s: &mut State, id: &str, target: Option<&str>, at: Option<usize>) -> bool {
    if let Some(k) = target {
        if k == "favourites" {
            if br::is_favourite(s, id) {
                return false;
            }
            br::toggle_favourite(s, id);
            return true;
        }
        if let Some(set) = k
            .strip_prefix("set:")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| s.settings.brush_sets.get_mut(i))
        {
            if set.brushes.iter().any(|b| b == id) {
                return false;
            }
            set.brushes.push(id.to_string());
            return true;
        }
        return false;
    }
    // reordering the set open
    let (Some(i), Some(to)) = (open_set(s), at) else {
        return false;
    };
    let set = &mut s.settings.brush_sets[i];
    let Some(from) = set.brushes.iter().position(|b| b == id) else {
        return false;
    };
    let to = to.min(set.brushes.len() - 1);
    if from == to {
        return false;
    }
    let b = set.brushes.remove(from);
    set.brushes.insert(to, b);
    true
}

/// The picker's own state.
#[derive(Debug, Clone, Default)]
pub struct Picker {
    /// "favourites", "recent", "mine" or a category's id ("": not chosen yet)
    pub category: String,
    /// the tool's brush the category was chosen for ("brush", "eraser", "smudge"): a switch
    /// to the Eraser opens on eraser brushes (#1121)
    pub slot: &'static str,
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
    /// a brush picked to combine with the next one picked (a dual brush)
    pub combining: Option<String>,
    /// a set being exported: where to (the file dialog), and the file
    export_asked: Option<(Arc<Mutex<Asked>>, Vec<u8>)>,
    /// where each tile was drawn this pass (tests aim at them)
    #[cfg(test)]
    pub hits: Vec<(String, Rect)>,
    /// where the brush menu last opened
    #[cfg(test)]
    pub menu_at: (f32, f32),
    /// a brush being dragged in the Brush library (#1127): onto a set or Favourites to keep
    /// it there, up or down a set to reorder it
    pub drag: Option<BrushDrag>,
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
        // (the Eraser's card searches erasers; the Brush's, everything else)
        let eraser = s.brush_slot() == "eraser";
        out.retain(|id| br::is_custom(id) || is_eraser_brush(id) == eraser);
        return out;
    }
    in_kind(s, &p.category)
}

/// The Eraser's own kinds, its menu's left side: every eraser, then by feel.
pub(crate) const ERASER_KINDS: [(&str, &str); 4] = [
    ("eraser:all", "All erasers"),
    ("eraser:hard", "Hard"),
    ("eraser:soft", "Soft"),
    ("eraser:textured", "Textured"),
];

/// Whether a brush is one of the erasers (the bundled "erasers" category).
pub(crate) fn is_eraser_brush(id: &str) -> bool {
    br::bundled(id).is_some_and(|b| b.category == "erasers")
}

/// An eraser's feel, by its name: hard edges, soft ones, or a texture.
pub(crate) fn eraser_feel(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["hard", "solid", "blocky", "thin", "ink"]
        .iter()
        .any(|w| n.contains(w))
    {
        "hard"
    } else if ["soft", "kneaded", "clean"].iter().any(|w| n.contains(w)) {
        "soft"
    } else {
        "textured"
    }
}

/// The brushes of one kind ("favourites", "recent", "mine", or a library category).
pub(crate) fn in_kind(s: &State, kind: &str) -> Vec<String> {
    let mut out = kind_brushes(s, kind);
    // (the Brush's lists keep no erasers: they live in the Eraser's own menu)
    // (kept lists show each tool its own: the Brush's no erasers, the Eraser's erasers;
    // your own brushes in both)
    let kept = matches!(kind, "favourites" | "recent") || kind.starts_with("set:");
    if kept {
        let eraser = s.brush_slot() == "eraser";
        out.retain(|id| br::is_custom(id) || is_eraser_brush(id) == eraser);
    }
    out
}

fn kind_brushes(s: &State, kind: &str) -> Vec<String> {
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
        br::SKETCHING => br::sketching().map(|b| b.id.to_string()).collect(),
        c if c.starts_with("set:") => set_of(s, c)
            .map(|set| {
                set.brushes
                    .iter()
                    .filter(|id| br::exists(id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        c if c.starts_with("eraser:") => {
            let feel = &c["eraser:".len()..];
            br::in_category("erasers")
                .filter(|b| feel == "all" || eraser_feel(b.name) == feel)
                .map(|b| b.id.to_string())
                .collect()
        }
        c => br::in_category(c).map(|b| b.id.to_string()).collect(),
    }
}

/// The set a category ("set:2") is, if it's one.
fn set_of<'a>(s: &'a State, kind: &str) -> Option<&'a br::sets::BrushSet> {
    let i: usize = kind.strip_prefix("set:")?.parse().ok()?;
    s.settings.brush_sets.get(i)
}

/// A set's place, if the category open is one.
pub(crate) fn open_set(s: &State) -> Option<usize> {
    let k = &s.panel.picker.category;
    k.strip_prefix("set:")?
        .parse::<usize>()
        .ok()
        .filter(|&i| i < s.settings.brush_sets.len())
}

/// A set as its menus name it.
pub(crate) fn set_label(name: &str) -> String {
    format!("◆ {name}")
}

/// The picker opens on [`first_category`] when it hasn't one yet, or when the tool's
/// brush changed slot (the Brush to the Eraser and back: #1121).
pub(crate) fn open_for_slot(s: &mut State) {
    let slot = s.brush_slot();
    if s.panel.picker.category.is_empty() || s.panel.picker.slot != slot {
        s.panel.picker.category = first_category(s);
        s.panel.picker.slot = slot;
    }
}

/// The category to open on, for the brush the tool paints with now: the Eraser's own
/// category for the Eraser (#1121); else Favourites if there are any, else the picked
/// brush's.
pub(crate) fn first_category(s: &State) -> String {
    let id = s.paint_brush();
    if br::is_custom(id) {
        // (the Erasers card lists My brushes too when there are any)
        return "mine".into();
    }
    if s.brush_slot() == "eraser" {
        // (the Eraser's own menu: every eraser first, #1121)
        return ERASER_KINDS[0].0.into();
    }
    if !in_kind(s, "favourites").is_empty() {
        return "favourites".into();
    }
    br::bundled(id)
        .map_or(br::categories()[0].0, |b| b.category)
        .to_string()
}

pub(crate) fn category_name(s: &State, c: &str) -> String {
    match c {
        "favourites" => "Favourites".into(),
        "recent" => "Recent".into(),
        "mine" => "My brushes".into(),
        br::SKETCHING => br::SKETCHING_NAME.into(),
        c if c.starts_with("eraser:") => ERASER_KINDS
            .iter()
            .find(|x| x.0 == c)
            .map_or("Erasers", |x| x.1)
            .into(),
        c if c.starts_with("set:") => set_of(s, c).map_or_else(|| "Set".into(), |x| x.name.clone()),
        c => br::categories()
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
    open_for_slot(s);
    poll_import(s);
    poll_export(s);
    let h = 36.0;
    // the category: a button opening its menu
    let cw = 118.0;
    let cr = Rect::new(body.x, body.y, cw, h);
    let searching = !s.panel.picker.query.trim().is_empty();
    let label = if searching {
        "Every category".to_string()
    } else {
        category_name(s, &s.panel.picker.category)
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
    let n = br::brushes().len();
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
        m.item(br::SKETCHING_NAME, &br::sketching().count().to_string());
        // your own sets, a new one, and what can be done to the one open
        for set in &s.settings.brush_sets {
            m.item(&set_label(&set.name), &set.brushes.len().to_string());
        }
        m.item(NEW_SET, "");
        if open_set(s).is_some() {
            m.item(RENAME_SET, "");
            m.item(EXPORT_SET, "");
            m.danger(DELETE_SET, "");
        }
        m.separator();
        for (c, name) in br::categories() {
            m.item(name, &br::in_category(c).count().to_string());
        }
    });
    if let Some(p) = picked {
        if set_action(s, &p) {
            return;
        }
        s.panel.picker.category = match p.as_str() {
            "Favourites" => "favourites".into(),
            "Recent" => "recent".into(),
            "My brushes" => "mine".into(),
            br::SKETCHING_NAME => br::SKETCHING.into(),
            name if name.starts_with("◆ ") => s
                .settings
                .brush_sets
                .iter()
                .position(|x| set_label(&x.name) == name)
                .map_or_else(|| s.panel.picker.category.clone(), |i| format!("set:{i}")),
            name => br::categories()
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
        match s.panel.picker.combining.take() {
            // (combining: the brush picked runs along the first; the first again stops)
            Some(first) if first != b => combine(s, &first, &b),
            Some(_) => s.panel.picker.note.clear(),
            None => br::pick(s, &b),
        }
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
pub fn menu_items(s: &State, bid: &str) -> Vec<String> {
    let mut items: Vec<String> = vec![
        if br::is_favourite(s, bid) {
            "Remove from favourites"
        } else {
            "Add to favourites"
        }
        .into(),
    ];
    items.push(
        if br::is_custom(bid) {
            "Edit…"
        } else {
            "Adjust and save as mine…"
        }
        .into(),
    );
    items.push("Duplicate".into());
    items.push(COMBINE.into());
    items.push(RESET.into());
    // your sets: into one it isn't in; in the set open, its place and out of it
    let open = open_set(s);
    for (i, set) in s.settings.brush_sets.iter().enumerate() {
        if Some(i) != open && !set.brushes.iter().any(|b| b == bid) {
            items.push(format!("Add to {}", set_label(&set.name)));
        }
    }
    if open.is_some() {
        items.extend([
            MOVE_EARLIER.into(),
            MOVE_LATER.into(),
            REMOVE_FROM_SET.into(),
        ]);
    }
    if br::is_custom(bid) {
        items.extend(["Rename…".into(), "-".into(), "Delete".into()]);
    }
    items
}

const COMBINE: &str = "Combine with…";
const RESET: &str = "Reset to how it came";
const MOVE_EARLIER: &str = "Move earlier in the set";
const MOVE_LATER: &str = "Move later in the set";
const REMOVE_FROM_SET: &str = "Remove from this set";
pub(crate) const NEW_SET: &str = "New set";
pub(crate) const RENAME_SET: &str = "Rename this set…";
pub(crate) const EXPORT_SET: &str = "Export this set…";
pub(crate) const DELETE_SET: &str = "Delete this set";

/// The category menu's set actions (a new set, the open one renamed, exported, deleted).
/// Whether `item` was one.
pub(crate) fn set_action(s: &mut State, item: &str) -> bool {
    match item {
        NEW_SET => {
            let set = br::sets::new_set(&s.settings.brush_sets, "My set");
            s.settings.brush_sets.push(set);
            let i = s.settings.brush_sets.len() - 1;
            s.panel.picker.category = format!("set:{i}");
            s.panel.picker.query.clear();
            s.panel.picker.note =
                "A new set: right-click a brush and pick Add to it to put the brush in.".into();
            crate::shell::tour::did(s, format!("act:{NEW_SET}"));
        }
        RENAME_SET => {
            if let Some(i) = open_set(s) {
                s.panel.picker.draft = s.settings.brush_sets[i].name.clone();
                s.panel.picker.renaming = Some(format!("set:{i}"));
                s.panel.picker.focus = true;
            }
        }
        EXPORT_SET => {
            if let Some(i) = open_set(s) {
                let set = &s.settings.brush_sets[i];
                let bytes = br::sets::export(set, &s.settings);
                let a = dialog::ask(Ask {
                    title: "Export the brush set".into(),
                    save: true,
                    name: Some(format!("{}.{}", set.name, br::sets::EXTENSION)),
                    filters: vec![(
                        "Brush sets".into(),
                        vec![format!("*.{}", br::sets::EXTENSION)],
                    )],
                });
                s.panel.picker.export_asked = Some((Arc::new(Mutex::new(a)), bytes));
            }
        }
        DELETE_SET => {
            if let Some(i) = open_set(s) {
                s.settings.brush_sets.remove(i);
                s.panel.picker.category = "mine".into();
            }
        }
        _ => return false,
    }
    true
}

/// A set exported: written where the file dialog said.
pub(crate) fn poll_export(s: &mut State) {
    let answer = s
        .panel
        .picker
        .export_asked
        .as_ref()
        .and_then(|(a, _)| a.lock().ok().and_then(|a| a.answer()));
    let Some(answer) = answer else { return };
    let Some((_, bytes)) = s.panel.picker.export_asked.take() else {
        return;
    };
    if let Some(mut path) = answer {
        if path.extension().is_none_or(|e| e != br::sets::EXTENSION) {
            path.set_extension(br::sets::EXTENSION);
        }
        s.panel.picker.note = match std::fs::write(&path, bytes) {
            Ok(()) => format!(
                "Exported the set to {}: Import… brings it in on another computer.",
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            ),
            Err(e) => format!("Couldn't export the set: {e}"),
        };
    }
}

/// Two brushes combined: a copy of `first` (in My brushes) with `second` as its dual
/// brush, picked.
pub(crate) fn combine(s: &mut State, first: &str, second: &str) {
    let Some(c) = mine::duplicate(first) else {
        return;
    };
    let mut t = br::texture(first);
    t.dual_brush = Some(br::DualBrush {
        id: second.to_string(),
        ..br::DualBrush::default()
    });
    mine::set_texture_of(&c.id, Some(t));
    let name: String = format!("{} + {}", br::name(first), br::name(second))
        .chars()
        .take(40)
        .collect();
    mine::rename(&c.id, &name);
    br::pick(s, &c.id);
    s.panel.picker.category = "mine".into();
    s.panel.picker.query.clear();
    s.panel.picker.note = format!(
        "Made “{name}”: {} along the stroke with {} (Second brush in its creator changes how).",
        br::name(first),
        br::name(second)
    );
}

/// A brush back as it came: its own size, taper and glaze let go; a library brush's texture
/// changes, one of My brushes' setting changes.
fn reset(s: &mut State, bid: &str) {
    s.settings.brush_sizes.remove(bid);
    s.settings.brush_tapers.remove(bid);
    s.settings.brush_glazes.remove(bid);
    s.settings.brush_builds.remove(bid);
    if br::is_custom(bid) {
        if let Some(mut c) = mine::get(bid) {
            c.tweaks.clear();
            mine::save(c);
        }
    } else {
        mine::set_texture_of(bid, None);
    }
    s.panel.picker.note = format!("“{}” is back as it came.", br::name(bid));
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
            match it.as_str() {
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
        COMBINE => {
            s.panel.picker.combining = Some(bid.to_string());
            s.panel.picker.note = format!(
                "Now pick the brush to run along with “{}” (pick it again to stop).",
                br::name(bid)
            );
        }
        RESET => reset(s, bid),
        MOVE_EARLIER | MOVE_LATER | REMOVE_FROM_SET => {
            if let Some(i) = open_set(s) {
                let set = &mut s.settings.brush_sets[i].brushes;
                if let Some(at) = set.iter().position(|b| b == bid) {
                    match item {
                        MOVE_EARLIER if at > 0 => set.swap(at, at - 1),
                        MOVE_LATER if at + 1 < set.len() => set.swap(at, at + 1),
                        REMOVE_FROM_SET => {
                            set.remove(at);
                        }
                        _ => {}
                    }
                }
            }
        }
        it if it.starts_with("Add to ◆ ") => {
            let label = &it["Add to ".len()..];
            if let Some(set) = s
                .settings
                .brush_sets
                .iter_mut()
                .find(|x| set_label(&x.name) == label)
                && !set.brushes.iter().any(|b| b == bid)
            {
                set.brushes.push(bid.to_string());
                s.panel.picker.note = format!("Added “{}” to {}.", br::name(bid), set.name);
            }
        }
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
pub(crate) fn rename(f: &mut Frame, s: &mut State, bid: &str, r: Rect) -> f32 {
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
            match bid
                .strip_prefix("set:")
                .and_then(|i| i.parse::<usize>().ok())
            {
                Some(i) => {
                    if let Some(set) = s.settings.brush_sets.get_mut(i) {
                        set.name = draft.trim().chars().take(40).collect();
                    }
                }
                None => {
                    mine::rename(bid, &draft);
                }
            }
        }
        s.panel.picker.renaming = None;
    } else {
        s.panel.picker.draft = draft;
    }
    r.bottom()
}

pub(crate) fn start_import(s: &mut State) {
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

pub(crate) fn poll_import(s: &mut State) {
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
    if let Some(r) = done {
        s.panel.picker.importing = None;
        s.panel.picker.note = br::import::note(r.added.len(), r.approximate, &r.errors);
        for k in &r.kinds {
            crate::shell::tour::did(s, format!("import:{k}"));
        }
        // (each one's taper and glaze, kept in Settings)
        br::import::keep_extras(&mut s.settings, &r.added);
        // the sets it brought: kept, the last one shown
        let mut shown_set = None;
        for (name, ids) in r.sets {
            let mut set = br::sets::new_set(&s.settings.brush_sets, &name);
            set.brushes = ids;
            s.panel.picker.note = format!("{} Added the set “{}”.", s.panel.picker.note, set.name)
                .trim()
                .to_string();
            s.settings.brush_sets.push(set);
            shown_set = Some(s.settings.brush_sets.len() - 1);
        }
        let first =
            r.added.first().map(|(c, _)| c.id.clone()).or_else(|| {
                shown_set.and_then(|i| s.settings.brush_sets[i].brushes.first().cloned())
            });
        if let Some(first) = first {
            // (imported brushes paint with the Brush)
            if s.tool == Tool::Eraser {
                s.tool = Tool::Brush;
            }
            br::pick(s, &first);
            s.panel.picker.category = match shown_set {
                Some(i) => format!("set:{i}"),
                None => "mine".into(),
            };
            s.panel.picker.query.clear();
        }
    }
}

#[cfg(test)]
mod set_tests {
    use super::*;

    /// S18-T20: a set made, brushes put in it, moved and taken out; two brushes combined
    /// into a dual brush; a brush reset to how it came.
    #[test]
    fn sets_combine_and_reset() {
        let home =
            crate::paths::test_root().join(format!("bsets-{:?}", std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
        let mut s = State::demo();
        assert!(set_action(&mut s, NEW_SET));
        assert_eq!(s.settings.brush_sets[0].name, "My set");
        assert_eq!(s.panel.picker.category, "set:0");
        // from another category: put two brushes in it
        s.panel.picker.category = "pencils".into();
        for b in ["deevad-2b-pencil", "deevad-4h-pencil"] {
            let items = menu_items(&s, b);
            let add = items
                .iter()
                .find(|i| i.starts_with("Add to ◆"))
                .unwrap()
                .clone();
            menu_picked(&mut s, b, &add);
        }
        s.panel.picker.category = "set:0".into();
        assert_eq!(
            in_kind(&s, "set:0"),
            ["deevad-2b-pencil", "deevad-4h-pencil"]
        );
        assert_eq!(category_name(&s, "set:0"), "My set");
        menu_picked(&mut s, "deevad-4h-pencil", MOVE_EARLIER);
        assert_eq!(
            in_kind(&s, "set:0"),
            ["deevad-4h-pencil", "deevad-2b-pencil"]
        );
        menu_picked(&mut s, "deevad-2b-pencil", REMOVE_FROM_SET);
        assert_eq!(in_kind(&s, "set:0"), ["deevad-4h-pencil"]);
        // combine: a dual brush in My brushes
        menu_picked(&mut s, "deevad-liner", COMBINE);
        assert_eq!(s.panel.picker.combining.as_deref(), Some("deevad-liner"));
        let first = s.panel.picker.combining.take().unwrap();
        combine(&mut s, &first, "studio-spatter");
        let made = s.brush_id.clone();
        assert!(br::is_custom(&made));
        assert_eq!(br::name(&made), "Liner + Paint spatter");
        assert_eq!(
            br::texture(&made).dual_brush.map(|d| d.id),
            Some("studio-spatter".to_string())
        );
        // reset: its taper, glaze and setting changes let go
        s.settings.brush_tapers.insert(made.clone(), 30.0);
        s.settings.brush_glazes.insert(made.clone());
        let mut c = mine::get(&made).unwrap();
        c.tweaks.insert("hardness".into(), 0.2.into());
        mine::save(c);
        reset(&mut s, &made);
        assert!(!s.settings.brush_tapers.contains_key(&made));
        assert!(!s.settings.brush_glazes.contains(&made));
        assert!(mine::get(&made).unwrap().tweaks.is_empty());
        // deleting the set
        s.panel.picker.category = "set:0".into();
        assert!(set_action(&mut s, DELETE_SET));
        assert!(s.settings.brush_sets.is_empty());
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}

/// #1121: picking the Eraser opens the brushes on eraser brushes, and back on the Brush
/// on its own; each tool keeps its own brush.
#[cfg(test)]
#[test]
fn the_eraser_opens_on_eraser_brushes_and_keeps_its_own() {
    let mut s = State::demo();
    s.tool = Tool::Brush;
    s.settings.favourite_brushes.clear();
    open_for_slot(&mut s);
    let brush_cat = s.panel.picker.category.clone();
    assert!(!brush_cat.starts_with("eraser"));
    s.tool = Tool::Eraser;
    open_for_slot(&mut s);
    assert_eq!(
        s.panel.picker.category, "eraser:all",
        "the Eraser shows its own menu, every eraser"
    );
    let all = in_kind(&s, "eraser:all");
    assert!(all.len() >= 10, "a list of eraser brushes");
    assert!(all.iter().all(|id| is_eraser_brush(id)));
    // every eraser has a feel, and the feels together are all of them
    let felt: usize = ERASER_KINDS[1..]
        .iter()
        .map(|(k, _)| in_kind(&s, k).len())
        .sum();
    assert_eq!(felt, all.len());
    for (k, _) in &ERASER_KINDS[1..] {
        assert!(!in_kind(&s, k).is_empty(), "{k} has erasers");
    }
    // a search in the Eraser's menu finds erasers only, the Brush's none
    s.panel.picker.query = "eraser".into();
    assert!(!shown(&s).is_empty());
    assert!(shown(&s).iter().all(|id| is_eraser_brush(id)));
    s.tool = Tool::Brush;
    assert!(shown(&s).iter().all(|id| !is_eraser_brush(id)));
    // an eraser kept in Favourites shows in the Eraser's, not the Brush's
    s.settings.favourite_brushes = vec![all[0].clone()];
    assert!(in_kind(&s, "favourites").is_empty());
    assert_ne!(
        first_category(&s),
        "favourites",
        "no empty Favourites to open on"
    );
    s.tool = Tool::Eraser;
    s.panel.picker.query.clear();
    assert_eq!(in_kind(&s, "favourites"), vec![all[0].clone()]);
    let eraser = s.eraser_id.clone();
    s.tool = Tool::Brush;
    open_for_slot(&mut s);
    assert_eq!(s.panel.picker.category, brush_cat, "back to the Brush's");
    assert_ne!(s.brush_id, eraser, "each keeps its own brush");
}

/// #1127: a brush dropped on a set keeps it there (once), on Favourites makes it one, and
/// dragged within the set open moves it.
#[cfg(test)]
#[test]
fn a_dragged_brush_goes_where_it_is_dropped() {
    let mut s = State::demo();
    s.settings.favourite_brushes.clear();
    s.settings.brush_sets = vec![br::sets::BrushSet {
        name: "Mine".into(),
        brushes: Vec::new(),
    }];
    let ids: Vec<String> = br::brushes()
        .iter()
        .take(3)
        .map(|b| b.id.to_string())
        .collect();
    for id in &ids {
        assert!(drop_brush(&mut s, id, Some("set:0"), None));
    }
    assert!(!drop_brush(&mut s, &ids[0], Some("set:0"), None), "once");
    assert_eq!(s.settings.brush_sets[0].brushes, ids);
    assert!(drop_brush(&mut s, &ids[1], Some("favourites"), None));
    assert!(br::is_favourite(&s, &ids[1]));
    // reordered in the set open: the last to the top
    s.panel.picker.category = "set:0".into();
    assert!(drop_brush(&mut s, &ids[2], None, Some(0)));
    assert_eq!(
        s.settings.brush_sets[0].brushes,
        vec![ids[2].clone(), ids[0].clone(), ids[1].clone()]
    );
}
