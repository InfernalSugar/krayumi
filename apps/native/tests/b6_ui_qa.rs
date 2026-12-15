//! QA for Phase 7 batch 6 through the interface (the shell built each pass, keys sent as the
//! window sends them): every tool's key picks it in every workspace (the current app's
//! `shortcuts.ts`: B E G F M W V K S J Shift+G P I T, and U, which here is the Shape tool's),
//! and the new shortcuts ask for their actions (Ctrl+Shift+I invert, Ctrl+J copy to a new
//! layer, Ctrl+U adjust).
//!
//! ```sh
//! PP_QA_OUT=target/b6qa/out env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b6_ui_qa
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use krayumi_gpu::{Error, Gpu, Renderer2d};
use krayumi_native::shell;
use krayumi_native::state::{Action, State, Tool, Workspace};
use krayumi_ui::ui::{Key, Ui};
use serde_json::json;

const W: f32 = 1280.0;
const H: f32 = 800.0;

struct Harness {
    r: Renderer2d,
    ui: Ui,
    s: State,
    _gpu: Gpu,
    /// the actions asked for in the last pass
    asked: Vec<Action>,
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
            asked: Vec::new(),
        };
        h.ui.pointer_moved(640.0, 400.0);
        for _ in 0..3 {
            h.pass();
        }
        Some(h)
    }

    fn pass(&mut self) {
        let s = &mut self.s;
        self.ui.pass(&mut self.r, W, H, |f| {
            shell::build(f, s, W, H);
        });
        self.asked = std::mem::take(&mut self.s.actions);
    }

    fn key(&mut self, name: &str, text: Option<&str>, ctrl: bool, shift: bool) {
        self.ui.key(Key {
            name: name.into(),
            text: text.map(Into::into),
            ctrl,
            shift,
            alt: false,
        });
        self.pass();
    }
}

#[test]
fn every_tools_key_in_every_workspace_and_the_new_shortcuts() {
    let Some(mut h) = Harness::new() else { return };
    // (the current app's keys; U is the native Shape tool's, Measure has none)
    let keys: [(&str, &str, bool, Tool); 15] = [
        ("b", "b", false, Tool::Brush),
        ("e", "e", false, Tool::Eraser),
        ("g", "g", false, Tool::Fill),
        ("f", "f", false, Tool::Lasso),
        ("m", "m", false, Tool::Select),
        ("w", "w", false, Tool::Wand),
        ("v", "v", false, Tool::Transform),
        ("k", "k", false, Tool::Liquify),
        ("s", "s", false, Tool::Smudge),
        ("j", "j", false, Tool::Clone),
        ("g", "G", true, Tool::Gradient),
        ("p", "p", false, Tool::Pen),
        ("i", "i", false, Tool::Eyedropper),
        ("t", "t", false, Tool::Text),
        ("u", "u", false, Tool::Shape),
    ];
    let mut bad = Vec::new();
    let mut rows = Vec::new();
    // (Review has no tool column and takes no drawing on the canvas: no tool keys there)
    for ws in [Workspace::Draw, Workspace::Colour, Workspace::Animate] {
        h.s.workspace = ws;
        h.pass();
        for (name, text, shift, want) in keys {
            // (from another tool first, so the key's own pick shows)
            h.s.tool = if want == Tool::Brush {
                Tool::Eraser
            } else {
                Tool::Brush
            };
            h.pass();
            h.key(name, Some(text), false, shift);
            h.pass();
            let got = h.s.tool;
            rows.push(json!({"workspace": format!("{ws:?}"), "key": if shift {format!("Shift+{name}")} else {name.to_string()},
                "want": format!("{want:?}"), "got": format!("{got:?}")}));
            if got != want {
                bad.push(rows.last().unwrap().clone());
            }
            // (Escape between: a tool's own state, e.g. Transform's box, let go)
            h.key("Escape", None, false, false);
        }
        // L: the current app's Lasso select
        h.s.tool = Tool::Brush;
        h.pass();
        h.key("l", Some("l"), false, false);
        rows.push(json!({"workspace": format!("{ws:?}"), "key": "l", "want": "Lasso select (current app)", "got": format!("{:?}", h.s.tool)}));
    }
    // the new shortcuts' actions
    h.s.workspace = Workspace::Draw;
    h.s.tool = Tool::Brush;
    h.pass();
    let mut asked = serde_json::Map::new();
    for (label, name, text, ctrl, shift) in [
        ("Ctrl+Shift+I", "i", "I", true, true),
        ("Ctrl+J", "j", "j", true, false),
        ("Ctrl+U", "u", "u", true, false),
    ] {
        h.key(name, Some(text), ctrl, shift);
        let a: Vec<String> = h.asked.iter().map(|a| format!("{a:?}")).collect();
        asked.insert(label.into(), json!(a));
        h.pass();
    }
    let res = json!({"tools": rows, "differ": bad, "shortcuts": asked});
    let out = std::env::var_os("PP_QA_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&out);
    let _ = std::fs::write(
        out.join("b6-keys.json"),
        serde_json::to_string_pretty(&res).unwrap(),
    );
    eprintln!(
        "{}",
        serde_json::to_string_pretty(&res["shortcuts"]).unwrap()
    );
    eprintln!(
        "differ: {}",
        serde_json::to_string_pretty(&res["differ"]).unwrap()
    );
    assert!(bad.is_empty(), "keys that didn't pick their tool: {bad:?}");
    let has = |k: &str, want: &str| {
        asked[k]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a.as_str().unwrap().contains(want))
    };
    assert!(has("Ctrl+Shift+I", "Invert selection"), "{asked:?}");
    assert!(has("Ctrl+J", "Copy to a new layer"), "{asked:?}");
    assert!(has("Ctrl+U", "Adjust the layer"), "{asked:?}");
}
