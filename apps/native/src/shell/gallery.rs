//! The start page's gallery (S18-T29): every project in the projects folder, as pictures,
//! with its folders. Click a folder to go in (the path above goes back), a project to open
//! it. Sort by date, name or your own order (drag a project to its place). Drag a project
//! onto a folder to move it there, or out of the window to put a copy of the file in
//! another app (a file manager, the desktop). Select picks several: Duplicate, Move to…,
//! Export… (each as a picture), Delete (to the system's bin). New folder makes one.
//!
//! The files' side is `gallery_files`; this is the card and what it does.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::files::{self, listing};
use crate::shell::gallery_files::{self as gf, Listing, Sort};
use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

/// A tile's size (as Recent's).
pub const TILE: (f32, f32) = (206.0, 180.0);
const MOVE_MENU: &str = "home/gallery/move-to";
/// A folder (the design's line icons).
const FOLDER: &str = "M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5Z";
const CHECK: &str = "M6 12.5l4 4 8-9";
/// How far a press moves before it's a drag.
const DRAG_FROM: f32 = 8.0;

/// The gallery's state (in [`State::gallery`]).
#[derive(Debug, Clone, Default)]
pub struct GalleryUi {
    /// the folder shown (none: the projects folder itself)
    pub dir: Option<PathBuf>,
    pub data: Option<Listing>,
    loading: Option<listing::Pending<Listing>>,
    /// sorted as Settings says since it came
    sorted: Option<(Sort, Vec<String>)>,
    /// Select is on, and what's picked
    pub selecting: bool,
    pub picked: BTreeSet<PathBuf>,
    /// work on the files, off the window's thread: what it says when it's done
    busy: Option<listing::Pending<String>>,
    /// what the last work said
    pub note: String,
    /// Delete pressed: asking first
    pub confirm_bin: bool,
    /// a new folder's name being typed
    pub naming: Option<String>,
    /// a press on a project, and where (a drag once it moves)
    press: Option<(PathBuf, (f32, f32))>,
    pub dragging: Option<PathBuf>,
    /// files to drag out of the window (the shell starts the system's drag)
    pub drag_out: Option<Vec<PathBuf>>,
    /// the folder dialog: for the projects folder, or Export's
    asking: Option<(Asking, std::rc::Rc<crate::shell::dialog::Asked>)>,
    /// where each tile was drawn (checks)
    pub tiles: Vec<(PathBuf, Rect)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Asking {
    Root,
    Export,
}

/// The projects folder (Settings › Files), if it's set and there.
pub fn root(s: &State) -> Option<PathBuf> {
    let d = s.settings.project_folder.trim();
    (!d.is_empty() && Path::new(d).is_dir()).then(|| PathBuf::from(d))
}

/// The folder shown: [`GalleryUi::dir`] when it's inside the projects folder, else that.
pub fn here(s: &State) -> Option<PathBuf> {
    let root = root(s)?;
    Some(
        s.gallery
            .dir
            .clone()
            .filter(|d| d.starts_with(&root) && d.is_dir())
            .unwrap_or(root),
    )
}

/// Reads the folder shown again (off the thread).
pub fn reload(s: &mut State) {
    if let Some(d) = here(s) {
        s.gallery.loading = Some(listing::Pending::start(move || gf::scan(&d)));
    }
}

/// Takes what's been read and done; reads the folder when it's not been yet.
pub fn poll(s: &mut State) {
    if let Some(l) = s.gallery.loading.as_ref().and_then(|p| p.take()) {
        s.gallery.loading = None;
        s.gallery.sorted = None;
        // (what's picked and gone: not picked)
        s.gallery
            .picked
            .retain(|p| l.projects.iter().any(|x| x.path == *p));
        s.gallery.data = Some(l);
    }
    if let Some(note) = s.gallery.busy.as_ref().and_then(|p| p.take()) {
        s.gallery.busy = None;
        s.gallery.note = note;
        reload(s);
        s.home.reload();
    }
    let want = here(s);
    let shown = s.gallery.data.as_ref().map(|d| d.dir.clone());
    if want.is_some() && want != shown && s.gallery.loading.is_none() {
        reload(s);
    }
    if want.is_none() {
        s.gallery.data = None;
    }
    // the folder dialog answered
    if let Some((what, a)) = &s.gallery.asking
        && let Some(ans) = a.answer()
    {
        let what = *what;
        s.gallery.asking = None;
        if let Some(dir) = ans {
            match what {
                Asking::Root => {
                    s.settings.project_folder = dir.to_string_lossy().into_owned();
                    s.gallery.dir = None;
                    reload(s);
                }
                Asking::Export => {
                    let paths: Vec<PathBuf> = s.gallery.picked.iter().cloned().collect();
                    work(s, move || export(&paths, &dir));
                }
            }
        }
    }
    // sorted as Settings says
    let sort = Sort::of(&s.settings.gallery_sort);
    let own = own_order(s);
    if let Some(d) = &mut s.gallery.data
        && s.gallery.sorted.as_ref() != Some(&(sort, own.clone()))
    {
        gf::sort(d, sort, &own);
        s.gallery.sorted = Some((sort, own));
    }
}

/// The folder shown's own order (file names), as Settings keeps it.
fn own_order(s: &State) -> Vec<String> {
    here(s)
        .and_then(|d| {
            s.settings
                .gallery_order
                .get(d.to_string_lossy().as_ref())
                .cloned()
        })
        .unwrap_or_default()
}

/// Waits for what's being read and done (checks, screenshots).
pub fn wait(s: &mut State) {
    for _ in 0..4 {
        if let Some(b) = s.gallery.busy.take() {
            s.gallery.note = b.wait();
            reload(s);
        }
        if let Some(l) = s.gallery.loading.take() {
            let d = l.wait();
            s.gallery
                .picked
                .retain(|p| d.projects.iter().any(|x| x.path == *p));
            s.gallery.data = Some(d);
            s.gallery.sorted = None;
        }
        poll(s);
        if s.gallery.busy.is_none() && s.gallery.loading.is_none() {
            break;
        }
    }
}

/// Work on the files, off the window's thread; it says what it did when it's done.
fn work(s: &mut State, job: impl FnOnce() -> String + Send + 'static) {
    s.gallery.note = "Working…".into();
    s.gallery.busy = Some(listing::Pending::start(job));
}

/// Each project as a PNG in `out` (its picture as it opens: the frame it was on).
pub fn export(paths: &[PathBuf], out: &Path) -> String {
    let mut ok = 0;
    for p in paths {
        if export_one(p, out).is_ok() {
            ok += 1;
        }
    }
    gf::said("Exported", ok, paths.len() - ok)
}

/// One project's picture, as a PNG in `out`.
pub fn export_one(p: &Path, out: &Path) -> Result<PathBuf, String> {
    use crate::shell::engine::Engine;
    let mut s = State::blank(crate::settings::Settings::default());
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    if !files::open_aside(&mut e, &mut s, p) {
        return Err(format!("{} couldn't be opened", p.display()));
    }
    for _ in 0..3 {
        e.tick(&mut s, std::time::Instant::now());
    }
    let (w, h) = (s.view.doc_w, s.view.doc_h);
    let to = gf::free_name(out, &listing::stem(p), "png");
    let f = std::fs::File::create(&to).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(e.painter.rgba()))
        .map_err(|e| e.to_string())?;
    Ok(to)
}

