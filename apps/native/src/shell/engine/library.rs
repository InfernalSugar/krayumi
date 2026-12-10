//! The drawing library (S15-T08): draw once, reuse everywhere. A project keeps sets of
//! drawings (hands, eyes, a blink, a mouth chart), each set a layer's. Using one on a frame
//! puts the drawing itself on that cel, so it's linked: fixing the drawing fixes every cel
//! that shows it, in every cut and scene. "Use a copy" breaks the link (a new drawing). A
//! set's drawings swap on a frame from the window. Lip-sync's mouth charts show as sets too.
//! A set goes between projects as a pack (`.krlib`: a zip of PNGs and their labels).
//!
//! Drawings show on one layer at a time, so a set's drawings link only on its own layer;
//! used on another layer, they come as copies.

/// A library set as the app keeps it: its name, its layer (the painter's id), its drawings
/// (label, the painter's drawing id).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibSet {
    pub name: String,
    pub layer: u32,
    pub items: Vec<(String, u32)>,
}

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

/// The actions.
pub const OPEN: &str = "Drawing library…";
pub const CLOSE: &str = "Library: close";
/// the drawing on the frame shown (active layer) into a set: this, then the set's index
/// (none: a new set; a name may follow the index after a space for a new set: "new Name")
pub const ADD: &str = "Library: add ";
/// a set's drawing on the frame shown: this, then "set item" (linked), or "copy set item"
pub const USE: &str = "Library: use ";
/// a drawing out of a set: this, then "set item"
pub const REMOVE: &str = "Library: remove ";
/// a set gone (its drawings stay where they're used): this, then the set
pub const DELETE: &str = "Library: delete ";
/// a set's pack written (asks where): this, then the set; a pack read in (asks which)
pub const EXPORT: &str = "Library: export ";
pub const IMPORT: &str = "Library: import";
/// a saved rig animation written to a file (asks where): this, then its number; one read
/// in (asks which) (S23-T05 follow-up: animations go between projects)
pub const EXPORT_MOVE: &str = "Library: export animation ";
pub const IMPORT_MOVE: &str = "Library: import animation";

/// What the window shows (in [`State::library_ui`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibraryUi {
    pub open: bool,
    /// the set new drawings go in (an index into [`sets`])
    pub set: Option<usize>,
    /// a new set's name as typed
    pub name: String,
}

