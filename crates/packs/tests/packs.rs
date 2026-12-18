use packs::{Items, Kind, Source, Tier, load, newer, read_hex, read_pack, valid_id};
use serde_json::json;
use std::path::{Path, PathBuf};

/// a fresh folder for one test, under the target folder (not /tmp)
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("packs")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(root: &Path, id: &str, pack: serde_json::Value) -> PathBuf {
    let d = root.join(id);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("pack.json"), serde_json::to_string(&pack).unwrap()).unwrap();
    d
}

fn palettes(id: &str, tier: &str) -> serde_json::Value {
    json!({
        "format": 1, "id": id, "name": "Greys", "kind": "palettes", "tier": tier,
        "version": "1.0.0", "author": "Krayumi", "licence": "CC0-1.0",
        "items": [{ "name": "Greys", "colours": [
            { "name": "Ink", "hex": "#16161a" }, { "hex": "#F6F4EF" }
        ]}]
    })
}

#[test]
fn a_palette_pack_reads() {
    let root = scratch("palette");
    let d = write(&root, "greys", palettes("greys", "free"));
    let p = read_pack(&d, Source::Bundled).unwrap();
    assert_eq!(
        (p.kind, p.tier, p.name.as_str()),
        (Kind::Palettes, Tier::Free, "Greys")
    );
    let Items::Palettes(v) = &p.items else {
        panic!()
    };
    assert_eq!(
        v[0].colours,
        vec![
            ("Ink".to_string(), [0x16, 0x16, 0x1a]),
            ("Colour 2".to_string(), [0xf6, 0xf4, 0xef])
        ]
    );
    assert!(p.usable(false));
}

#[test]
fn subscription_packs_never_ship_with_the_app_and_need_a_subscription() {
    let root = scratch("tiers");
    let d = write(&root, "moods", palettes("moods", "subscription"));
    assert!(
        read_pack(&d, Source::Bundled)
            .unwrap_err()
            .contains("can't ship")
    );
    let p = read_pack(&d, Source::User).unwrap();
    assert!(!p.usable(false));
    assert!(p.usable(true));
}

#[test]
fn guides_and_projects_read_and_files_stay_inside_the_pack() {
    let root = scratch("kinds");
    let g = write(
        &root,
        "boards",
        json!({
            "format": 1, "id": "boards", "name": "Boards", "kind": "guides", "tier": "free",
            "items": [{ "name": "Six panels", "color": "#3366ff", "opacity": 3,
                "elements": [{ "kind": "grid", "on": true, "style": "solid", "cols": 2, "rows": 3 }] }]
        }),
    );
    let p = read_pack(&g, Source::Bundled).unwrap();
    let Items::Guides(v) = &p.items else { panic!() };
    assert_eq!((v[0].colour, v[0].opacity), ([0x33, 0x66, 0xff], 1.0));

    let bad = write(
        &root,
        "bad-guide",
        json!({
            "format": 1, "id": "bad-guide", "name": "Bad", "kind": "guides", "tier": "free",
            "items": [{ "name": "x", "elements": [{ "kind": "teapot" }] }]
        }),
    );
    assert!(
        read_pack(&bad, Source::Bundled)
            .unwrap_err()
            .contains("teapot")
    );

    let pr = write(
        &root,
        "starters",
        json!({
            "format": 1, "id": "starters", "name": "Starters", "kind": "projects", "tier": "free",
            "items": [{ "name": "Ball", "file": "ball.ppstudio", "note": "On twos" }]
        }),
    );
    assert!(
        read_pack(&pr, Source::Bundled)
            .unwrap_err()
            .contains("missing")
    );
    std::fs::write(pr.join("ball.ppstudio"), b"x").unwrap();
    let p = read_pack(&pr, Source::Bundled).unwrap();
    let Items::Projects(v) = &p.items else {
        panic!()
    };
    assert_eq!(v[0].file, pr.join("ball.ppstudio"));

    for evil in ["../ball.ppstudio", "/etc/x.ppstudio", "a/../../b.ppstudio"] {
        let e = write(
            &root,
            "evil",
            json!({
                "format": 1, "id": "evil", "name": "Evil", "kind": "projects", "tier": "free",
                "items": [{ "name": "x", "file": evil }]
            }),
        );
        assert!(read_pack(&e, Source::Bundled).is_err(), "{evil}");
    }
}

