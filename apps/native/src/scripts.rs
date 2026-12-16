//! Scripts (#404): short programs in Rhai (`.rhai` files in [`dir`]) that change the
//! project through a small, safe set of commands. Each script is an item in the File
//! menu's Scripts list (its first line can name it: `// menu: Number the layers`).
//!
//! The sandbox: a script can only read the layers and frames it's given and ask for
//! changes ([`Op`]); it can't open files, go online, load other code (no modules, no
//! `eval`), or run for long (an operation limit and a time limit stop it). Nothing it asks
//! for is done until it has finished without an error, and everything it changed is one
//! undo step. Scripts don't run while drawing together, nor while every plugin is turned
//! off (Settings › Plugins).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rhai::{Dynamic, Engine, EvalAltResult, INT};

/// The file extension of a script.
pub const EXTENSION: &str = "rhai";
/// The most a script file may be.
pub const MAX_FILE: u64 = 256 * 1024;
/// How long a script may run.
pub const TOO_LONG: Duration = Duration::from_secs(2);
/// The most steps a script may take.
const MAX_OPERATIONS: u64 = 5_000_000;
/// The most changes one run may ask for.
pub const MAX_OPS: usize = 10_000;

/// Where scripts are kept.
pub fn dir() -> PathBuf {
    crate::paths::scripts_dir()
}

/// A script found in [`dir`].
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// its file's name without the extension (how it's run: [`RUN`] + this)
    pub file: String,
    /// what the menu calls it (its `// menu:` line, else the file's name)
    pub menu: String,
    pub code: String,
}

/// The action that runs a script: this, then its file's name.
pub const RUN: &str = "Script: run ";

/// (tests that change the scripts folder: one at a time, the list being kept for all)
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// The scripts, read once and kept (read again after one is added).
static FOUND: Mutex<Option<Vec<Script>>> = Mutex::new(None);

/// The scripts in [`dir`], by menu name.
pub fn list() -> Vec<Script> {
    let Ok(mut g) = FOUND.lock() else {
        return Vec::new();
    };
    g.get_or_insert_with(|| read_dir(&dir())).clone()
}

/// Read the folder again (a script added or changed).
pub fn refresh() {
    if let Ok(mut g) = FOUND.lock() {
        *g = None;
    }
}

fn read_dir(d: &std::path::Path) -> Vec<Script> {
    let mut out: Vec<Script> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() <= MAX_FILE))
        .filter_map(|p| {
            let code = std::fs::read_to_string(&p).ok()?;
            let file = p.file_stem()?.to_string_lossy().into_owned();
            Some(Script {
                menu: menu_name(&code).unwrap_or_else(|| file.clone()),
                file,
                code,
            })
        })
        .collect();
    out.sort_by_key(|s| s.menu.to_lowercase());
    out
}

/// A script's `// menu: …` line, among its first lines.
pub fn menu_name(code: &str) -> Option<String> {
    code.lines()
        .take(5)
        .filter_map(|l| l.trim().strip_prefix("//"))
        .filter_map(|l| l.trim().strip_prefix("menu:"))
        .map(|n| n.trim().chars().take(60).collect::<String>())
        .find(|n| !n.is_empty())
}

/// Krayumi's sample script.
pub const SAMPLE: &str = include_str!("../assets/scripts/number-layers.rhai");
/// Its file's name.
pub const SAMPLE_FILE: &str = "number-layers";

/// Puts the sample script in the scripts folder.
pub fn install_sample() -> Result<Script, String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    crate::paths::write_atomic(
        &d.join(format!("{SAMPLE_FILE}.{EXTENSION}")),
        SAMPLE.as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    refresh();
    list()
        .into_iter()
        .find(|s| s.file == SAMPLE_FILE)
        .ok_or_else(|| "it couldn't be read back".to_string())
}

/// A layer as a script sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    /// 0–1
    pub opacity: f32,
    pub visible: bool,
}

/// What a script is given: the layers (top first), the active one, the frame on show (from
/// 0) and how many there are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub layers: Vec<Layer>,
    pub active: u32,
    pub frame: u32,
    pub frames: u32,
}

/// A change a script asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Rename(u32, String),
    Opacity(u32, f32),
    Visible(u32, bool),
    /// go to this frame (from 0)
    Frame(u32),
    /// one of the app's actions, by name (as recorded actions and Help's previews use)
    Act(String),
}

/// How a run went: the changes asked for, and what it printed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub ops: Vec<Op>,
    pub said: Vec<String>,
}

