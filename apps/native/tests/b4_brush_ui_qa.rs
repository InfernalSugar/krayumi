//! Phase 7 batch 4 ("Brushes") QA: the Brushes tab and the size keys through the shell, with
//! simulated input (the shell built as the window builds it, at the window's own 1280 × 800).
//! Nothing here knows where the tab puts its widgets: they are found by clicking across the
//! side panel (a sweep) and watching what each click changes.
//!
//! They need a GPU (Vulkan), so they're ignored by a plain `cargo test`:
//!
//! ```sh
//! KRAYUMI_HOME=<empty temp dir> PP_QA_OUT=<out> cargo test --release -p krayumi-native \
//!   --test b4_brush_ui_qa -- --include-ignored --test-threads 1
//! ```
//!
//! `where_to_click` writes `b4q-where.json`: where the windowed runs (`b4_gate.py window`)
//! click to pick a brush (the search field, then the first brush it finds).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use krayumi_gpu::{Error, Gpu, Renderer2d};
use krayumi_native::shell::engine::brushes;
use krayumi_native::shell::{self, layout};
use krayumi_native::state::{State, Workspace};
use krayumi_ui::ui::{Key, Ui};

const W: f32 = 1280.0;
const H: f32 = 800.0;

struct Harness {
    r: Renderer2d,
    ui: Ui,
    s: State,
    _gpu: Gpu,
}

impl Harness {
    fn new() -> Option<Harness> {
        let gpu = match Gpu::new() {
            Ok(g) => g,
            Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
                eprintln!("skipped: {e}");
                return None;
            }
            Err(e) => panic!("{e}"),
        };
        let r = Renderer2d::new(&gpu).unwrap();
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        let mut s = State::demo();
        s.workspace = Workspace::Draw;
        let mut h = Harness {
            r,
            ui,
            s,
            _gpu: gpu,
        };
        h.ui.pointer_moved(2.0, 2.0);
        h.settle();
        Some(h)
    }

    fn pass(&mut self) {
        let s = &mut self.s;
        self.ui.pass(&mut self.r, W, H, |f| {
            shell::build(f, s, W, H);
        });
        // (the window carries the actions out each pass; here they're dropped)
        self.s.actions.clear();
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.pass();
        }
    }

    fn click(&mut self, x: f32, y: f32) {
        self.ui.pointer_moved(x, y);
        self.pass();
        self.ui.pointer_button(true);
        self.pass();
        self.ui.pointer_button(false);
        self.settle();
    }

    fn key(&mut self, name: &str, text: Option<&str>) {
        self.ui.key(Key {
            name: name.into(),
            text: text.map(Into::into),
            ctrl: false,
            shift: false,
            alt: false,
        });
        self.settle();
    }

    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            let t = c.to_string();
            let name = if c == ' ' {
                "space".to_string()
            } else {
                t.clone()
            };
            self.key(&name, Some(&t));
        }
    }

    /// The first point across the panel (every `step` px) where a click makes `hit` true;
    /// after every other click the state is put back (a click on another tab, a slider…).
    fn sweep(
        &mut self,
        step: f32,
        mut hit: impl FnMut(&mut Harness) -> bool,
    ) -> Option<(f32, f32)> {
        let clean = self.s.clone();
        let p = layout::regions(W, H, Workspace::Draw).panel;
        if std::env::var_os("PP_B4Q_DEBUG").is_some() {
            eprintln!("panel {p:?}");
        }
        let mut y = p.y + 4.0;
        while y < p.bottom() - 4.0 {
            let mut x = p.x + 4.0;
            while x < p.right() - 4.0 {
                self.click(x, y);
                if std::env::var_os("PP_B4Q_DEBUG").is_some() {
                    eprintln!(
                        "click {x},{y}: overlay {} typing {} cat {:?} brush {} tab {:?} ws {:?}",
                        self.ui.overlay_open(),
                        self.ui.typing(),
                        self.s.panel.picker.category,
                        self.s.brush_id,
                        self.s.panel_tab,
                        self.s.workspace
                    );
                }
                if hit(self) {
                    return Some((x, y));
                }
                if self.ui.overlay_open() {
                    self.key("Escape", None);
                }
                self.s = clean.clone();
                self.pass();
                x += step;
            }
            y += step;
        }
        None
    }
}

fn save(name: &str, v: &serde_json::Value) {
    if let Some(d) = std::env::var_os("PP_QA_OUT") {
        let d = std::path::PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), serde_json::to_string_pretty(v).unwrap()).unwrap();
    }
    eprintln!("{name}: {v}");
}

fn home_is_temporary() {
    let home = std::env::var_os("KRAYUMI_HOME").expect("KRAYUMI_HOME: an empty temp dir");
    assert!(
        scratch_home(std::path::Path::new(&home)),
        "a scratch KRAYUMI_HOME"
    );
}