#[test]
fn broken_packs_are_left_out_with_why_and_the_rest_load() {
    let root = scratch("load");
    write(&root, "greys", palettes("greys", "free"));
    write(&root, "named-wrong", palettes("other", "free"));
    write(
        &root,
        "future",
        json!({ "format": 99, "id": "future", "name": "F", "kind": "palettes", "tier": "free", "items": [{}] }),
    );
    std::fs::create_dir_all(root.join("empty")).unwrap();
    let user = scratch("load-user");
    write(&user, "moods", palettes("moods", "subscription"));
    let mut newer_greys = palettes("greys", "free");
    newer_greys["version"] = json!("1.2.0");
    newer_greys["name"] = json!("Greys, more");
    write(&user, "greys", newer_greys);

    let lib = load(&[(root.clone(), Source::Bundled), (user, Source::User)]);
    let ids: Vec<&str> = lib.packs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["greys", "moods"], "free first, then by name");
    assert_eq!(
        lib.get("greys").unwrap().name,
        "Greys, more",
        "the newer version"
    );
    assert_eq!(lib.problems.len(), 3);
    assert_eq!(lib.usable(Kind::Palettes, false).count(), 1);
    assert_eq!(lib.usable(Kind::Palettes, true).count(), 2);
    // a folder that isn't there: nothing, no problem
    assert!(load(&[(root.join("nope"), Source::User)]).packs.is_empty());
}

#[test]
fn ids_hex_and_versions() {
    assert!(valid_id("starter-guides") && valid_id("a1"));
    for bad in [
        "",
        "-a",
        "a-",
        "a--b",
        "A",
        "a b",
        "a/b",
        "..",
        &"a".repeat(65),
    ] {
        assert!(!valid_id(bad), "{bad}");
    }
    assert_eq!(read_hex("#E8492f"), Some([0xe8, 0x49, 0x2f]));
    for bad in ["e8492f", "#e8492", "#e8492fa", "#gg0000"] {
        assert_eq!(read_hex(bad), None, "{bad}");
    }
    assert!(newer("1.10.0", "1.9.2") && newer("2", "1.9") && !newer("1.0", "1.0.0"));
}