#[derive(Default)]
struct Run {
    snap: Snapshot,
    out: Outcome,
}

/// Runs `code` on `snap` in the sandbox. Its changes come back to be made (none if it
/// failed); an error says what went wrong, and where.
pub fn run(code: &str, snap: &Snapshot) -> Result<Outcome, String> {
    let st = Rc::new(RefCell::new(Run {
        snap: snap.clone(),
        out: Outcome::default(),
    }));
    let mut engine = Engine::new();
    engine
        .set_max_operations(MAX_OPERATIONS)
        .set_max_call_levels(32)
        .set_max_expr_depths(64, 32)
        .set_max_string_size(10_000)
        .set_max_array_size(10_000)
        .set_max_map_size(1_000)
        .disable_symbol("eval");
    let started = Instant::now();
    engine.on_progress(move |_| (started.elapsed() > TOO_LONG).then_some(Dynamic::UNIT));
    let said = st.clone();
    engine.on_print(move |t| {
        let mut r = said.borrow_mut();
        if r.out.said.len() < 100 {
            r.out.said.push(t.chars().take(300).collect());
        }
    });
    engine.on_debug(|_, _, _| {});
    register(&mut engine, &st);
    engine.run(code).map_err(|e| match *e {
        EvalAltResult::ErrorTooManyOperations(..) => "it ran too long".to_string(),
        EvalAltResult::ErrorTerminated(..) => {
            format!("it ran longer than {} s", TOO_LONG.as_secs())
        }
        e => e.to_string(),
    })?;
    let out = st.borrow().out.clone();
    if out.ops.len() > MAX_OPS {
        return Err(format!("it asked for more than {MAX_OPS} changes"));
    }
    Ok(out)
}

fn layer_map(l: &Layer) -> rhai::Map {
    let mut m = rhai::Map::new();
    m.insert("id".into(), Dynamic::from(l.id as INT));
    m.insert("name".into(), Dynamic::from(l.name.clone()));
    m.insert(
        "opacity".into(),
        Dynamic::from((l.opacity * 100.0).round() as INT),
    );
    m.insert("visible".into(), Dynamic::from(l.visible));
    m
}

fn bad(text: String) -> Box<EvalAltResult> {
    text.into()
}

/// The commands a script has.
fn register(engine: &mut Engine, st: &Rc<RefCell<Run>>) {
    // what's there
    let r = st.clone();
    engine.register_fn("layers", move || -> rhai::Array {
        r.borrow()
            .snap
            .layers
            .iter()
            .map(|l| Dynamic::from(layer_map(l)))
            .collect()
    });
    let r = st.clone();
    engine.register_fn("active_layer", move || -> INT {
        r.borrow().snap.active as INT
    });
    let r = st.clone();
    engine.register_fn("frame", move || -> INT { r.borrow().snap.frame as INT + 1 });
    let r = st.clone();
    engine.register_fn("frames", move || -> INT { r.borrow().snap.frames as INT });
    // changes (each seen by the commands after it)
    let r = st.clone();
    engine.register_fn(
        "rename_layer",
        move |id: INT, name: &str| -> Result<(), Box<EvalAltResult>> {
            let mut g = r.borrow_mut();
            let name: String = name.trim().chars().take(60).collect();
            if name.is_empty() {
                return Err(bad("a layer's name can't be empty".into()));
            }
            let l = find(&mut g.snap, id)?;
            l.name = name.clone();
            let id = l.id;
            g.out.ops.push(Op::Rename(id, name));
            Ok(())
        },
    );
    for float in [false, true] {
        let r = st.clone();
        let set = move |id: INT, pct: f64| -> Result<(), Box<EvalAltResult>> {
            let mut g = r.borrow_mut();
            let v = (pct as f32 / 100.0).clamp(0.0, 1.0);
            let l = find(&mut g.snap, id)?;
            l.opacity = v;
            let id = l.id;
            g.out.ops.push(Op::Opacity(id, v));
            Ok(())
        };
        if float {
            engine.register_fn("set_opacity", set);
        } else {
            engine.register_fn("set_opacity", move |id: INT, pct: INT| set(id, pct as f64));
        }
    }
    let r = st.clone();
    engine.register_fn(
        "show_layer",
        move |id: INT, on: bool| -> Result<(), Box<EvalAltResult>> {
            let mut g = r.borrow_mut();
            let l = find(&mut g.snap, id)?;
            l.visible = on;
            let id = l.id;
            g.out.ops.push(Op::Visible(id, on));
            Ok(())
        },
    );
    let r = st.clone();
    engine.register_fn(
        "go_to_frame",
        move |n: INT| -> Result<(), Box<EvalAltResult>> {
            let mut g = r.borrow_mut();
            if n < 1 || n > g.snap.frames as INT {
                return Err(bad(format!(
                    "frame {n} isn't there (1 to {})",
                    g.snap.frames
                )));
            }
            g.snap.frame = (n - 1) as u32;
            g.out.ops.push(Op::Frame((n - 1) as u32));
            Ok(())
        },
    );
    let r = st.clone();
    engine.register_fn("act", move |name: &str| -> Result<(), Box<EvalAltResult>> {
        let name = name.trim();
        if name.is_empty() || name.len() > 200 {
            return Err(bad("act needs an action's name".into()));
        }
        // (a script can't start another script, or quit the app)
        if name.starts_with(RUN.trim_end()) || name == "Quit" {
            return Err(bad(format!("a script can't do \"{name}\"")));
        }
        r.borrow_mut().out.ops.push(Op::Act(name.to_string()));
        Ok(())
    });
}

