//! Brushes from other apps into My brushes, as the current app brings them in
//! (`brush-import.ts`, `my-brush-import.ts`):
//!
//! - `.myb`: the engine runs these as they are;
//! - `.abr` (versions 1, 2 and 6–10): their sampled tips become picture tips on a plain round
//!   brush (the format's other settings have no match here and are left out);
//! - `.brush` / `.brushset` (zip files): each brush's Shape and Grain pictures become a
//!   picture tip and a grain, and its settings (`Brush.archive`: size, spacing, StreamLine,
//!   pressure and speed, taper, glaze, grain, wet mix, colour dynamics) come with it
//!   ([`super::procreate`]);
//! - `.sut` / `.sutg`: Clip Studio's brushes (size, opacity, spacing, hardness, angle and
//!   the tip picture; a group's brushes also become a brush set named after it);
//! - a PNG, JPEG or WebP: the ibisPaint brushes in its QR codes (size, opacity, pressure; a
//!   round tip), or else a picture tip (dark, opaque pixels paint).
//!
//! Run off the window's thread: a file can be big.

use super::Texture;
use super::mine::{self, Custom, NEW_BRUSH_BASE};

pub use krayumi_brush_import::import::{
    Grey, Imported, MAX_TIP, grey_of, parse_abr, parse_myb, parse_zip_brushes, shrink,
};

/// What an imported brush keeps beside its file: its taper (screen px) and whether it
/// glazes, Settings' own (`brush_tapers`, `brush_glazes`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extras {
    pub taper: f32,
    pub glaze: bool,
}

/// The files Import brushes… offers.
pub const EXTENSIONS: [&str; 15] = [
    "myb",
    "abr",
    "brush",
    "brushset",
    "gbr",
    "vbr",
    "kpp",
    "bundle",
    "sut",
    "sutg",
    super::sets::EXTENSION,
    "png",
    "jpg",
    "jpeg",
    "webp",
];

/// What an import brought: the brushes added to My brushes (with their tapers and glazes),
/// a line for each file that failed, and the brush sets it brought (name, brushes in order).
#[derive(Debug, Default)]
pub struct Imports {
    pub added: Vec<(Custom, Extras)>,
    pub errors: Vec<String>,
    pub sets: Vec<(String, Vec<String>)>,
    /// how many came in with a round tip in place of pictures they couldn't bring
    pub approximate: usize,
    /// the kinds of brush brought, for practice's checks: "sut" (Clip Studio's) and
    /// "ibispaint" (a picture's QR codes)
    pub kinds: Vec<&'static str>,
}

/// The most brushes taken from one file (the current app's).
const MAX_PER_FILE: usize = 40;

/// Any supported brush file (its name and bytes) → the brushes in it (at most 40).
pub fn read_file(file_name: &str, bytes: &[u8]) -> Result<Vec<Imported>, String> {
    krayumi_brush_import::import::read_file(file_name, bytes, MAX_PER_FILE)
}

/// Keeps imported brushes as My brushes, with their pictures (the current app's
/// `keepImported`). Returns them.
pub fn keep(list: Vec<Imported>) -> Vec<(Custom, Extras)> {
    list.into_iter()
        .map(|b| {
            let file = b.settings.clone().unwrap_or_default();
            let tip = b
                .tip
                .and_then(|g| mine::save_picture(&b.name, "tip", g.w, g.h, g.px));
            let grain = b
                .grain
                .and_then(|g| mine::save_picture(&b.name, "grain", g.w, g.h, g.px));
            let mut tweaks = serde_json::Map::new();
            // a picture tip stamps its own edges: a hard dab keeps them crisp
            if b.myb.is_none() {
                tweaks.insert("hardness".into(), 1.into());
            }
            // the file's own settings (a .brush's)
            tweaks.extend(file.tweaks.clone());
            let kept = mine::save(Custom {
                id: String::new(),
                name: b.name,
                base: NEW_BRUSH_BASE.into(),
                tweaks,
                source: b.myb,
            });
            if tip.is_some() || grain.is_some() {
                let d = Texture::default();
                mine::set_texture_of(
                    &kept.id,
                    Some(Texture {
                        grain_strength: match (&grain, file.grain_strength) {
                            (Some(_), Some(k)) => k,
                            (Some(_), None) => 0.8,
                            _ => d.grain_strength,
                        },
                        grain_scale: file.grain_scale.unwrap_or(d.grain_scale),
                        grain_motion: if grain.is_some() {
                            file.grain_motion
                        } else {
                            d.grain_motion
                        },
                        tip,
                        grain,
                        ..d
                    }),
                );
            }
            (
                kept,
                Extras {
                    taper: file.taper,
                    glaze: file.glaze,
                },
            )
        })
        .collect()
}

