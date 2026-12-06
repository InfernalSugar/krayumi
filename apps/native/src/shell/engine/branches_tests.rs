//! Branches (S15-T06): made, switched, compared, layers taken and merged, kept in the
//! project's file sharing its tiles.

use std::path::PathBuf;
use std::time::Instant;

use super::*;
use crate::state::State;

fn dir(name: &str) -> PathBuf {
    let d = crate::paths::test_root().join("branches").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn engine(w: u32, h: u32) -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.view.doc_w = w;
    s.view.doc_h = h;
    let mut e = Engine::new(w, h);
    e.tick(&mut s, Instant::now());
    (e, s)
}

/// Noise in a colour, so tiles differ and don't shrink to nothing.
fn noise(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut r = seed.wrapping_mul(2_654_435_761).max(1);
    for p in px.chunks_mut(4) {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        p.copy_from_slice(&[r as u8, (r >> 8) as u8, seed as u8, 255]);
    }
    px
}

fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let ok = e.apply(s, &Action::Other(name.into()));
    e.tick(s, Instant::now());
    e.painter.flush();
    ok
}

fn paint(e: &mut Engine, s: &mut State, layer: u32, seed: u32) {
    let (w, h) = (e.painter.width(), e.painter.height());
    assert!(
        e.painter
            .replace_layer_rgba(layer, &noise(w, h, seed), true)
    );
    frames::sync(e, s);
    e.tick(s, Instant::now());
    e.painter.flush();
}

fn named(e: &Engine, name: &str) -> u32 {
    e.painter
        .layers()
        .iter()
        .find(|l| l.props.name == name)
        .unwrap_or_else(|| panic!("no layer {name}"))
        .id
}

fn rename(e: &mut Engine, id: u32, name: &str) {
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .props
        .clone();
    p.name = name.into();
    e.painter.set_layer_props(id, p, false);
}

/// Two named layers, painted.
fn two_layers() -> (Engine, State) {
    let (mut e, mut s) = engine(256, 192);
    let a = e.painter.active_layer();
    rename(&mut e, a, "Sky");
    paint(&mut e, &mut s, a, 1);
    e.apply(&mut s, &Action::NewLayer);
    let b = e.painter.active_layer();
    rename(&mut e, b, "Hero");
    paint(&mut e, &mut s, b, 2);
    e.tick(&mut s, Instant::now());
    (e, s)
}

#[test]
fn a_new_branch_and_switching_back_and_forth() {
    let (mut e, mut s) = two_layers();
    let hero_main = e.painter.layer_rgba(named(&e, "Hero"));
    assert!(act(&mut e, &mut s, "Branches: new Warmer"));
    assert_eq!(s.branches.current, "Warmer");
    assert_eq!(s.branches.others.len(), 1);
    assert_eq!(s.branches.others[0].1, "Main");
    let hero = named(&e, "Hero");
    paint(&mut e, &mut s, hero, 9);
    let hero_warm = e.painter.layer_rgba(hero);
    assert_ne!(hero_main, hero_warm);
    // back to Main: its Hero as it was
    let main_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {main_id}")));
    assert_eq!(s.branches.current, "Main");
    assert_eq!(e.painter.layer_rgba(named(&e, "Hero")), hero_main);
    assert!(s.project.unsaved);
    // and to Warmer again
    let warm_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {warm_id}")));
    assert_eq!(s.branches.current, "Warmer");
    assert_eq!(e.painter.layer_rgba(named(&e, "Hero")), hero_warm);
}

#[test]
fn branches_are_saved_in_the_project_and_open_again() {
    let d = dir("saved");
    let path = d.join("scene.ppstudio");
    let (mut e, mut s) = two_layers();
    assert!(files::save_to(&mut e, &mut s, &path));
    assert!(act(&mut e, &mut s, "Branches: new Night"));
    let hero = named(&e, "Hero");
    paint(&mut e, &mut s, hero, 33);
    let night = e.painter.layer_rgba(hero);
    assert!(files::save_to(&mut e, &mut s, &path));
    assert!(!s.project.unsaved);
    assert_eq!(s.project.path.as_deref(), Some(path.as_path()));
    let (mut e2, mut s2) = engine(64, 64);
    assert!(files::open_path(&mut e2, &mut s2, &path));
    e2.tick(&mut s2, Instant::now());
    assert_eq!(s2.branches.current, "Night");
    assert_eq!(s2.branches.others.len(), 1);
    assert_eq!(e2.painter.layer_rgba(named(&e2, "Hero")), night);
    let id = s2.branches.others[0].0.clone();
    assert!(act(&mut e2, &mut s2, &format!("Branches: switch {id}")));
    assert_eq!(s2.branches.current, "Main");
    assert_ne!(e2.painter.layer_rgba(named(&e2, "Hero")), night);
    assert_eq!(
        s2.project.path.as_deref(),
        Some(path.as_path()),
        "still the project"
    );
}