/// Every set the window lists: the library's, then lip-sync's mouth charts (each flagged).
pub fn sets(s: &State) -> Vec<(LibSet, bool)> {
    let mut v: Vec<(LibSet, bool)> = s.library.iter().cloned().map(|x| (x, false)).collect();
    for (layer, chart) in &s.mouths {
        let items: Vec<(String, u32)> = crate::shell::engine::lipsync::SHAPES
            .iter()
            .filter_map(|k| {
                chart
                    .get(*k)
                    .copied()
                    .filter(|d| *d != 0)
                    .map(|d| (k.to_string(), d))
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        let name = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.layer == *layer)
            .and_then(|i| s.layers.get(i))
            .map_or("a layer".to_string(), |l| l.name.clone());
        v.push((
            LibSet {
                name: format!("Mouths · {name}"),
                layer: *layer,
                items,
            },
            true,
        ));
    }
    v
}

/// The active layer's cel on the frame shown: (its index, its drawing).
fn cel_here(s: &State) -> Option<(usize, u32)> {
    let t = s.sheet.tracks.get(s.active_layer)?;
    t.spans()
        .into_iter()
        .enumerate()
        .find(|(_, (at, c))| s.frame >= *at && s.frame < at + c.hold)
        .map(|(i, (_, c))| (i, c.drawing))
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
    } else if name == CLOSE {
        s.library_ui.open = false;
    } else if name == IMPORT_MOVE {
        super::files::ask_move_import(e, s);
    } else if let Some(rest) = name.strip_prefix(EXPORT_MOVE) {
        if let Some(c) = rest.parse::<usize>().ok().and_then(|i| s.cycles.get(i)) {
            super::files::ask_move_export(e, s, c.clone());
        }
    } else if name == IMPORT {
        super::files::ask_library_import(e, s);
    } else if let Some(rest) = name.strip_prefix(ADD) {
        add(s, rest);
    } else if let Some(rest) = name.strip_prefix(USE) {
        let mut w: Vec<&str> = rest.split(' ').collect();
        let copy = w.first() == Some(&"copy");
        if copy {
            w.remove(0);
        }
        if let (Some(a), Some(b)) = (
            w.first().and_then(|x| x.parse().ok()),
            w.get(1).and_then(|x| x.parse().ok()),
        ) {
            use_item(e, s, a, b, copy);
        }
    } else if let Some(rest) = name.strip_prefix(REMOVE) {
        let w: Vec<usize> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
        if let [a, b] = w[..]
            && let Some(set) = s.library.get_mut(a)
            && b < set.items.len()
        {
            set.items.remove(b);
        }
    } else if let Some(rest) = name.strip_prefix(DELETE) {
        if let Ok(a) = rest.parse::<usize>()
            && a < s.library.len()
        {
            s.library.remove(a);
            s.library_ui.set = None;
        }
    } else if let Some(rest) = name.strip_prefix(EXPORT) {
        if let Ok(a) = rest.parse::<usize>()
            && let Some((set, _)) = sets(s).get(a)
        {
            super::files::ask_library_export(e, s, set.clone());
        }
    } else {
        return false;
    }
    true
}

/// Opens the window (the sets' drawings get their thumbnails).
pub fn open(e: &mut Engine, s: &mut State) {
    for (set, _) in sets(s) {
        for (_, d) in &set.items {
            if !s.sheet.thumbs.contains_key(d) {
                e.frames.mark_changed(*d);
            }
        }
    }
    s.library_ui.open = true;
}

/// The drawing on the frame shown into a set ("i", "new", or "new Name").
fn add(s: &mut State, rest: &str) {
    let Some((_, d)) = cel_here(s).filter(|(_, d)| *d != 0) else {
        s.project.note = "Nothing to add: this frame of the layer is empty.".into();
        return;
    };
    let Some(layer) = s.sheet.tracks.get(s.active_layer).map(|t| t.layer) else {
        return;
    };
    let at = match rest
        .trim()
        .split_once(' ')
        .map_or((rest.trim(), ""), |(a, b)| (a, b))
    {
        ("new", name) => {
            if s.library.len() >= ppstudio::LIBRARY_SETS_MAX {
                return;
            }
            let lname = s
                .layers
                .get(s.active_layer)
                .map_or(String::new(), |l| l.name.clone());
            let name = if name.trim().is_empty() {
                format!("{lname} {}", s.library.len() + 1)
            } else {
                name.trim().chars().take(200).collect()
            };
            s.library.push(LibSet {
                name,
                layer,
                items: Vec::new(),
            });
            s.library.len() - 1
        }
        (i, _) => match i.parse::<usize>() {
            Ok(i) if i < s.library.len() => i,
            _ => return,
        },
    };
    let set = &mut s.library[at];
    if set.layer != layer {
        s.project.note = format!(
            "“{}” belongs to another layer: its drawings link on that layer only.",
            set.name
        );
        return;
    }
    if set.items.iter().any(|(_, x)| *x == d) || set.items.len() >= ppstudio::LIBRARY_ITEMS_MAX {
        return;
    }
    let label = (set.items.len() + 1).to_string();
    set.items.push((label, d));
    s.library_ui.set = Some(at);
    s.project.note = format!("Added to “{}”.", set.name);
}