/// An import's brushes kept beside their files in Settings: their tapers and glazes.
pub fn keep_extras(s: &mut crate::settings::Settings, added: &[(Custom, Extras)]) {
    for (c, x) in added {
        if x.taper > 0.0 {
            s.brush_tapers.insert(c.id.clone(), x.taper);
        }
        if x.glaze {
            s.brush_builds.remove(&c.id);
            s.brush_glazes.insert(c.id.clone());
        } else {
            s.brush_builds.insert(c.id.clone());
        }
    }
}

/// Reads brush files into My brushes: the brushes added, and a line for each file that
/// failed (the current app's `importBrushFiles`).
pub fn import_files(paths: &[std::path::PathBuf]) -> Imports {
    let mut out = Imports::default();
    for p in paths {
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // (a file this big is no brush)
        let read = std::fs::metadata(p)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > 200 << 20 {
                    Err("too big (over 200 MB)".to_string())
                } else {
                    std::fs::read(p).map_err(|e| e.to_string())
                }
            });
        // a brush set of Krayumi's own: its brushes, and the set
        let set = name
            .to_lowercase()
            .ends_with(&format!(".{}", super::sets::EXTENSION));
        if set {
            match read.and_then(|b| super::sets::import(&b)) {
                Ok((set_name, added, ids)) => {
                    out.added.extend(added);
                    out.sets.push((set_name, ids));
                }
                Err(e) => out.errors.push(format!("{name}: {e}")),
            }
            continue;
        }
        match read.and_then(|b| read_file(&name, &b)) {
            Ok(list) => {
                out.approximate += list.iter().filter(|b| b.approximate).count();
                let lower = name.to_lowercase();
                let kind = if lower.ends_with(".sut") || lower.ends_with(".sutg") {
                    Some("sut")
                } else if [".png", ".jpg", ".jpeg", ".webp"]
                    .iter()
                    .any(|x| lower.ends_with(x))
                    && list.iter().all(|b| b.approximate)
                {
                    // (a picture's brushes, all from codes: a tip alone is never approximate)
                    Some("ibispaint")
                } else {
                    None
                };
                if let Some(k) = kind.filter(|k| !out.kinds.contains(k)) {
                    out.kinds.push(k);
                }
                let kept = keep(list);
                // a Clip Studio group: a brush set named after it, as Clip Studio makes a
                // tool group
                if name.to_lowercase().ends_with(".sutg") && kept.len() > 1 {
                    let stem = name[..name.len() - 5].chars().take(40).collect();
                    out.sets
                        .push((stem, kept.iter().map(|(c, _)| c.id.clone()).collect()));
                }
                out.added.extend(kept);
            }
            Err(e) => out.errors.push(format!("{name}: {e}")),
        }
    }
    out
}