/// The card's height for `w` wide (padding `pad`), as [`card`] lays it out.
pub fn height(f: &mut Frame, s: &State, w: f32, pad: f32) -> f32 {
    let _ = f;
    let head = 36.0 + 16.0;
    let mut h = pad * 2.0 + head;
    if s.gallery.selecting || s.gallery.naming.is_some() {
        h += 56.0;
    }
    if !s.gallery.note.is_empty() {
        h += 26.0;
    }
    let n = s
        .gallery
        .data
        .as_ref()
        .map_or(0, |d| d.folders.len() + d.projects.len());
    if root(s).is_none() || n == 0 {
        return h + 64.0;
    }
    let cols = per_row(w - 2.0 * pad);
    h + n.div_ceil(cols) as f32 * (TILE.1 + 12.0) - 12.0
}

/// Tiles a row in `inner`.
fn per_row(inner: f32) -> usize {
    (((inner + 12.0) / (TILE.0 + 12.0)).floor() as usize).max(1)
}

/// The card's content in `r` (inside its padding); `view`: the part of the page in view.
pub fn card(f: &mut Frame, r: Rect, s: &mut State, view: Rect) {
    let t = f.theme();
    s.gallery.tiles.clear();
    let inside = view.contains(f.pointer().x, f.pointer().y);
    // the heading: the folder's path (each part takes you back there)
    let Some(root) = root(s) else {
        heading(f, r, "Your projects");
        kit::put_line(
            f,
            "Choose the folder your projects are kept in, and they all show here, with their folders.",
            r.x,
            r.y + 52.0,
            14.0,
            subtle(),
            500,
            Some(r.w),
        );
        let text = "Choose a folder…";
        let w = kit::pill_width(f, text);
        if kit::pill(
            f,
            "home/gallery/choose",
            Rect::new(r.x, r.y + 80.0, w, 40.0),
            text,
            Kind::Primary,
            s.gallery.asking.is_none(),
        ) {
            s.gallery.asking = Some((
                Asking::Root,
                std::rc::Rc::new(crate::shell::dialog::ask_folder("Your projects folder")),
            ));
        }
        return;
    };
    let dir = here(s).unwrap_or_else(|| root.clone());
    let mut x = r.x;
    let mut crumbs: Vec<(PathBuf, String)> = vec![(root.clone(), "Your projects".into())];
    if let Ok(rest) = dir.strip_prefix(&root) {
        let mut at = root.clone();
        for c in rest.components() {
            at = at.join(c);
            crumbs.push((at.clone(), c.as_os_str().to_string_lossy().into_owned()));
        }
    }
    let n = crumbs.len();
    for (i, (p, name)) in crumbs.iter().enumerate() {
        let last = i + 1 == n;
        let style = Style::display(
            if last { 24.0 } else { 18.0 },
            if last { t.ink } else { subtle() },
        )
        .weight(800);
        let l = f.lay_out(name, &style, None);
        let cr = Rect::new(x, r.y + (36.0 - l.height) / 2.0, l.width, l.height);
        if !last {
            let res = f.interact(id(&format!("home/gallery/crumb/{i}")), cr);
            if res.hovered {
                f.put(Quad::rect(cr.x, cr.bottom(), cr.w, 2.0, subtle()));
            }
            if res.clicked {
                s.gallery.dir = Some(p.clone());
                s.gallery.picked.clear();
            }
        }
        f.put_text(&l, cr.x, cr.y);
        x += l.width + 8.0;
        if !last {
            let sep = f.lay_out("›", &Style::display(18.0, subtle()).weight(800), None);
            f.put_text(&sep, x, r.y + (36.0 - sep.height) / 2.0);
            x += sep.width + 8.0;
        }
    }
    // the tools on the heading's right: Select, New folder, the sort
    let mut rx = r.right();
    let mut pill = |f: &mut Frame, name: &str, text: &str, kind: Kind| -> bool {
        let w = kit::pill_width(f, text);
        rx -= w;
        let hit = kit::pill(
            f,
            &format!("home/gallery/{name}"),
            Rect::new(rx, r.y - 2.0, w, 40.0),
            text,
            kind,
            true,
        );
        rx -= 8.0;
        hit
    };
    let selecting = s.gallery.selecting;
    if pill(
        f,
        "select",
        if selecting { "Done" } else { "Select" },
        if selecting {
            Kind::Primary
        } else {
            Kind::Secondary
        },
    ) {
        s.gallery.selecting = !selecting;
        s.gallery.picked.clear();
        s.gallery.confirm_bin = false;
    }
    if pill(f, "new-folder", "New folder", Kind::Ghost) {
        s.gallery.naming = Some(String::new());
    }
    let sort = Sort::of(&s.settings.gallery_sort);
    if pill(f, "sort", &format!("Sort: {}", sort.name()), Kind::Ghost) {
        s.settings.gallery_sort = sort.next().key().into();
    }
    let mut y = r.y + 36.0 + 16.0;
    // a new folder's name; or, selecting, what can be done to what's picked
    if let Some(mut name) = s.gallery.naming.take() {
        let row = Rect::new(r.x, y, r.w, 44.0);
        let fw = 300.0f32.min(row.w - 220.0);
        f.row_in(Rect::new(row.x, row.y, fw, 44.0), 0.0, |f| {
            f.text_field("home/gallery/folder-name", &mut name, "New folder", fw);
        });
        let mut bx = row.x + fw + 8.0;
        let mut keep = true;
        for (key, text, kind) in [
            ("make", "Make it", Kind::Primary),
            ("cancel", "Cancel", Kind::Ghost),
        ] {
            let w = kit::pill_width(f, text);
            if kit::pill(
                f,
                &format!("home/gallery/folder-{key}"),
                Rect::new(bx, row.y, w, 44.0),
                text,
                kind,
                true,
            ) {
                keep = false;
                if key == "make" {
                    match gf::new_folder(&dir, &name) {
                        Ok(p) => {
                            s.gallery.note = format!(
                                "Made the folder {}.",
                                p.file_name().unwrap_or_default().to_string_lossy()
                            );
                            crate::shell::tour::did(s, "gallery:new-folder");
                        }
                        Err(e) => s.gallery.note = format!("The folder couldn't be made: {e}"),
                    }
                    reload(s);
                }
            }
            bx += w + 8.0;
        }
        if keep {
            s.gallery.naming = Some(name);
        }
        y += 56.0;
    } else if selecting {
        bar(f, Rect::new(r.x, y, r.w, 44.0), s, &root);
        y += 56.0;
    }
    if !s.gallery.note.is_empty() {
        kit::put_line(f, &s.gallery.note, r.x, y, 13.0, subtle(), 600, Some(r.w));
        y += 26.0;
    }
    move_menu(f, s, &root);
    let Some(data) = s.gallery.data.clone() else {
        kit::put_line(f, "…", r.x, y, 14.0, subtle(), 500, None);
        return;
    };
    if data.folders.is_empty() && data.projects.is_empty() {
        kit::put_line(
            f,
            "No projects here yet: the ones you save in this folder show here.",
            r.x,
            y,
            14.0,
            subtle(),
            500,
            Some(r.w),
        );
        return;
    }
    let cols = per_row(r.w);
    let tw = (r.w - (cols - 1) as f32 * 12.0) / cols as f32;
    let at = |i: usize| {
        Rect::new(
            r.x + (i % cols) as f32 * (tw + 12.0),
            y + (i / cols) as f32 * (TILE.1 + 12.0),
            tw,
            TILE.1,
        )
    };
    let p = f.pointer();
    let dragging = s.gallery.dragging.clone();
    let mut drop_on: Option<Drop> = None;
    let now = std::time::SystemTime::now();
    // the folders
    for (i, fo) in data.folders.iter().enumerate() {
        let tr = at(i);
        s.gallery.tiles.push((fo.path.clone(), tr));
        let res = f.interact(id(&format!("home/gallery/folder/{}", fo.name)), tr);
        let target = dragging.is_some() && tr.contains(p.x, p.y);
        tile_back(f, tr, res.hovered && inside, target);
        let well = Rect::new(tr.x + 10.0, tr.y + 10.0, tr.w - 20.0, 116.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, kit::well()).radius(14.0));
        if fo.cover.is_some() {
            kit::thumb(
                f,
                &format!("home/gallery/cover/{}", fo.path.display()),
                Rect::new(well.x + 40.0, well.y + 22.0, well.w - 80.0, well.h - 30.0),
                fo.cover.as_ref(),
                8.0,
            );
        }
        f.icon(FOLDER, well.x + 10.0, well.y + 8.0, 26.0, t.ink);
        kit::put_line(
            f,
            &fo.name,
            tr.x + 14.0,
            well.bottom() + 10.0,
            14.0,
            t.ink,
            700,
            Some(tr.w - 28.0),
        );
        let d = match fo.projects {
            1 => "1 project".to_string(),
            n => format!("{n} projects"),
        };
        kit::put_line(
            f,
            &d,
            tr.x + 14.0,
            well.bottom() + 32.0,
            12.0,
            subtle(),
            500,
            None,
        );
        if target {
            drop_on = Some(Drop::Folder(fo.path.clone()));
        }
        if res.clicked && inside && dragging.is_none() {
            s.gallery.dir = Some(fo.path.clone());
            s.gallery.picked.clear();
        }
    }
    // the projects
    let sort = Sort::of(&s.settings.gallery_sort);
    let k0 = data.folders.len();
    for (j, item) in data.projects.iter().enumerate() {
        let tr = at(k0 + j);
        s.gallery.tiles.push((item.path.clone(), tr));
        let res = f.interact(id(&format!("home/gallery/p/{}", item.path.display())), tr);
        let picked = s.gallery.picked.contains(&item.path);
        let me = dragging.as_ref() == Some(&item.path);
        let target = dragging.is_some() && !me && sort == Sort::Own && tr.contains(p.x, p.y);
        tile_back(f, tr, res.hovered && inside && !me, false);
        if picked {
            f.put(
                Quad::rect(tr.x, tr.y, tr.w, tr.h, [0.0; 4])
                    .radius(20.0)
                    .border(3.0, t.coral),
            );
        }
        if target {
            // (dropped here: it goes before this one)
            f.put(Quad::rect(tr.x - 8.0, tr.y + 10.0, 4.0, tr.h - 20.0, t.coral).radius(2.0));
            drop_on = Some(Drop::Before(item.path.clone()));
        }
        let well = Rect::new(tr.x + 10.0, tr.y + 10.0, tr.w - 20.0, 116.0);
        kit::thumb(
            f,
            &format!("home/gallery/{}", item.path.display()),
            well,
            item.thumb.as_ref(),
            14.0,
        );
        if me {
            f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.card, 0.6)).radius(14.0));
        }
        kit::put_line(
            f,
            &item.name,
            tr.x + 14.0,
            well.bottom() + 10.0,
            14.0,
            t.ink,
            700,
            Some(tr.w - 28.0),
        );
        let d = [
            item.size.map(|(w, h)| format!("{w} × {h}")),
            item.modified.map(|m| listing::ago(m, now)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        kit::put_line(
            f,
            &d,
            tr.x + 14.0,
            well.bottom() + 32.0,
            12.0,
            subtle(),
            500,
            Some(tr.w - 28.0),
        );
        if selecting {
            // the pick mark
            let c = Rect::new(tr.right() - 40.0, tr.y + 16.0, 26.0, 26.0);
            f.put(
                Quad::rect(c.x, c.y, c.w, c.h, if picked { t.coral } else { t.card })
                    .radius(13.0)
                    .border(2.0, if picked { t.coral } else { t.line }),
            );
            if picked {
                f.icon(CHECK, c.x + 4.0, c.y + 4.0, 18.0, t.on_coral);
            }
        }
        // a press: a click opens (selecting: picks), a drag moves it
        if res.held && p.pressed && inside && s.gallery.press.is_none() {
            s.gallery.press = Some((item.path.clone(), (p.x, p.y)));
        }
        if res.clicked && inside && dragging.is_none() {
            if selecting {
                if !s.gallery.picked.remove(&item.path) {
                    s.gallery.picked.insert(item.path.clone());
                }
            } else {
                s.actions.push(Action::File(format!(
                    "{}{}",
                    files::OPEN_RECENT,
                    item.path.to_string_lossy()
                )));
            }
        }
    }
    drag(f, s, &dir, &data, drop_on);
}

