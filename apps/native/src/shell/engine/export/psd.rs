//! Exporting the frame showing as a Photoshop file (`krayumi_export::psd`): its layers
//! as the document has them (names, opacity, blend, visibility, clipping, masks, groups) and
//! the flattened picture, as the current app's "Photoshop file (.psd)".
//!
//! The window copies each layer's drawing and mask (memory copies of their tiles) and lets
//! go; a thread of its own puts them in a painter of its own, and writes the file from it a
//! layer at a time.

use std::path::PathBuf;
use std::sync::mpsc;

use brush::{DrawingCopy, LayerProps, Painter};
use krayumi_export::psd::{LayerPixels, PsdItem, PsdLayer, write_psd_at};

use super::super::Engine;

/// A layer as the file's thread needs it (its id in the window's painter).
struct Copied {
    id: u32,
    props: LayerProps,
    group: u32,
    mask: Option<DrawingCopy>,
}

/// An opacity as the current app gets it from the engine (to three decimals), so the file's
/// bytes are its.
fn decimal(o: f32) -> f64 {
    (o as f64 * 1000.0).round() / 1000.0
}

/// An adjustment's kind, as the current app names it (`specName`).
fn adjust_name(spec: &str) -> &'static str {
    let v: serde_json::Value = serde_json::from_str(spec).unwrap_or_default();
    let set = |k: &str| v.get(k).is_some_and(|x| !x.is_null());
    let nonzero = |k: &str| v.get(k).and_then(|x| x.as_f64()).is_some_and(|x| x != 0.0);
    if set("map") {
        "Gradient map"
    } else if set("curves") {
        "Curves"
    } else if set("levels") {
        "Levels"
    } else if nonzero("hue") || nonzero("saturation") {
        "Hue / saturation"
    } else if nonzero("brightness") || nonzero("contrast") {
        "Brightness / contrast"
    } else {
        "Adjustment"
    }
}

/// The document's layers (no drawings) as a writer's thread needs them: each layer's
/// settings, group and mask, the groups.
pub(super) struct Layers {
    w: u32,
    h: u32,
    layers: Vec<Copied>,
    groups: Vec<brush::Group>,
    /// the project's colour space (files are tagged with it)
    space: krayumi_export::Space,
    /// the drawing's print resolution, pixels an inch (files say it)
    pub dpi: Option<f64>,
}

/// The layers copied off the window's painter; `hidden` ones (a stage left out) written
/// hidden.
pub(super) fn copy_layers(e: &Engine, hidden: &[u32]) -> Layers {
    let p = &e.painter;
    // each layer's group (the painter says it in its list)
    let groups_of: Vec<u32> = serde_json::from_str::<serde_json::Value>(&p.layers_json())
        .ok()
        .and_then(|v| v.as_array().cloned())
        .map(|a| {
            a.iter()
                .map(|l| l["group"].as_u64().unwrap_or(0) as u32)
                .collect()
        })
        .unwrap_or_default();
    let layers = p
        .layers()
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut props = l.props.clone();
            props.visible &= !hidden.contains(&l.id);
            Copied {
                id: l.id,
                props,
                group: groups_of.get(i).copied().unwrap_or(0),
                mask: p.mask_copy(l.id),
            }
        })
        .collect();
    Layers {
        w: p.width(),
        h: p.height(),
        layers,
        groups: p.groups().to_vec(),
        space: e.space(),
        dpi: None,
    }
}

/// Starts writing the frame showing to `path`; the result comes back once.
pub fn start(
    e: &Engine,
    path: PathBuf,
    dpi: Option<f64>,
) -> mpsc::Receiver<Result<PathBuf, String>> {
    let p = &e.painter;
    let mut layers = copy_layers(e, &[]);
    layers.dpi = dpi;
    let mut pairs = Vec::new();
    let mut drawings = Vec::new();
    for l in p.layers() {
        let d = p.layer_drawing(l.id);
        pairs.extend([l.id, d]);
        if let Some(c) = p.drawing_copy(d) {
            drawings.push((d, c));
        }
    }
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("export-psd".into())
        .spawn(move || {
            let mut doc = Doc::new(layers);
            for (d, c) in drawings {
                doc.put(d, c);
            }
            doc.show(&pairs);
            let r = std::fs::File::create(&path)
                .map_err(|e| e.to_string())
                .and_then(|f| doc.write_psd(std::io::BufWriter::new(f), None));
            if r.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            let _ = tx.send(r.map(|_| path));
        });
    if let Err(err) = spawned {
        let (tx, rx2) = mpsc::channel();
        let _ = tx.send(Err(err.to_string()));
        return rx2;
    }
    rx
}

