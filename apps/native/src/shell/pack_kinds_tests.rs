//! Each kind of content pack shows where it belongs (S17-T04): palettes in Colour (their own
//! tests), gamut masks in the Mask menu, paper textures as brush grains, screentones in the
//! Screentone window, image hoses in Brushes, poses in the mannequin, templates on the start
//! page, fonts in the Text tool.

use serde_json::json;

fn png(path: &std::path::Path) {
    image::GrayImage::from_raw(2, 2, vec![0, 128, 255, 64])
        .unwrap()
        .save(path)
        .unwrap();
}

fn pack(
    root: &std::path::Path,
    id: &str,
    kind: &str,
    items: serde_json::Value,
) -> std::path::PathBuf {
    let d = root.join(id);
    std::fs::create_dir_all(&d).unwrap();
    // (a monthly pack: usable with or without the subscription, as the tests run)
    std::fs::write(
        d.join("pack.json"),
        serde_json::to_vec(&json!({
            "format": 1, "id": id, "name": "Dec", "kind": kind, "tier": "subscription",
            "month": "2026-12", "items": items
        }))
        .unwrap(),
    )
    .unwrap();
    d
}

#[test]
fn every_kind_of_pack_shows_where_it_belongs() {
    let home = crate::paths::test_root().join("pack-kinds");
    let _ = std::fs::remove_dir_all(&home);
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
    let root = crate::paths::subscription_packs_dir();
    pack(
        &root,
        "dec-masks",
        "gamut-masks",
        json!([{ "name": "Ember", "mask": { "name": "x", "turn": 0.0,
            "shapes": [{ "kind": "polygon", "pts": [[0.0, -0.9], [0.5, 0.5], [-0.5, 0.5]] }] } }]),
    );
    let d = pack(
        &root,
        "dec-papers",
        "papers",
        json!([{ "name": "Rough", "file": "rough.png" }]),
    );
    png(&d.join("rough.png"));
    pack(
        &root,
        "dec-tones",
        "screentones",
        json!([{ "name": "Old print", "tone": "lines 42.5 30 600 #202020 crisp" }]),
    );
    let d = pack(
        &root,
        "dec-hoses",
        "image-hoses",
        json!([{ "name": "Pebbles", "tips": ["a.png"] }]),
    );
    png(&d.join("a.png"));
    let pose = serde_json::to_value(crate::shell::engine::mannequin::Spec::default()).unwrap();
    pack(
        &root,
        "dec-poses",
        "poses",
        json!([{ "name": "Leap", "pose": pose }]),
    );
    pack(
        &root,
        "dec-templates",
        "templates",
        json!([{ "name": "Webtoon", "width": 800, "height": 12800, "fps": 12 }]),
    );
    let d = pack(
        &root,
        "dec-fonts",
        "fonts",
        json!([{ "name": "Dec Hand", "file": "hand.ttf" }]),
    );
    std::fs::write(
        d.join("hand.ttf"),
        include_bytes!("../../../../crates/ui/fonts/Inter.ttf"),
    )
    .unwrap();
    crate::packs::reload();

    // gamut masks: in the Mask menu, and picked from it
    let masks = crate::shell::gamut_ui::pack_masks();
    assert_eq!(masks[0].0, "Ember · Dec");
    let mut s = crate::state::State::demo();
    assert!(crate::shell::gamut_ui::picked(&mut s, "Ember · Dec"));
    assert_eq!(s.gamut.as_ref().unwrap().name, "Ember");

    // paper textures: brush grains
    let papers = crate::shell::engine::brushes::pack_papers();
    assert_eq!(
        papers[0],
        ("paper-dec-papers-0".to_string(), "Rough · Dec".to_string())
    );
    let pic = crate::shell::engine::brushes::picture("paper-dec-papers-0").unwrap();
    assert_eq!((pic.w, pic.h, pic.px[2]), (2, 2, 255));

    // screentones
    let tones = crate::shell::tone_ui::pack_tones();
    assert_eq!(tones[0].0, "Old print · Dec");
    assert_eq!(tones[0].1.kind, brush::tone::ToneKind::Lines);

    // image hoses
    let h = crate::shell::engine::hose::find("Pebbles · Dec").unwrap();
    assert!(!h.own && h.tips.len() == 1);

    // poses
    assert_eq!(
        crate::shell::engine::mannequin::pack_poses()[0].0,
        "Leap · Dec"
    );

    // templates: a tile on the start page, making a new project of its size
    let st = crate::shell::home::starters();
    assert_eq!(st[0].name, "Webtoon");
    assert!(st[0].note.starts_with("800 × 12800 · 12 fps"));
    assert!(matches!(
        st[0].what,
        crate::shell::home::StarterIs::Template(800, 12800, 12, false)
    ));

    // fonts: offered by the Text tool
    let mut t = crate::shell::engine::tools::text::Typesetter::new();
    t.add_pack_fonts();
    assert_eq!(t.pack_fonts, vec!["Dec Hand".to_string()]);

    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    crate::packs::reload();
    let _ = std::fs::remove_dir_all(&home);
}