/// Where a dragged project would go if let go now.
#[derive(Debug, Clone, PartialEq)]
enum Drop {
    Folder(PathBuf),
    Before(PathBuf),
}

/// The drag of a project: past [`DRAG_FROM`] it's dragging (its picture follows the
/// pointer); let go on a folder it moves there, on a project (your order) it goes before
/// it; taken out of the window, the system drags the file (to another app).
fn drag(f: &mut Frame, s: &mut State, dir: &Path, data: &Listing, drop_on: Option<Drop>) {
    let t = f.theme();
    let p = f.pointer();
    let win = f.window();
    let Some((path, from)) = s.gallery.press.clone() else {
        return;
    };
    if !p.down && !p.released {
        s.gallery.press = None;
        s.gallery.dragging = None;
        return;
    }
    if s.gallery.dragging.is_none() && (p.x - from.0).hypot(p.y - from.1) >= DRAG_FROM {
        s.gallery.dragging = Some(path.clone());
    }
    if s.gallery.dragging.is_none() {
        if !p.down {
            s.gallery.press = None;
        }
        return;
    }
    // (what's dragged: the picked ones, when it's one of them)
    let paths: Vec<PathBuf> = if s.gallery.picked.contains(&path) {
        s.gallery.picked.iter().cloned().collect()
    } else {
        vec![path.clone()]
    };
    if p.down {
        // out of the window: the system's drag takes over
        let edge = 3.0;
        if p.x <= win.x + edge
            || p.y <= win.y + edge
            || p.x >= win.right() - edge
            || p.y >= win.bottom() - edge
            || !p.inside
        {
            s.gallery.drag_out = Some(paths);
            s.gallery.press = None;
            s.gallery.dragging = None;
            crate::shell::tour::did(s, "gallery:drag-out");
            return;
        }
        // its picture under the pointer
        let item = data.projects.iter().find(|x| x.path == path);
        f.overlay(|f| {
            let r = Rect::new(p.x - 60.0, p.y - 44.0, 120.0, 88.0);
            f.put(
                Quad::rect(r.x, r.y + 4.0, r.w, r.h, t.shadow(0.16))
                    .radius(14.0)
                    .shadow(12.0),
            );
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, t.card)
                    .radius(14.0)
                    .border(2.0, t.coral),
            );
            kit::thumb(
                f,
                &format!("home/gallery/drag/{}", path.display()),
                r.inset(6.0),
                item.and_then(|i| i.thumb.as_ref()),
                10.0,
            );
            if paths.len() > 1 {
                let l = f.lay_out(
                    &paths.len().to_string(),
                    &Style::body(12.0, t.on_coral).weight(800),
                    None,
                );
                let b = Rect::new(r.right() - 14.0, r.y - 10.0, l.width + 14.0, 24.0);
                f.put(Quad::rect(b.x, b.y, b.w, b.h, t.coral).radius(12.0));
                f.put_text(&l, b.x + 7.0, b.y + (24.0 - l.height) / 2.0);
            }
        });
        f.again_at(std::time::Instant::now());
        return;
    }
    // let go
    s.gallery.press = None;
    s.gallery.dragging = None;
    match drop_on {
        Some(Drop::Folder(to)) => {
            let n = paths.len();
            crate::shell::tour::did(s, "gallery:moved");
            work(s, move || {
                let ok = paths
                    .iter()
                    .filter(|p| gf::move_into(p, &to).is_ok())
                    .count();
                gf::said("Moved", ok, n - ok)
            });
        }
        Some(Drop::Before(before)) => {
            let shown: Vec<PathBuf> = data.projects.iter().map(|x| x.path.clone()).collect();
            let order = gf::reorder(&shown, &path, Some(&before));
            s.settings
                .gallery_order
                .insert(dir.to_string_lossy().into_owned(), order);
            crate::shell::tour::did(s, "gallery:reordered");
        }
        None => {}
    }
}

