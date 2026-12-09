//! The converter (S21-T04): every format in, a clean Krayumi pack out; bad files refused
//! without a crash.
use base64::Engine;
use krayumi_brush_convert::{MAX_PICTURE, Pack, clean_name, convert, grey_png};
use krayumi_brush_import::import::Grey;
use serde_json::{Value, json};

// ── small file makers ─────────────────────────────────────────────────────────────────

fn rgba_png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend(f(x, y));
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        // (a text chunk: metadata that must not survive)
        e.add_text_chunk("Comment".into(), "secret metadata".into())
            .unwrap();
        e.write_header().unwrap().write_image_data(&px).unwrap();
    }
    out
}

fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A stored (uncompressed) zip.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        let crc = crc32(data);
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend(sig.to_le_bytes());
            if central {
                h.extend(20u16.to_le_bytes());
            }
            h.extend(20u16.to_le_bytes());
            h.extend([0, 0, 0, 0, 0, 0, 0, 0]); // flags, method, time, date
            h.extend(crc.to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes());
            if central {
                h.extend([0; 6]); // comment length, disk, internal attributes
                h.extend(0u32.to_le_bytes()); // external attributes
                h.extend(at.to_le_bytes());
            }
            h.extend(name.as_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend(*data);
        central.extend(head(0x0201_4b50, true));
    }
    let cd_at = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0, 0, 0, 0]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(cd_at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// A version 2 .abr with one packed 4 × 3 tip.
fn abr_v2() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(2u16.to_be_bytes());
    b.extend(1u16.to_be_bytes());
    let mut body = Vec::new();
    body.extend(0u32.to_be_bytes()); // misc
    body.extend(25u16.to_be_bytes()); // spacing
    body.extend(0u32.to_be_bytes()); // name length
    body.push(1); // antialias
    body.extend([0; 8]); // short bounds
    for v in [0i32, 0, 3, 4] {
        body.extend(v.to_be_bytes());
    }
    body.extend(8u16.to_be_bytes()); // depth
    body.push(0); // raw
    body.extend([255u8; 12]);
    b.extend(2u16.to_be_bytes());
    b.extend((body.len() as u32).to_be_bytes());
    b.extend(body);
    b
}

const MYB: &str = r#"{"version":3,"comment":"<script>alert(1)</script>","group":"x","settings":{"radius_logarithmic":{"base_value":1.2,"inputs":{"pressure":[[0,0],[1,0.5]]}},"opaque":{"base_value":0.9,"inputs":{}}}}"#;

fn file<'a>(p: &'a Pack, path: &str) -> &'a [u8] {
    &p.files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no {path}"))
        .bytes
}
fn manifest(p: &Pack) -> Value {
    serde_json::from_slice(file(p, "pack.json")).unwrap()
}
fn read_png(b: &[u8]) -> (png::Info<'static>, Vec<u8>) {
    let mut r = png::Decoder::new(std::io::Cursor::new(b.to_vec()))
        .read_info()
        .unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    r.next_frame(&mut buf).unwrap();
    (r.info().clone(), buf)
}

// ── each format ───────────────────────────────────────────────────────────────────────

#[test]
fn a_myb_keeps_only_version_and_settings() {
    let p = convert("Soft Pencil.myb", MYB.as_bytes(), 50).unwrap();
    assert_eq!(p.names, ["Soft Pencil"]);
    let m: Value = serde_json::from_slice(file(&p, "brush-01.myb")).unwrap();
    assert_eq!(
        m.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["settings", "version"]
    );
    let orig: Value = serde_json::from_str(MYB).unwrap();
    assert_eq!(m["settings"], orig["settings"]);
    assert_eq!(
        manifest(&p),
        json!({"krayumiPack": 1, "brushes": [{"name": "Soft Pencil", "from": "import", "myb": "brush-01.myb"}]})
    );
}