/// Where a frame goes in the file: through a camera (x, y, w, h, document pixels) fitted
/// into the file's size, over white unless it's transparent.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    pub cam: [f64; 4],
    pub out: (u32, u32),
    pub transparent: bool,
}

/// The document in a painter of a writer's thread's own: its layers and groups as the
/// window's, the drawings it's been given, the ones a frame shows showing.
pub(super) struct Doc {
    p: Painter,
    /// each layer's id here, the window's, its settings and group, in order (bottom first)
    ids: Vec<u32>,
    orig: Vec<u32>,
    meta: Vec<(LayerProps, u32)>,
    groups: Vec<brush::Group>,
    w: u32,
    h: u32,
    pub space: krayumi_export::Space,
    pub dpi: Option<f64>,
}

impl Doc {
    pub fn new(src: Layers) -> Doc {
        let (w, h) = (src.w, src.h);
        let mut p = Painter::new(w, h);
        let mut ids = Vec::new();
        let mut orig = Vec::new();
        let mut meta = Vec::new();
        for (i, l) in src.layers.into_iter().enumerate() {
            let id = if i == 0 {
                p.layers()[0].id
            } else {
                p.add_layer(&l.props.name)
            };
            p.set_layer_props(id, l.props.clone(), false);
            if let Some(m) = l.mask {
                p.put_mask_copy(id, m);
            }
            ids.push(id);
            orig.push(l.id);
            meta.push((l.props, l.group));
        }
        // the groups, as the window's painter has them
        let mut made: std::collections::HashMap<u32, u32> = Default::default();
        for (i, (_, g)) in meta.iter().enumerate() {
            if *g == 0 {
                continue;
            }
            let Some(info) = src.groups.iter().find(|x| x.id == *g) else {
                continue;
            };
            match made.get(g) {
                Some(&gid) => {
                    p.move_layer_to(ids[i], i, gid);
                }
                None => {
                    let gid = p.add_group(ids[i]);
                    p.set_group(gid, &info.name, info.visible, info.opacity, false);
                    made.insert(*g, gid);
                }
            }
        }
        p.clear_history();
        Doc {
            p,
            ids,
            orig,
            meta,
            groups: src.groups,
            w,
            h,
            space: src.space,
            dpi: src.dpi,
        }
    }

    /// A drawing (by the window's id) to show.
    pub fn put(&mut self, drawing: u32, copy: DrawingCopy) {
        if drawing != 0 {
            self.p.put_drawing_copy(drawing, copy);
        }
    }

    /// A drawing no frame to come shows: its memory goes.
    pub fn forget(&mut self, drawing: u32) {
        let _ = self.p.take_drawing_copy(drawing);
    }

    /// Shows a frame: the window's (layer, drawing) pairs (a layer not named shows none).
    pub fn show(&mut self, pairs: &[u32]) {
        let mut here = Vec::with_capacity(self.ids.len() * 2);
        for (i, &o) in self.orig.iter().enumerate() {
            let d = pairs.chunks(2).find(|c| c[0] == o).map_or(0, |c| c[1]);
            here.extend([self.ids[i], d]);
        }
        self.p.show_drawings(&here);
    }

    /// The paint layers (not adjustments) with the window's ids, by index, for a file a
    /// layer: (index, id, name).
    pub fn paint_layers(&self) -> Vec<(usize, u32, String)> {
        self.meta
            .iter()
            .enumerate()
            .filter(|(_, (props, _))| props.adjust.is_none())
            .map(|(i, (props, _))| (i, self.orig[i], props.name.clone()))
            .collect()
    }