/// Search, then the first brush found: where they are, for the windowed runs.
#[test]
#[ignore = "needs a GPU and an empty KRAYUMI_HOME"]
fn where_to_click() {
    home_is_temporary();
    let Some(mut h) = Harness::new() else { return };
    let search = h.sweep(6.0, |h| h.ui.typing());
    let Some(search) = search else {
        panic!("no search field in the Brushes tab (Draw)");
    };
    h.key("Escape", None);
    let mut found = Vec::new();
    for q in [
        "oil",
        "impasto",
        "fur",
        "water",
        "airbrush",
        "2b",
        "knife",
        "dirty",
        "splatter",
        "liner",
        "oil brush",
        "surface sketch",
        "wet line",
        "dirty knife",
        "gouache",
        "diffuser",
    ] {
        h.s = {
            let mut s = State::demo();
            s.workspace = Workspace::Draw;
            s
        };
        h.settle();
        h.click(search.0, search.1);
        assert!(h.ui.typing(), "the search takes typing");
        h.typed(q);
        h.key("Escape", None);
        let first = brushes::search(q)
            .first()
            .map(|b| b.id.to_string())
            .unwrap_or_default();
        let was = h.s.brush_id.clone();
        let at = h.sweep(8.0, |h| h.s.brush_id != was);
        let picked = h.s.brush_id.clone();
        found.push(serde_json::json!({"query": q, "at": at, "picked": picked,
            "firstFound": first,
            "matches": picked.is_empty() || brushes::search(q).iter().any(|b| b.id == picked)}));
    }
    let r = serde_json::json!({"window": [W, H], "search": search, "picks": found});
    save("b4q-where.json", &r);
    for f in r["picks"].as_array().unwrap() {
        assert!(f["at"].is_array(), "no brush found for {}", f["query"]);
        assert_eq!(f["matches"], true, "{f}");
    }
}

/// `]` and `[` as the current app: ×1.25 and ÷1.25, kept to two decimals, ¼× to the largest.
#[test]
#[ignore = "needs a GPU and an empty KRAYUMI_HOME"]
fn size_keys_step_as_the_current_app() {
    home_is_temporary();
    let Some(mut h) = Harness::new() else { return };
    // the pointer over the canvas (keys go to the canvas there)
    let c = layout::regions(W, H, Workspace::Draw).canvas;
    h.ui.pointer_moved(c.x + c.w / 2.0, c.y + c.h / 2.0);
    h.settle();
    let mut seen = vec![h.s.brush_scale];
    for _ in 0..40 {
        h.key("bracketright", Some("]"));
        seen.push(h.s.brush_scale);
    }
    let top = *seen.last().unwrap();
    for _ in 0..40 {
        h.key("bracketleft", Some("["));
        seen.push(h.s.brush_scale);
    }
    let bottom = *seen.last().unwrap();
    // the current app's: +(size * 1.25).toFixed(2), Math.min(maxBrushSize, …)
    let mut want = vec![1.0f64];
    for _ in 0..40 {
        // (toFixed(2): an exact half goes up, as 11.625 → 11.63)
        let v = (want.last().unwrap() * 1.25 * 100.0).round() / 100.0;
        want.push(v.min(64.0));
    }
    for _ in 0..40 {
        let v = (want.last().unwrap() / 1.25 * 100.0).round() / 100.0;
        want.push(v.max(0.25));
    }
    let off: Vec<_> = seen
        .iter()
        .zip(&want)
        .enumerate()
        .filter(|(_, (a, b))| (**a as f64 - **b).abs() > 0.006)
        .map(|(i, (a, b))| format!("#{i}: {a} vs {b}"))
        .collect();
    save(
        "b4q-size-keys.json",
        &serde_json::json!({"seen": seen, "top": top, "bottom": bottom, "off": off}),
    );
    assert_eq!(top, 64.0, "] reaches 6400 %");
    assert_eq!(bottom, 0.25, "[ reaches 25 %");
    assert!(off.is_empty(), "{off:?}");
}

/// The star keeps a favourite; Favourites lists it; Recent has what was picked.
#[test]
#[ignore = "needs a GPU and an empty KRAYUMI_HOME"]
fn the_star_and_picking_change_favourites_and_recent() {
    home_is_temporary();
    let Some(mut h) = Harness::new() else { return };
    let before = h.s.settings.favourite_brushes.clone();
    let star = h.sweep(6.0, |h| h.s.settings.favourite_brushes != before);
    let fav = h.s.settings.favourite_brushes.clone();
    let was = h.s.brush_id.clone();
    let pick = h.sweep(8.0, |h| h.s.brush_id != was);
    let r = serde_json::json!({"star": star, "favourites": fav, "pick": pick,
        "picked": h.s.brush_id, "recent": h.s.settings.recent_brushes});
    save("b4q-star.json", &r);
    assert!(
        star.is_some() && fav.len() == before.len() + 1,
        "a star makes a favourite: {r}"
    );
    assert!(pick.is_some(), "a tile picks its brush");
    assert_eq!(
        h.s.settings.recent_brushes.first(),
        Some(&h.s.brush_id),
        "{r}"
    );
}

/// A KRAYUMI_HOME made for the run: under /tmp or a `target/` folder, never the user's own.
fn scratch_home(p: &std::path::Path) -> bool {
    p.starts_with("/tmp") || p.components().any(|c| c.as_os_str() == "target")
}