/// Set `set`'s drawing `item` on the frame shown, on the active layer: the drawing itself
/// (linked) on the set's own layer, else (or when `copy`) a copy.
pub fn use_item(e: &mut Engine, s: &mut State, set: usize, item: usize, copy: bool) {
    let all = sets(s);
    let Some((x, _)) = all.get(set) else { return };
    let Some(&(_, d)) = x.items.get(item) else {
        return;
    };
    let li = s.active_layer;
    let Some(layer) = s
        .sheet
        .tracks
        .get(li)
        .filter(|t| t.kind == 'C')
        .map(|t| t.layer)
    else {
        s.project.note = "Pick a cel layer on the timeline to use a library drawing.".into();
        return;
    };
    frames::catch_up(e, s);
    let linked = !copy && x.layer == layer;
    let d = if linked {
        d
    } else {
        frames::load_drawings(e, &[d]);
        e.painter.copy_drawing(d)
    };
    let f = s.frame;
    let t = &mut s.sheet.tracks[li];
    match cel_here_in(t, f) {
        Some(i) => t.cels[i].drawing = d,
        None => {
            let mut spelt = t.spell(f + 1);
            spelt[f as usize] = (d, Mark::None);
            t.unspell(&spelt);
        }
    }
    frames::sync(e, s);
    e.frames.mark_changed(d);
    s.project.note = if linked {
        format!("Linked from “{}”: changing it changes every use.", x.name)
    } else if x.layer != layer {
        format!("A copy from “{}” (it belongs to another layer).", x.name)
    } else {
        format!("A copy from “{}”.", x.name)
    };
}

fn cel_here_in(t: &frames::Track, f: u32) -> Option<usize> {
    t.spans()
        .into_iter()
        .position(|(at, c)| f >= at && f < at + c.hold)
}

// ---- packs (.krlib) ----

/// A pack's manifest: the set's name, the canvas it was drawn on, each drawing's label and
/// picture file.
#[derive(serde::Serialize, serde::Deserialize)]
struct PackJson {
    name: String,
    width: u32,
    height: u32,
    items: Vec<PackItem>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PackItem {
    label: String,
    file: String,
}

/// The most a pack's manifest, and a picture in it, may be (bytes).
const PACK_JSON_MAX: u64 = 1 << 20;
const PACK_PNG_MAX: u64 = 256 << 20;

/// A set written as a pack: a zip of `library.json` and a PNG per drawing.
pub fn write_pack(e: &mut Engine, set: &LibSet, path: &std::path::Path) -> Result<usize, String> {
    use std::io::Write;
    let ids: Vec<u32> = set.items.iter().map(|(_, d)| *d).collect();
    frames::load_drawings(e, &ids);
    let (w, h) = (e.painter.width(), e.painter.height());
    let f = std::fs::File::create(path).map_err(|x| x.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut items = Vec::new();
    for (i, (label, d)) in set.items.iter().enumerate() {
        let rgba = e.painter.drawing_rgba(*d);
        let mut png = Vec::new();
        {
            use image::ImageEncoder;
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
                .map_err(|x| x.to_string())?;
        }
        let file = format!("{i}.png");
        z.start_file(file.as_str(), opt)
            .map_err(|x| x.to_string())?;
        z.write_all(&png).map_err(|x| x.to_string())?;
        items.push(PackItem {
            label: label.clone(),
            file,
        });
    }
    let json = serde_json::to_vec_pretty(&PackJson {
        name: set.name.clone(),
        width: w,
        height: h,
        items,
    })
    .map_err(|x| x.to_string())?;
    z.start_file("library.json", opt)
        .map_err(|x| x.to_string())?;
    z.write_all(&json).map_err(|x| x.to_string())?;
    z.finish().map_err(|x| x.to_string())?;
    Ok(set.items.len())
}

/// A pack as read: its name, and each drawing's label and pixels.
pub type Pack = (String, Vec<(String, Vec<u8>)>);

/// A pack read: its name, and each drawing (label, RGBA) at this canvas's size (centred
/// if the pack's canvas was another size).
pub fn read_pack(path: &std::path::Path, w: u32, h: u32) -> Result<Pack, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|x| x.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|x| x.to_string())?;
    let mut json = Vec::new();
    z.by_name("library.json")
        .map_err(|_| "not a library pack (no library.json)".to_string())?
        .take(PACK_JSON_MAX)
        .read_to_end(&mut json)
        .map_err(|x| x.to_string())?;
    let p: PackJson = serde_json::from_slice(&json).map_err(|x| format!("library.json: {x}"))?;
    let mut out = Vec::new();
    for it in p.items.iter().take(ppstudio::LIBRARY_ITEMS_MAX) {
        let mut bytes = Vec::new();
        z.by_name(&it.file)
            .map_err(|_| format!("the pack has no {}", it.file))?
            .take(PACK_PNG_MAX)
            .read_to_end(&mut bytes)
            .map_err(|x| x.to_string())?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|x| format!("{}: {x}", it.file))?
            .to_rgba8();
        let (iw, ih) = (img.width(), img.height());
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let (ox, oy) = ((w as i64 - iw as i64) / 2, (h as i64 - ih as i64) / 2);
        for y in 0..ih as i64 {
            let ty = y + oy;
            if ty < 0 || ty >= h as i64 {
                continue;
            }
            for x in 0..iw as i64 {
                let tx = x + ox;
                if tx < 0 || tx >= w as i64 {
                    continue;
                }
                let src = img.get_pixel(x as u32, y as u32).0;
                let i = ((ty as u32 * w + tx as u32) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&src);
            }
        }
        out.push((it.label.chars().take(200).collect(), rgba));
    }
    Ok((p.name.chars().take(200).collect(), out))
}