    /// Layer `i`'s settings, its group (the window's id; 0: none) and its mask's pixels (one
    /// grey byte a pixel), if it has one.
    pub fn layer_meta(&self, i: usize) -> (&LayerProps, u32, Option<Vec<u8>>) {
        let (props, g) = &self.meta[i];
        let mask = mask_of(&self.p, self.ids[i], self.w, self.h);
        (props, *g, mask)
    }

    /// The groups (the window's), and the frame showing flattened (straight RGBA).
    pub fn groups(&self) -> &[brush::Group] {
        &self.groups
    }
    pub fn composite(&self) -> Vec<u8> {
        self.p.render_frame(&[], 1, &[])
    }
    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    /// A layer's own pixels (its drawing, no mask, opacity or style), through `place`.
    pub fn layer_pixels(&self, i: usize, place: Option<Place>) -> (Vec<u8>, u32, u32) {
        let px = self.p.layer_rgba(self.ids[i]);
        self.placed(px, place, true)
    }

    fn placed(&self, px: Vec<u8>, place: Option<Place>, transparent: bool) -> (Vec<u8>, u32, u32) {
        match place {
            None => (px, self.w, self.h),
            Some(pl) => (
                super::worker::framed_frame(&px, (self.w, self.h), 1, pl.cam, pl.out, transparent),
                pl.out.0,
                pl.out.1,
            ),
        }
    }