#[test]
fn a_picture_tip_is_redrawn_grey_without_its_metadata() {
    let pic = rgba_png(40, 20, |x, _| {
        if x < 20 {
            [0, 0, 0, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    let p = convert("tip.png", &pic, 50).unwrap();
    let tip = file(&p, "brush-01-tip.png");
    assert!(!tip.windows(15).any(|w| w == b"secret metadata"));
    let (info, px) = read_png(tip);
    assert_eq!(
        (info.width, info.height, info.color_type),
        (40, 20, png::ColorType::Grayscale)
    );
    assert_eq!((px[0], px[39]), (255, 0), "dark paints");
    assert!(info.uncompressed_latin1_text.is_empty() && info.utf8_text.is_empty());
}

#[test]
fn a_huge_picture_is_refused_before_it_is_decoded() {
    // a tiny file whose header claims 60 000 × 60 000 pixels
    let mut pic = rgba_png(1, 1, |_, _| [0, 0, 0, 255]);
    pic[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    pic[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    assert!(convert("bomb.png", &pic, 50).is_err());
}

#[test]
fn an_abr_and_a_procreate_brushset_come_in() {
    let p = convert("inks.abr", &abr_v2(), 50).unwrap();
    assert_eq!(p.names, ["inks 1"]);
    assert_eq!(read_png(file(&p, "brush-01-tip.png")).0.width, 4);

    let shape = rgba_png(8, 8, |_, _| [255, 255, 255, 255]);
    let grain = rgba_png(16, 16, |x, y| {
        if (x + y) % 2 == 0 {
            [255, 255, 255, 255]
        } else {
            [0, 0, 0, 255]
        }
    });
    let set = zip(&[
        ("A/Shape.png", &shape),
        ("A/Grain.png", &grain),
        ("B/Shape.png", &shape),
        ("brushset.plist", b"<plist/>"),
    ]);
    let p = convert("Pack.brushset", &set, 50).unwrap();
    assert_eq!(p.names.len(), 2);
    let m = manifest(&p);
    assert_eq!(m["brushes"][0]["tip"], "brush-01-tip.png");
    assert_eq!(m["brushes"][0]["grain"], "brush-01-grain.png");
    assert_eq!(m["brushes"][1]["tip"], "brush-02-tip.png");
}

#[test]
fn a_procreate_brush_brings_its_settings() {
    let archive = krayumi_brush_import::procreate::tests::archive(&[
        ("name", json!("Dry Ink")),
        ("paintSize", json!(0.4)),
    ]);
    let shape = rgba_png(4, 4, |_, _| [255, 255, 255, 255]);
    let p = convert(
        "ink.brush",
        &zip(&[("Brush.archive", &archive), ("Shape.png", &shape)]),
        50,
    )
    .unwrap();
    assert_eq!(p.names, ["Dry Ink"]);
    let s = &manifest(&p)["brushes"][0]["settings"];
    assert!(s["tweaks"].is_object(), "{s}");
}

#[test]
fn at_most_max_brushes_are_kept() {
    let shape = rgba_png(4, 4, |_, _| [255, 255, 255, 255]);
    let names: Vec<String> = (0..60).map(|i| format!("B{i:02}/Shape.png")).collect();
    let files: Vec<(&str, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), shape.as_slice()))
        .collect();
    assert_eq!(
        convert("many.brushset", &zip(&files), 50)
            .unwrap()
            .names
            .len(),
        50
    );
    assert_eq!(
        convert("many.brushset", &zip(&files), 100)
            .unwrap()
            .names
            .len(),
        60
    );
}

// ── Krayumi's own sets ────────────────────────────────────────────────────────────────

fn set_file(px: &[u8], w: u64, h: u64) -> Vec<u8> {
    let b64 = base64::engine::general_purpose::STANDARD;
    serde_json::to_vec(&json!({
        "krayumiBrushSet": 1,
        "name": "Mine",
        "brushes": [
            {"library": "pencilpilot-rough-pencil"},
            {
                "mine": {"id": "custom-1", "name": "My\u{202e}ink\u{7}", "base": "pencilpilot-ink!!", "tweaks": {"size": 12, "evil": {"a": {"b": {"c": {"d": 1}}}}}, "source": MYB, "extra": "x".repeat(1000)},
                "texture": {"tip": "img-1", "grain": "img-unknown", "grainScale": 2.0, "script": "<x>", "grainMotion": {"moving": true}},
                "pictures": [{"id": "img-1", "name": "t", "kind": "tip", "w": w, "h": h, "px": b64.encode(px)}, {"id": "img-unused", "w": 1, "h": 1, "px": b64.encode([9])}],
                "taper": 30.0,
                "glaze": true
            }
        ]
    }))
    .unwrap()
}

#[test]
fn a_krayumi_set_keeps_only_its_own_brushes_and_known_fields() {
    let p = convert(
        "Mine.krayumibrushes",
        &set_file(&[0, 128, 255, 64], 2, 2),
        50,
    )
    .unwrap();
    assert_eq!(p.names, ["Myink"]);
    let b = &manifest(&p)["brushes"][0];
    assert_eq!(b["from"], "krayumi");
    assert_eq!(b["base"], "pencilpilot-ink");
    assert_eq!(b["myb"], "brush-01.myb");
    assert_eq!(b["texture"]["tip"], "brush-01-p1.png");
    assert!(
        b["texture"].get("grain").is_none(),
        "an unknown picture id is dropped"
    );
    assert!(
        b["texture"].get("script").is_none(),
        "unknown keys are dropped"
    );
    assert_eq!(
        b["tweaks"]["evil"]["a"]["b"],
        Value::Null,
        "deep nesting is cut"
    );
    assert!(b.get("extra").is_none() && b.get("id").is_none());
    assert_eq!(
        (b["taper"].as_f64(), b["glaze"].as_bool()),
        (Some(30.0), Some(true))
    );
    assert_eq!(read_png(file(&p, "brush-01-p1.png")).1, [0, 128, 255, 64]);
    assert_eq!(
        p.files.len(),
        3,
        "pack.json, the .myb and the one picture used"
    );
}

#[test]
fn a_krayumi_set_with_bad_pictures_or_only_library_brushes_is_refused() {
    assert!(
        convert("x.krayumibrushes", &set_file(&[0, 1, 2], 2, 2), 50).is_err(),
        "wrong length"
    );
    assert!(
        convert("x.krayumibrushes", &set_file(&[0], 5000, 1), 50).is_err(),
        "too wide"
    );
    let only_library = json!({"krayumiBrushSet": 1, "brushes": [{"library": "a"}]});
    let e = convert(
        "x.krayumibrushes",
        &serde_json::to_vec(&only_library).unwrap(),
        50,
    )
    .unwrap_err();
    assert!(e.contains("nothing new"), "{e}");
}

// ── names, pictures, bad input ────────────────────────────────────────────────────────

#[test]
fn names_are_plain_and_short() {
    assert_eq!(clean_name("  a\u{0}b\n\u{202e}c  "), "ab c");
    assert_eq!(clean_name("\u{7}"), "Brush");
    assert_eq!(clean_name(&"x".repeat(200)).len(), 60);
}

#[test]
fn big_pictures_are_shrunk_to_the_pack_limit() {
    let g = Grey {
        w: 3000,
        h: 1500,
        px: vec![200; 3000 * 1500],
    };
    let small = krayumi_brush_import::import::shrink(g, MAX_PICTURE);
    let (info, _) = read_png(&grey_png(&small).unwrap());
    assert_eq!((info.width, info.height), (1024, 512));
    assert!(
        grey_png(&Grey {
            w: 2,
            h: 2,
            px: vec![0; 3]
        })
        .is_err()
    );
}

#[test]
fn bad_files_are_refused_not_crashed_on() {
    for (name, bytes) in [
        ("x.myb", b"{".to_vec()),
        ("x.myb", br#"{"version":3}"#.to_vec()),
        ("x.abr", vec![0, 9, 0, 0]),
        ("x.brushset", b"PK\x03\x04 broken".to_vec()),
        ("x.png", b"\x89PNG\r\n\x1a\n".to_vec()),
        ("x.krayumibrushes", b"[]".to_vec()),
        ("x.exe", b"MZ".to_vec()),
        ("", vec![]),
    ] {
        assert!(convert(name, &bytes, 50).is_err(), "{name}");
    }
}

/// A light fuzz run on stable Rust (the deep one is `cargo fuzz`, see fuzz/): thousands of
/// damaged copies of good files, none may panic.
#[test]
fn damaged_copies_of_good_files_never_crash_the_reader() {
    let shape = rgba_png(6, 6, |x, _| [x as u8 * 40, 0, 0, 255]);
    let archive = krayumi_brush_import::procreate::tests::archive(&[("paintSize", json!(0.4))]);
    let seeds: Vec<(&str, Vec<u8>)> = vec![
        ("a.myb", MYB.as_bytes().to_vec()),
        ("a.abr", abr_v2()),
        (
            "a.abr",
            krayumi_brush_import::abr_desc::tests::one_preset("x"),
        ),
        (
            "a.brush",
            zip(&[("Brush.archive", &archive), ("Shape.png", &shape)]),
        ),
        ("a.png", shape.clone()),
        ("a.krayumibrushes", set_file(&[1, 2, 3, 4], 2, 2)),
    ];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // (KRAYUMI_FUZZ_ROUNDS=50000 for a long local run)
    let rounds: usize = std::env::var("KRAYUMI_FUZZ_ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(1500);
    for (name, good) in &seeds {
        for _ in 0..rounds {
            let mut b = good.clone();
            match rnd() % 4 {
                0 => b.truncate((rnd() as usize) % (b.len() + 1)),
                1 => {
                    for _ in 0..1 + rnd() % 8 {
                        let i = (rnd() as usize) % b.len().max(1);
                        if let Some(x) = b.get_mut(i) {
                            *x ^= 1 << (rnd() % 8);
                        }
                    }
                }
                2 => {
                    let i = (rnd() as usize) % b.len().max(1);
                    if let Some(x) = b.get_mut(i) {
                        *x = [0, 0xff, 0x7f, 0x80][(rnd() % 4) as usize];
                    }
                }
                _ => {
                    let i = (rnd() as usize) % (b.len() + 1);
                    let junk: Vec<u8> = (0..rnd() % 64).map(|_| rnd() as u8).collect();
                    b.splice(i..i, junk);
                }
            }
            let r = std::panic::catch_unwind(|| convert(name, &b, 50));
            assert!(
                r.is_ok(),
                "{name} crashed the reader on a damaged copy: {:?}",
                &b[..b.len().min(64)]
            );
        }
    }
}

// ── material for the safety checks (S21-T06) ──────────────────────────────────────────

#[test]
fn every_picture_and_inner_file_is_handed_to_the_checks() {
    let shape = rgba_png(8, 8, |_, _| [255, 255, 255, 255]);
    let thumb = rgba_png(2000, 1000, |x, _| [x as u8, 0, 0, 128]);
    let set = zip(&[
        ("A/Shape.png", &shape),
        // a thumbnail the brush never uses: checked all the same
        ("A/QuickLook/Thumbnail.png", &thumb),
        ("__MACOSX/A/._Shape.png", b"\x00\x05\x16\x07 not a picture"),
        ("brushset.plist", b"<plist/>"),
    ]);
    let p = convert("Pack.brushset", &set, 50).unwrap();
    let names: Vec<&str> = p.scan.inner.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "A/Shape.png",
            "A/QuickLook/Thumbnail.png",
            "__MACOSX/A/._Shape.png",
            "brushset.plist"
        ]
    );
    let plist = &p.scan.inner[3];
    assert_eq!(plist.size, 8);
    // (the SHA-256 and MD5 of "<plist/>")
    assert_eq!(plist.sha256.len(), 64);
    assert_eq!(plist.md5.len(), 32);
    assert_eq!(plist.sha1.len(), 40);
    assert_eq!(p.scan.pictures.len(), 2);
    let thumb_jpeg = image::load_from_memory(&p.scan.pictures[1]).unwrap();
    assert_eq!((thumb_jpeg.width(), thumb_jpeg.height()), (1024, 512));
    assert!(
        p.scan
            .pictures
            .iter()
            .all(|j| j.starts_with(&[0xff, 0xd8, 0xff]))
    );
}

#[test]
fn a_picture_upload_is_checked_itself_and_an_unreadable_picture_inside_refuses_all() {
    let pic = rgba_png(10, 10, |_, _| [9, 9, 9, 255]);
    assert_eq!(convert("tip.png", &pic, 50).unwrap().scan.pictures.len(), 1);
    let shape = rgba_png(4, 4, |_, _| [255, 255, 255, 255]);
    let set = zip(&[
        ("A/Shape.png", &shape),
        ("A/QuickLook/Thumbnail.png", b"\x89PNG broken"),
    ]);
    let e = convert("x.brushset", &set, 50).unwrap_err();
    assert!(e.contains("can't be read"), "{e}");
}

#[test]
fn inner_file_hashes_are_the_well_known_ones() {
    let i = krayumi_brush_convert::scan::digests("x", b"abc");
    assert_eq!(i.md5, "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(i.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        i.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn review_previews_are_small_and_blurred_beyond_detail() {
    // a fine black-and-white checkerboard: all detail
    let pic = rgba_png(800, 400, |x, y| {
        if (x / 4 + y / 4) % 2 == 0 {
            [0, 0, 0, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    let jpeg = krayumi_brush_convert::scan::blurred(&pic).unwrap();
    let img = image::load_from_memory(&jpeg).unwrap().to_luma8();
    assert_eq!((img.width(), img.height()), (240, 120));
    // nothing of the pattern is left: every pixel near the middle grey
    let (lo, hi) = img
        .pixels()
        .fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    assert!(hi - lo < 40, "blurred to near-flat grey ({lo}..{hi})");
}