#[test]
fn every_new_kind_reads_with_its_files() {
    let root = scratch("new-kinds");
    let pack = |id: &str, kind: &str, items: serde_json::Value| {
        json!({ "format": 1, "id": id, "name": id, "kind": kind, "tier": "subscription",
                "items": items })
    };
    let d = write(
        &root,
        "masks",
        pack(
            "masks",
            "gamut-masks",
            json!([{ "name": "Sunset", "mask": { "name": "x", "turn": 0.0,
                "shapes": [{ "kind": "polygon", "pts": [[0.0, -0.9], [0.5, 0.5], [-0.5, 0.5]] }] } }]),
        ),
    );
    let Items::Masks(m) = read_pack(&d, Source::User).unwrap().items else {
        panic!()
    };
    assert_eq!(m[0].mask["name"], "Sunset");

    let d = write(
        &root,
        "papers",
        pack(
            "papers",
            "papers",
            json!([{ "name": "Cold press", "file": "cp.png" }]),
        ),
    );
    assert!(read_pack(&d, Source::User).unwrap_err().contains("missing"));
    std::fs::write(d.join("cp.png"), b"png").unwrap();
    assert_eq!(read_pack(&d, Source::User).unwrap().kind, Kind::Papers);

    let d = write(
        &root,
        "tones",
        pack(
            "tones",
            "screentones",
            json!([{ "name": "Old print", "tone": "dots 42.5 45 600 #202020 crisp" }]),
        ),
    );
    assert!(read_pack(&d, Source::User).is_ok());
    let d = write(
        &root,
        "tones-bad",
        pack(
            "tones-bad",
            "screentones",
            json!([{ "name": "x", "tone": "stars" }]),
        ),
    );
    assert!(
        read_pack(&d, Source::User)
            .unwrap_err()
            .contains("screentone 1")
    );

    let d = write(
        &root,
        "hoses",
        pack(
            "hoses",
            "image-hoses",
            json!([{ "name": "Leaves", "settings": { "spacing": 0.5 }, "tips": ["a.png", "b.png"] }]),
        ),
    );
    std::fs::write(d.join("a.png"), b"png").unwrap();
    std::fs::write(d.join("b.png"), b"png").unwrap();
    let Items::Hoses(h) = read_pack(&d, Source::User).unwrap().items else {
        panic!()
    };
    assert_eq!(h[0].tips.len(), 2);

    let d = write(
        &root,
        "poses",
        pack(
            "poses",
            "poses",
            json!([{ "name": "Leaping", "pose": { "figure": "man" } }]),
        ),
    );
    assert_eq!(read_pack(&d, Source::User).unwrap().items.len(), 1);

    let d = write(
        &root,
        "templates",
        pack(
            "templates",
            "templates",
            json!([{ "name": "Webtoon strip", "note": "800 wide", "width": 800, "height": 12800, "fps": 12 }]),
        ),
    );
    let Items::Templates(t) = read_pack(&d, Source::User).unwrap().items else {
        panic!()
    };
    assert_eq!(
        (t[0].width, t[0].height, t[0].fps, t[0].grey),
        (800, 12800, 12, false)
    );
    let d = write(
        &root,
        "templates-bad",
        pack(
            "templates-bad",
            "templates",
            json!([{ "name": "Huge", "width": 99999, "height": 10 }]),
        ),
    );
    assert!(read_pack(&d, Source::User).is_err());

    let d = write(
        &root,
        "fonts",
        pack(
            "fonts",
            "fonts",
            json!([{ "name": "Hand", "file": "hand.exe" }]),
        ),
    );
    assert!(read_pack(&d, Source::User).unwrap_err().contains(".ttf"));

    // courses (S17-T13): weeks of lessons and drills, a checkpoint each, a final project
    let course = json!({
        "id": "perspective", "name": "Perspective", "about": "Boxes to streets", "version": 2,
        "weeks": [{
            "title": "One point",
            "steps": [{ "lesson": "perspective-basics" }, { "drill": "cube-in-perspective" }],
            "checkpoint": { "drill": "cube-in-perspective", "min": 6.0 }
        }],
        "final": { "prompt": "A street corner", "how": "Two vanishing points", "minutes": 30, "bar": 7 }
    });
    let d = write(
        &root,
        "courses",
        pack("courses", "courses", json!([course.clone()])),
    );
    let Items::Courses(c) = read_pack(&d, Source::User).unwrap().items else {
        panic!()
    };
    assert_eq!(
        (c[0].id.as_str(), c[0].version, c[0].weeks.len()),
        ("perspective", 2, 1)
    );
    assert_eq!(
        c[0].weeks[0].steps[0],
        packs::CourseStep::Lesson("perspective-basics".into())
    );
    assert_eq!(c[0].final_project.bar, 7.0);
    assert_eq!(c[0].def, course, "kept as it was");
    // (a checkpoint without a score to reach: refused)
    let mut bad = course.clone();
    bad["weeks"][0]["checkpoint"] = json!({ "lesson": "perspective-basics" });
    let d = write(
        &root,
        "courses-bad",
        pack("courses-bad", "courses", json!([bad])),
    );
    assert!(
        read_pack(&d, Source::User)
            .unwrap_err()
            .contains("checkpoint")
    );
}

#[test]
fn monthly_packs_are_kept_without_the_subscription() {
    let root = scratch("monthly");
    let mut p = palettes("dec", "subscription");
    p["month"] = json!("2026-12");
    let d = write(&root, "dec", p);
    let pack = read_pack(&d, Source::User).unwrap();
    assert_eq!(pack.month.as_deref(), Some("2026-12"));
    assert!(pack.usable(false));
    // a bad month, or a month on a free pack, is refused
    let mut p = palettes("bad", "subscription");
    p["month"] = json!("2026-13");
    assert!(read_pack(&write(&root, "bad", p), Source::User).is_err());
    let mut p = palettes("free-month", "free");
    p["month"] = json!("2026-12");
    assert!(read_pack(&write(&root, "free-month", p), Source::User).is_err());
    assert!(packs::valid_month("2027-01") && !packs::valid_month("27-01"));
}