/// The issue's bar: two branches of a 30-layer project cost little more than one.
#[test]
fn two_branches_of_a_30_layer_project_cost_little_more_than_one() {
    let d = dir("cost");
    let (one, two) = (d.join("one.ppstudio"), d.join("two.ppstudio"));
    let (mut e, mut s) = engine(512, 512);
    let first = e.painter.active_layer();
    paint(&mut e, &mut s, first, 100);
    for i in 1..30 {
        e.apply(&mut s, &Action::NewLayer);
        let l = e.painter.active_layer();
        paint(&mut e, &mut s, l, 100 + i);
    }
    assert!(files::save_to(&mut e, &mut s, &one));
    assert!(act(&mut e, &mut s, "Branches: new Other"));
    let l = e.painter.active_layer();
    paint(&mut e, &mut s, l, 999);
    assert!(files::save_to(&mut e, &mut s, &two));
    let (a, b) = (
        std::fs::metadata(&one).unwrap().len(),
        std::fs::metadata(&two).unwrap().len(),
    );
    // (one layer of thirty differs: about a thirtieth more, and the manifests)
    assert!(b < a + a / 10, "{b} vs {a}");
    eprintln!("one branch {a} bytes, two {b}");
}

#[test]
fn compare_says_what_differs_and_a_layer_comes_over_in_one_step() {
    let (mut e, mut s) = two_layers();
    assert!(act(&mut e, &mut s, "Branches: new Alt"));
    let hero = named(&e, "Hero");
    paint(&mut e, &mut s, hero, 77);
    let alt_hero = e.painter.layer_rgba(hero);
    let main_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {main_id}")));
    let alt_id = s.branches.others[0].0.clone();
    let t = Instant::now();
    assert!(act(&mut e, &mut s, &format!("Branches: compare {alt_id}")));
    eprintln!("compare made in {:?}", t.elapsed());
    let c = s.branches.compare.clone().expect("compare");
    assert!(c.differs > 0.5, "{}", c.differs);
    assert!(
        c.layers
            .contains(&("Hero".into(), branches::Stands::Changed))
    );
    assert!(c.layers.contains(&("Sky".into(), branches::Stands::Same)));
    assert_eq!(c.merge, vec!["Hero".to_string()], "only Alt changed it");
    let n = e.painter.history_steps().0.len();
    assert!(act(&mut e, &mut s, "Branches: take Hero"));
    assert_eq!(e.painter.history_steps().0.len(), n + 1, "one undo step");
    assert_eq!(e.painter.layer_rgba(named(&e, "Hero")), alt_hero);
    let c = s.branches.compare.clone().unwrap();
    assert!(c.differs < 0.01, "the same now: {}", c.differs);
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_ne!(e.painter.layer_rgba(named(&e, "Hero")), alt_hero, "undone");
}

#[test]
fn merge_brings_layers_only_the_other_changed_and_keeps_clashes() {
    let (mut e, mut s) = two_layers();
    assert!(act(&mut e, &mut s, "Branches: new Alt"));
    let (sky, hero) = (named(&e, "Sky"), named(&e, "Hero"));
    paint(&mut e, &mut s, sky, 50);
    paint(&mut e, &mut s, hero, 51);
    let alt_sky = e.painter.layer_rgba(sky);
    let main_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {main_id}")));
    // Main changes Hero too: both changed it
    let hero = named(&e, "Hero");
    paint(&mut e, &mut s, hero, 52);
    let main_hero = e.painter.layer_rgba(hero);
    let alt_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: compare {alt_id}")));
    let c = s.branches.compare.clone().unwrap();
    assert_eq!(c.merge, vec!["Sky".to_string()]);
    assert_eq!(c.clash, vec!["Hero".to_string()]);
    let n = e.painter.history_steps().0.len();
    assert!(act(&mut e, &mut s, "Branches: merge"));
    assert_eq!(e.painter.history_steps().0.len(), n + 1);
    assert_eq!(e.painter.layer_rgba(named(&e, "Sky")), alt_sky, "Sky came");
    assert_eq!(
        e.painter.layer_rgba(named(&e, "Hero")),
        main_hero,
        "Hero kept"
    );
    assert!(s.project.note.contains("Hero"), "{}", s.project.note);
}

#[test]
fn deleting_and_renaming() {
    let (mut e, mut s) = two_layers();
    assert!(act(&mut e, &mut s, "Branches: new Try"));
    act(&mut e, &mut s, "Branches: rename Try two");
    assert_eq!(s.branches.current, "Try two");
    let id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: delete {id}")));
    assert!(s.branches.others.is_empty());
}

#[test]
fn compare_after_the_other_branch_changed_shows_it_as_it_is_now() {
    let (mut e, mut s) = two_layers();
    assert!(act(&mut e, &mut s, "Branches: new Alt"));
    let main_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {main_id}")));
    let alt_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: compare {alt_id}")));
    assert!(
        s.branches.compare.as_ref().unwrap().differs < 0.01,
        "the same at first"
    );
    // to Alt, change it, back to Main, compare again
    assert!(act(&mut e, &mut s, &format!("Branches: switch {alt_id}")));
    let hero = named(&e, "Hero");
    paint(&mut e, &mut s, hero, 404);
    let alt_hero = e.painter.layer_rgba(hero);
    let main_id = s.branches.others[0].0.clone();
    assert!(act(&mut e, &mut s, &format!("Branches: switch {main_id}")));
    assert!(act(&mut e, &mut s, &format!("Branches: compare {alt_id}")));
    assert!(
        s.branches.compare.as_ref().unwrap().differs > 0.5,
        "Alt as it is now"
    );
    assert!(act(&mut e, &mut s, "Branches: take Hero"));
    assert_eq!(e.painter.layer_rgba(named(&e, "Hero")), alt_hero);
}