/// A tile's card: lighter under the pointer; ringed as where a drag would go.
fn tile_back(f: &mut Frame, tr: Rect, hot: bool, target: bool) {
    let t = f.theme();
    let bg = if hot || target {
        crate::shell::header::mix(t.card, t.ink, 0.04)
    } else {
        t.card
    };
    f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, bg).radius(20.0).border(
        if target { 3.0 } else { 1.0 },
        if target { t.coral } else { t.line },
    ));
}

fn heading(f: &mut Frame, r: Rect, text: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(24.0, t.ink).weight(800), None);
    f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
}

/// Selecting: how many are picked, and what can be done to them.
fn bar(f: &mut Frame, r: Rect, s: &mut State, root: &Path) {
    let t = f.theme();
    let n = s.gallery.picked.len();
    let all = s.gallery.data.as_ref().map_or(0, |d| d.projects.len());
    let busy = s.gallery.busy.is_some();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(22.0));
    let label = match n {
        0 => "Click projects to pick them".to_string(),
        1 => "1 picked".to_string(),
        n => format!("{n} picked"),
    };
    let l = f.lay_out(&label, &Style::body(14.0, t.ink).weight(700), None);
    f.put_text(&l, r.x + 18.0, r.y + (r.h - l.height) / 2.0);
    let x = std::cell::Cell::new(r.x + 18.0 + l.width + 16.0);
    let pill = |f: &mut Frame, name: &str, text: &str, kind: Kind, on: bool| -> bool {
        let w = kit::pill_width(f, text);
        let hit = kit::pill(
            f,
            &format!("home/gallery/{name}"),
            Rect::new(x.get(), r.y + 4.0, w, 36.0),
            text,
            kind,
            on,
        );
        x.set(x.get() + w + 6.0);
        hit
    };
    let some = n > 0 && !busy;
    if s.gallery.confirm_bin {
        let things = if n == 1 { "it" } else { "them" };
        let ask = format!("Move {things} to the bin? You can put {things} back from there.");
        let l = f.lay_out(&ask, &Style::body(13.0, t.coral).weight(700), None);
        f.put_text(&l, x.get(), r.y + (r.h - l.height) / 2.0);
        x.set(x.get() + l.width + 12.0);
        if pill(f, "bin-yes", "Move to the bin", Kind::Primary, some) {
            s.gallery.confirm_bin = false;
            let paths: Vec<PathBuf> = s.gallery.picked.iter().cloned().collect();
            let n = paths.len();
            s.gallery.picked.clear();
            crate::shell::tour::did(s, "gallery:binned");
            work(s, move || {
                let ok = paths.iter().filter(|p| gf::to_bin(p).is_ok()).count();
                gf::said("Moved to the bin:", ok, n - ok)
            });
        }
        if pill(f, "bin-no", "Cancel", Kind::Ghost, true) {
            s.gallery.confirm_bin = false;
        }
        return;
    }
    if pill(
        f,
        "all",
        if n == all && all > 0 { "None" } else { "All" },
        Kind::Ghost,
        all > 0,
    ) {
        if n == all {
            s.gallery.picked.clear();
        } else if let Some(d) = &s.gallery.data {
            s.gallery.picked = d.projects.iter().map(|p| p.path.clone()).collect();
        }
    }
    if pill(f, "duplicate", "Duplicate", Kind::Secondary, some) {
        let paths: Vec<PathBuf> = s.gallery.picked.iter().cloned().collect();
        let n = paths.len();
        crate::shell::tour::did(s, "gallery:duplicated");
        work(s, move || {
            let ok = paths.iter().filter(|p| gf::duplicate(p).is_ok()).count();
            gf::said("Duplicated", ok, n - ok)
        });
    }
    let mx = x.get();
    if pill(f, "move", "Move to…", Kind::Secondary, some) {
        let _ = root;
        f.open(MOVE_MENU, mx, r.bottom() + 4.0);
    }
    if pill(
        f,
        "export",
        "Export…",
        Kind::Secondary,
        some && s.gallery.asking.is_none(),
    ) {
        s.gallery.asking = Some((
            Asking::Export,
            std::rc::Rc::new(crate::shell::dialog::ask_folder("Export the pictures to…")),
        ));
    }
    if pill(f, "delete", "Delete", Kind::Ghost, some) {
        s.gallery.confirm_bin = true;
    }
}