    /// The frame showing as a Photoshop file, through `place` (None: at the document's
    /// size, as it is).
    pub fn write_psd<W: std::io::Write>(&self, out: W, place: Option<Place>) -> Result<(), String> {
        let p = &self.p;
        let (w, h) = (self.w, self.h);
        // the flattened picture: the frame as the document shows it
        let composite = p.render_frame(&[], 1, &[]);
        let (composite, fw, fh) =
            self.placed(composite, place, place.is_some_and(|pl| pl.transparent));
        // a group's layers sit next to each other: consecutive layers of one group, a folder
        let mut items: Vec<PsdItem> = Vec::new();
        let mut order: Vec<usize> = Vec::new();
        // the folders open (group id, its place in the folder it's in), outermost first
        let mut open: Vec<(u32, usize)> = Vec::new();
        for (i, (props, g)) in self.meta.iter().enumerate() {
            // (colour balance alone: written as Photoshop's own Colour Balance layer)
            let balance = props.adjust.as_ref().and_then(|_| {
                let v: serde_json::Value = serde_json::from_str(&props.adjust_spec).ok()?;
                let plain = ["hue", "saturation", "brightness", "contrast"]
                    .iter()
                    .all(|k| v.get(*k).and_then(serde_json::Value::as_f64).unwrap_or(0.0) == 0.0)
                    && ["curves", "levels", "map"]
                        .iter()
                        .all(|k| v.get(*k).is_none());
                plain.then_some(())?;
                crate::shell::engine::files::spec::balance_of(v.get("balance")?)
            });
            let layer = if let Some((b, keep)) = balance {
                PsdLayer {
                    name: props.name.clone(),
                    opacity: decimal(props.opacity),
                    blend: props.blend.as_str().into(),
                    visible: props.visible,
                    clip: props.clip,
                    info: vec![(
                        *b"blnc",
                        krayumi_export::psd::balance_block(
                            b.shadows,
                            b.midtones,
                            b.highlights,
                            keep,
                        ),
                    )],
                }
            } else if props.adjust.is_some() {
                // an adjustment isn't written as one: the flattened picture shows it, the
                // layer is kept (hidden, empty) under its name
                let name = format!(
                    "{} ({}, not editable)",
                    props.name,
                    adjust_name(&props.adjust_spec)
                );
                let units: Vec<u16> = name.encode_utf16().take(60).collect();
                PsdLayer {
                    name: String::from_utf16_lossy(&units),
                    opacity: decimal(props.opacity),
                    blend: props.blend.as_str().into(),
                    visible: false,
                    clip: props.clip,
                    info: Vec::new(),
                }
            } else {
                // (a text layer: its pixels, and its words as Photoshop's editable type)
                let mut info: Vec<([u8; 4], Vec<u8>)> = Some(&props.text)
                    .filter(|t| !t.is_empty())
                    .and_then(|t| crate::shell::engine::files::text_for_psd(t))
                    .map(|t| (*b"TySh", krayumi_export::psd_text::write_tysh(&t)))
                    .into_iter()
                    .collect();
                // (a gradient fill layer: Photoshop's own gradient fill, its pixels too)
                if let Some(b) = serde_json::from_str::<serde_json::Value>(&props.fill)
                    .ok()
                    .and_then(|v| krayumi_export::psd_gradient::write_gdfl(&v))
                {
                    info.push((*b"GdFl", b));
                }
                PsdLayer {
                    name: props.name.clone(),
                    opacity: decimal(props.opacity),
                    blend: props.blend.as_str().into(),
                    visible: props.visible,
                    clip: props.clip,
                    info,
                }
            };
            order.push(i);
            // the groups round it, outermost first (groups nest)
            let mut chain: Vec<u32> = Vec::new();
            let mut at = *g;
            while at != 0 && chain.len() < 64 && !chain.contains(&at) {
                chain.push(at);
                at = self
                    .groups
                    .iter()
                    .find(|x| x.id == at)
                    .map_or(0, |x| x.parent);
            }
            chain.reverse();
            // the folders open now that it's still in stay open; the rest close
            let keep = open
                .iter()
                .zip(&chain)
                .take_while(|(a, b)| a.0 == **b)
                .count();
            open.truncate(keep);
            for &gid in &chain[keep..] {
                let Some(gi) = self.groups.iter().find(|x| x.id == gid) else {
                    break;
                };
                let into = folder(&mut items, &open);
                into.push(PsdItem::Group {
                    name: gi.name.clone(),
                    opacity: decimal(gi.opacity),
                    visible: gi.visible,
                    blend: gi.blend.map(|b| b.as_str().to_string()),
                    children: Vec::new(),
                });
                let k = into.len() - 1;
                open.push((gid, k));
            }
            folder(&mut items, &open).push(PsdItem::Layer(layer));
        }
        let n = (fw * fh) as usize;
        let mask = |id: u32| -> Option<Vec<u8>> {
            let m = mask_of(p, id, w, h)?;
            match place {
                None => Some(m),
                Some(pl) => {
                    // (bars round another shape of cut: shown, white)
                    let grey: Vec<u8> = m.iter().flat_map(|&v| [v, v, v, 255]).collect();
                    let f = super::worker::framed_frame(&grey, (w, h), 1, pl.cam, pl.out, false);
                    Some(f.as_chunks::<4>().0.iter().map(|px| px[0]).collect())
                }
            }
        };
        let mut pixels = |k: usize| -> LayerPixels {
            let i = order[k];
            let (props, _) = &self.meta[i];
            let id = self.ids[i];
            if props.adjust.is_some() {
                return (vec![0; n * 4], mask(id));
            }
            // a style has no place in the file: drawn into the pixels (with the mask)
            if props.style.any() {
                return (self.placed(p.layer_styled_rgba(id, 0), place, true).0, None);
            }
            (self.placed(p.layer_rgba(id), place, true).0, mask(id))
        };
        // (the resolution of the pixels written: a placed, scaled frame's own)
        let dpi = self.dpi.map(|d| d * fw as f64 / self.w.max(1) as f64);
        write_psd_at(
            out,
            fw,
            fh,
            &composite,
            &items,
            &mut pixels,
            self.space,
            dpi,
        )
        .map_err(|e| e.to_string())
    }
}

/// A layer's mask at full size, one byte a pixel (None: it has none).
fn mask_of(p: &Painter, id: u32, w: u32, h: u32) -> Option<Vec<u8>> {
    let m = p.mask_thumbnail(id, w, h);
    (!m.is_empty()).then(|| m.as_chunks::<4>().0.iter().map(|px| px[0]).collect())
}
/// The folder `open` leads to (its places, outermost first): where the next item goes.
fn folder<'a>(items: &'a mut Vec<PsdItem>, open: &[(u32, usize)]) -> &'a mut Vec<PsdItem> {
    let mut at = items;
    for &(_, k) in open {
        at = match &mut at[k] {
            PsdItem::Group { children, .. } => children,
            PsdItem::Layer(_) => unreachable!("a folder's place holds a folder"),
        };
    }
    at
}