fn find(snap: &mut Snapshot, id: INT) -> Result<&mut Layer, Box<EvalAltResult>> {
    snap.layers
        .iter_mut()
        .find(|l| l.id as INT == id)
        .ok_or_else(|| bad(format!("there's no layer {id}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        Snapshot {
            layers: vec![
                Layer {
                    id: 7,
                    name: "Ink".into(),
                    opacity: 1.0,
                    visible: true,
                },
                Layer {
                    id: 3,
                    name: "Sketch".into(),
                    opacity: 0.5,
                    visible: true,
                },
            ],
            active: 7,
            frame: 0,
            frames: 12,
        }
    }

    #[test]
    fn the_sample_numbers_the_layers_and_says_so() {
        assert_eq!(menu_name(SAMPLE).as_deref(), Some("Number the layers"));
        let out = run(SAMPLE, &snap()).unwrap();
        assert_eq!(
            out.ops,
            [
                Op::Rename(7, "1. Ink".into()),
                Op::Rename(3, "2. Sketch".into())
            ]
        );
        assert_eq!(out.said, ["Numbered 2 layers."]);
    }

    #[test]
    fn a_script_reads_the_project_and_asks_for_changes() {
        let code = r#"
            for l in layers() {
                if l.opacity < 100 { set_opacity(l.id, 25.5); show_layer(l.id, false); }
            }
            set_opacity(active_layer(), 80);
            go_to_frame(frames());
            act("Extend frame");
            print(`${frame()}`);
        "#;
        let out = run(code, &snap()).unwrap();
        assert_eq!(
            out.ops,
            [
                Op::Opacity(3, 0.255),
                Op::Visible(3, false),
                Op::Opacity(7, 0.8),
                Op::Frame(11),
                Op::Act("Extend frame".into()),
            ]
        );
        assert_eq!(out.said, ["12"]);
    }

    #[test]
    fn the_sandbox_stops_what_a_script_mustnt_do() {
        // a mistake: nothing is done, and it says where
        assert!(run("rename_layer(99, \"x\");", &snap()).is_err());
        assert!(run("go_to_frame(13);", &snap()).is_err());
        assert!(run("let x = ;", &snap()).is_err());
        // no other code, no files: there's nothing to load them with
        assert!(run(r#"eval("1")"#, &snap()).is_err());
        assert!(run(r#"import "x" as y;"#, &snap()).is_err());
        assert!(run(r#"open_file("/etc/passwd")"#, &snap()).is_err());
        // no running forever
        let e = run("loop { }", &snap()).unwrap_err();
        assert!(e.contains("too long") || e.contains("longer"), "{e}");
        // no starting scripts or quitting
        assert!(run(r#"act("Script: run other")"#, &snap()).is_err());
        assert!(run(r#"act("Quit")"#, &snap()).is_err());
    }

    #[test]
    fn scripts_are_found_by_their_menu_names() {
        let _one = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home =
            std::env::temp_dir().join(format!("krayumi-scripts-test-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        refresh();
        assert!(list().is_empty());
        let s = install_sample().unwrap();
        assert_eq!(s.menu, "Number the layers");
        std::fs::write(dir().join("plain.rhai"), "print(1);").unwrap();
        std::fs::write(dir().join("notes.txt"), "not a script").unwrap();
        refresh();
        let names: Vec<String> = list().into_iter().map(|s| s.menu).collect();
        assert_eq!(names, ["Number the layers", "plain"]);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        refresh();
        let _ = std::fs::remove_dir_all(home);
    }
}