/// Move to…'s menu: every folder in the projects folder.
fn move_menu(f: &mut Frame, s: &mut State, root: &Path) {
    if !f.is_open(MOVE_MENU) {
        return;
    }
    let all = gf::folders_under(root);
    let here = here(s);
    let picked = f.menu(MOVE_MENU, |m| {
        for (p, label) in &all {
            if Some(p) != here.as_ref() {
                m.item(label, "");
            }
        }
    });
    if let Some(label) = picked
        && let Some((to, _)) = all.iter().find(|(_, l)| *l == label)
    {
        let to = to.clone();
        let paths: Vec<PathBuf> = s.gallery.picked.iter().cloned().collect();
        let n = paths.len();
        s.gallery.picked.clear();
        crate::shell::tour::did(s, "gallery:moved");
        work(s, move || {
            let ok = paths
                .iter()
                .filter(|p| gf::move_into(p, &to).is_ok())
                .count();
            gf::said("Moved", ok, n - ok)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projects_picture_is_exported_from_its_file() {
        let out =
            std::env::temp_dir().join(format!("krayumi-gallery-export-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        // a project as the app saves it
        let src = out.join("Red.ppstudio");
        let mut s = State::demo();
        let mut e = crate::shell::engine::Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, std::time::Instant::now());
        assert!(files::save_to(&mut e, &mut s, &src), "saved");
        let size = (s.view.doc_w, s.view.doc_h);
        // (a file with no layers: not opened, said)
        let bare = out.join("Bare.ppstudio");
        ppstudio::Project::new("test", "2026-12-07T00:00:00Z", 64, 48, 12)
            .save(&bare)
            .unwrap();
        assert!(export_one(&bare, &out).is_err());
        let p = export_one(&src, &out).expect("exported");
        let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&p).unwrap()));
        let r = d.read_info().unwrap();
        assert_eq!(
            (r.info().width, r.info().height),
            size,
            "the project's size"
        );
        assert_eq!(p, out.join("Red.png"));
        let _ = std::fs::remove_dir_all(&out);
    }
}