/// One line saying how an import went (the current app's `importNote`).
pub fn note(added: usize, approximate: usize, errors: &[String]) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!(
            "Added {added} brush{} to My brushes.",
            if added == 1 { "" } else { "es" }
        ));
    }
    if approximate > 0 {
        let why = "(ibisPaint codes carry no pictures; Clip Studio keeps some locked)";
        parts.push(if approximate == 1 {
            format!("One paints with a round tip: its picture couldn't come {why}.")
        } else {
            format!("{approximate} paint with a round tip: their pictures couldn't come {why}.")
        });
    }
    parts.extend(errors.iter().cloned());
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 2 file with one 4 × 3 tip, packed.
    fn abr_v2() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(2u16.to_be_bytes());
        b.extend(1u16.to_be_bytes());
        let mut body = Vec::new();
        body.extend(0u32.to_be_bytes()); // misc
        body.extend(25u16.to_be_bytes()); // spacing
        body.extend(2u32.to_be_bytes()); // a name 2 long
        body.extend([0, b'A', 0, b'B']);
        body.push(1); // antialias
        body.extend([0u8; 8]);
        for v in [0i32, 0, 3, 4] {
            body.extend(v.to_be_bytes());
        }
        body.extend(8u16.to_be_bytes()); // depth
        body.push(1); // packed
        // rows: [255 ×4], [1, 2, 3, 4], [0 ×4]
        let rows: [Vec<u8>; 3] = [vec![0xFD, 255], vec![3, 1, 2, 3, 4], vec![0xFD, 0]];
        for r in &rows {
            body.extend((r.len() as u16).to_be_bytes());
        }
        for r in &rows {
            body.extend(r);
        }
        b.extend(2u16.to_be_bytes());
        b.extend((body.len() as u32).to_be_bytes());
        b.extend(body);
        b
    }

    #[test]
    fn an_abr_tip_comes_in() {
        let list = parse_abr(&abr_v2(), "Set").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Set 1");
        let t = list[0].tip.as_ref().unwrap();
        assert_eq!((t.w, t.h), (4, 3));
        assert_eq!(t.px, [255, 255, 255, 255, 1, 2, 3, 4, 0, 0, 0, 0]);
        assert!(parse_abr(&[0, 5, 0, 0], "x").is_err(), "version 5");
        assert!(read_file("a.abr", &[0, 2]).is_err(), "ends early");
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        // stored (no compression), as a minimal zip writer would
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let off = out.len() as u32;
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(0u32.to_le_bytes()); // crc (not checked)
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(0u32.to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((name.len() as u16).to_le_bytes());
            central.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(off.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0, 0, 0, 0]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn png_grey(w: u32, h: u32, v: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().unwrap();
        wr.write_image_data(&[v, v, v, 255].repeat((w * h) as usize))
            .unwrap();
        drop(wr);
        out
    }

    #[test]
    fn a_brushset_gives_each_brush_its_pictures() {
        let shape = png_grey(8, 8, 255);
        let grain = png_grey(300, 4, 64);
        let z = zip_of(&[
            ("one/Shape.png", &shape),
            ("one/Grain.png", &grain),
            ("two/Shape.png", &shape),
            ("two/QuickLook/Thumbnail.png", &shape),
            ("__MACOSX/one/Shape.png", &shape),
        ]);
        let list = read_file("Inks.brushset", &z).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Inks 1");
        // white is paint in these
        assert!(list[0].tip.as_ref().unwrap().px.iter().all(|&v| v == 255));
        // a big grain shrunk to 256 across
        let g = list[0].grain.as_ref().unwrap();
        assert_eq!((g.w, g.h), (256, 3));
        assert!(list[1].grain.is_none());
        let one = read_file("Pen.brush", &zip_of(&[("Shape.png", &shape)])).unwrap();
        assert_eq!(one[0].name, "Pen");
        assert!(read_file("x.brush", &zip_of(&[("a.txt", b"hi")])).is_err());
        assert!(read_file("x.brush", b"no zip").is_err());
    }

    #[test]
    fn a_picture_and_a_myb_come_in() {
        // dark on light: dark paints
        let list = read_file("Dot.png", &png_grey(4, 4, 0)).unwrap();
        assert!(list[0].tip.as_ref().unwrap().px.iter().all(|&v| v == 255));
        let myb = super::super::bundled("deevad-liner").unwrap().myb;
        let b = read_file("/some/where/Liner copy.myb", myb.as_bytes()).unwrap();
        assert_eq!(b[0].name, "Liner copy");
        assert!(b[0].myb.is_some());
        assert!(read_file("bad.myb", b"{\"no\": 1}").is_err());
        assert!(read_file("x.txt", b"").is_err());
    }

    /// S18-T12: a version 6 ABR's preset keeps its tip, name, size, spacing, scattering
    /// and size jitter.
    #[test]
    fn an_abr_preset_comes_in_with_its_dynamics() {
        let id = "a".repeat(36);
        let mut item = vec![36u8];
        item.extend(id.as_bytes());
        item.extend([0u8; 10]);
        for v in [0i32, 0, 2, 3] {
            item.extend(v.to_be_bytes());
        }
        item.extend(8u16.to_be_bytes());
        item.push(0);
        item.extend([255u8, 0, 255, 0, 255, 0]);
        while item.len() % 4 != 0 {
            item.push(0);
        }
        let mut samp = (item.len() as u32).to_be_bytes().to_vec();
        samp.extend(&item);
        let desc = krayumi_brush_import::abr_desc::tests::one_preset(&id);
        let mut f = 6u16.to_be_bytes().to_vec();
        f.extend(1u16.to_be_bytes());
        for (k, data) in [(b"samp", &samp), (b"desc", &desc)] {
            f.extend(b"8BIM");
            f.extend(k);
            f.extend((data.len() as u32).to_be_bytes());
            f.extend(data.iter());
            if data.len() % 2 == 1 {
                f.push(0);
            }
        }
        let list = read_file("Chalk.abr", &f).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Chalky");
        assert_eq!(list[0].tip.as_ref().map(|t| (t.w, t.h)), Some((3, 2)));
        let t = &list[0].settings.as_ref().unwrap().tweaks;
        assert_eq!(t["size"].as_f64(), Some(30.0));
        assert!((t["jitter"].as_f64().unwrap() - 1.2).abs() < 1e-4);
        assert!((t["sizeRandom"].as_f64().unwrap() - 0.3).abs() < 1e-4);
    }

    /// S18-T12: a Procreate brush keeps its settings (its name, size, spacing, pressure
    /// size, taper, glaze, grain) as it's kept in My brushes; a brush without pictures (a
    /// round tip) comes in too.
    #[test]
    fn a_procreate_brush_keeps_its_settings() {
        use serde_json::json;
        let home =
            crate::paths::test_root().join(format!("pimport-{:?}", std::thread::current().id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
        let archive = krayumi_brush_import::procreate::tests::archive(&[
            ("name", json!("Dry Ink")),
            ("maxSize", json!(0.2)),
            ("plotSpacing", json!(0.1)),
            ("dynamicsPressureSize", json!(0.6)),
            ("taperEndLength", json!(0.25)),
            ("textureApplication", json!(0.0)),
            ("grainDepth", json!(0.5)),
        ]);
        let shape = png_grey(8, 8, 255);
        let grain = png_grey(16, 16, 128);
        let z = zip_of(&[
            ("Brush.archive", &archive),
            ("Shape.png", &shape),
            ("Grain.png", &grain),
        ]);
        let list = read_file("x.brush", &z).unwrap();
        assert_eq!(list[0].name, "Dry Ink");
        let kept = keep(list);
        let (c, x) = &kept[0];
        assert!((c.tweaks["size"].as_f64().unwrap() - 51.2).abs() < 0.01);
        assert!((c.tweaks["pressureSize"].as_f64().unwrap() - 0.6).abs() < 1e-6);
        assert_eq!(x.taper, 30.0);
        assert!(x.glaze);
        let t = super::super::texture(&c.id);
        assert!(t.grain.is_some() && t.grain_motion.moving);
        assert!((t.grain_strength - 0.5).abs() < 1e-6);
        let mut st = crate::settings::Settings::default();
        keep_extras(&mut st, &kept);
        assert_eq!(st.brush_tapers.get(&c.id), Some(&30.0));
        assert!(st.brush_glazes.contains(&c.id));
        // a round brush: its settings alone
        let round = zip_of(&[("Brush.archive", &archive)]);
        assert_eq!(read_file("y.brush", &round).unwrap().len(), 1);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn imported_brushes_are_kept_as_mine_and_paint() {
        crate::paths::TEST_HOME
            .with(|h| *h.borrow_mut() = Some(crate::paths::test_root().join("import")));
        let kept = keep(read_file("Dot.png", &png_grey(16, 16, 0)).unwrap());
        assert_eq!(kept.len(), 1);
        let t = super::super::texture(&kept[0].0.id);
        let tip = t.tip.clone().expect("a picture tip");
        assert_eq!(super::super::mine::picture(&tip).unwrap().w, 16);
        // it paints with its picture tip
        let px =
            super::super::preview::draw(&super::super::source(&kept[0].0.id).unwrap(), &t, 64, 64);
        assert!(px.chunks(4).any(|p| p[0] < 128));
        assert_eq!(note(1, 0, &[]), "Added 1 brush to My brushes.");
        assert_eq!(
            note(2, 2, &[]),
            "Added 2 brushes to My brushes. 2 paint with a round tip: their pictures couldn't come (ibisPaint codes carry no pictures; Clip Studio keeps some locked)."
        );
        assert_eq!(
            note(2, 0, &["x: no".into()]),
            "Added 2 brushes to My brushes. x: no"
        );
    }
}