/// A pack read in as a new set of the active layer (new drawings).
pub fn import_pack(e: &mut Engine, s: &mut State, path: &std::path::Path) -> Result<usize, String> {
    let layer = s
        .sheet
        .tracks
        .get(s.active_layer)
        .map(|t| t.layer)
        .ok_or("no layer")?;
    if s.library.len() >= ppstudio::LIBRARY_SETS_MAX {
        return Err("the library is full".into());
    }
    let (name, items) = read_pack(path, e.painter.width(), e.painter.height())?;
    let mut set = LibSet {
        name: if name.is_empty() {
            "Imported".into()
        } else {
            name
        },
        layer,
        items: Vec::new(),
    };
    for (label, rgba) in items {
        let d = e.painter.new_drawing();
        e.painter.put_drawing(d, &rgba);
        e.frames.mark_changed(d);
        set.items.push((label, d));
    }
    let n = set.items.len();
    s.library.push(set);
    s.library_ui.set = Some(s.library.len() - 1);
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;
    use std::time::Instant;

    fn setup() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(64, 48);
        e.tick(&mut s, Instant::now());
        // a cel layer active
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        (e, s)
    }

    fn act(e: &mut Engine, s: &mut State, n: &str) {
        e.apply(s, &Action::Other(n.into()));
        e.tick(s, Instant::now());
    }

    fn shown(s: &State, f: u32) -> u32 {
        let t = &s.sheet.tracks[s.active_layer];
        cel_here_in(t, f).map_or(0, |i| t.cels[i].drawing)
    }

    #[test]
    fn a_set_used_on_many_frames_is_one_drawing_fixed_once() {
        let (mut e, mut s) = setup();
        let mouth = shown(&s, 0);
        assert_ne!(mouth, 0);
        act(&mut e, &mut s, &format!("{ADD}new Mouths"));
        assert_eq!(s.library.len(), 1);
        assert_eq!(s.library[0].name, "Mouths");
        assert_eq!(s.library[0].items, vec![("1".to_string(), mouth)]);
        // used (linked) on frames all along the layer, past its end too
        let frames: Vec<u32> = (0..40).map(|k| k * 2).collect();
        for &f in &frames {
            s.frame = f;
            act(&mut e, &mut s, &format!("{USE}0 0"));
        }
        for &f in &frames {
            assert_eq!(shown(&s, f), mouth, "frame {f}");
        }
        // fixed once: every cel shows the same drawing, so every one changes
        let fixed: Vec<u8> = (0..64 * 48 * 4)
            .map(|i| if i % 4 == 3 { 255 } else { 40 })
            .collect();
        e.painter.put_drawing(mouth, &fixed);
        for &f in &frames {
            assert_eq!(e.painter.drawing_rgba(shown(&s, f)), fixed, "frame {f}");
        }
        // a copy is its own drawing
        s.frame = 3;
        act(&mut e, &mut s, &format!("{USE}copy 0 0"));
        let c = shown(&s, 3);
        assert!(c != 0 && c != mouth);
        assert_eq!(e.painter.drawing_rgba(c), fixed);
        // undo takes the use back
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(shown(&s, 3), mouth);
    }

    #[test]
    fn another_layer_gets_a_copy() {
        let (mut e, mut s) = setup();
        act(&mut e, &mut s, &format!("{ADD}new"));
        let d = s.library[0].items[0].1;
        let other = s
            .sheet
            .tracks
            .iter()
            .enumerate()
            .position(|(i, t)| i != s.active_layer && t.kind == 'C')
            .expect("another cel layer");
        s.active_layer = other;
        s.frame = 0;
        act(&mut e, &mut s, &format!("{USE}0 0"));
        let got = shown(&s, 0);
        assert!(got != 0 && got != d, "a copy, not the set's own drawing");
        // and adding from it to the first layer's set is refused
        let before = s.library[0].items.len();
        act(&mut e, &mut s, &format!("{ADD}0"));
        assert_eq!(s.library[0].items.len(), before);
    }

    #[test]
    fn mouth_charts_are_sets_too() {
        let (_e, mut s) = setup();
        let layer = s.sheet.tracks[s.active_layer].layer;
        s.mouths.insert(
            layer,
            [("A".to_string(), 5u32), ("X".to_string(), 7)].into(),
        );
        let all = sets(&s);
        let (m, mouth) = all.last().unwrap();
        assert!(*mouth);
        assert!(m.name.starts_with("Mouths · "));
        assert_eq!(m.items, vec![("A".to_string(), 5), ("X".to_string(), 7)]);
    }

    #[test]
    fn a_pack_goes_between_projects() {
        let (mut e, mut s) = setup();
        act(&mut e, &mut s, &format!("{ADD}new Hands"));
        let d = s.library[0].items[0].1;
        let px: Vec<u8> = (0..64 * 48 * 4).map(|i| (i % 251) as u8).collect();
        e.painter.put_drawing(d, &px);
        let dir = crate::paths::test_root().join("library");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("hands.krlib");
        assert_eq!(write_pack(&mut e, &s.library[0], &path), Ok(1));
        // another project, another size: the drawing comes in centred
        let mut s2 = State::demo();
        s2.sheet.demo = false;
        let mut e2 = Engine::new(80, 48);
        e2.tick(&mut s2, Instant::now());
        s2.active_layer = s2.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        assert_eq!(import_pack(&mut e2, &mut s2, &path), Ok(1));
        let set = s2.library.last().unwrap();
        assert_eq!(set.name, "Hands");
        let got = e2.painter.drawing_rgba(set.items[0].1);
        // pixel (0, 0) of the pack lands at (8, 0)
        let at = |v: &[u8], w: usize, x: usize, y: usize| {
            v[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec()
        };
        let want = at(&e.painter.drawing_rgba(d), 64, 0, 0);
        assert_eq!(at(&got, 80, 8, 0), want);
        // not a pack
        std::fs::write(dir.join("junk.krlib"), b"no").unwrap();
        assert!(read_pack(&dir.join("junk.krlib"), 80, 48).is_err());
    }
}
