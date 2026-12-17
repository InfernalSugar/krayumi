//! Running a script (#404, `crate::scripts`): the project as the script sees it, the run in
//! the sandbox, then its changes made, all one undo step.

use super::Engine;
use crate::scripts::{Layer, Op, RUN, Snapshot};
use crate::state::{Action, State};

/// What the project is, for a script: its layers (top first), the active one, the frames.
pub fn snapshot(e: &Engine, s: &State) -> Snapshot {
    Snapshot {
        layers: e
            .painter
            .layers()
            .iter()
            .rev()
            .map(|l| Layer {
                id: l.id,
                name: l.props.name.clone(),
                opacity: l.props.opacity,
                visible: l.props.visible,
            })
            .collect(),
        active: e.painter.active_layer(),
        frame: s.frame,
        frames: s.frames.max(1),
    }
}

/// `Script: run <file>`: runs that script. Whether it was this action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(file) = name.strip_prefix(RUN) else {
        return false;
    };
    if s.settings.plugins_all_off {
        s.project.note =
            "Scripts are off while every plugin is turned off (Settings › Plugins).".into();
        return true;
    }
    if s.together.live() {
        s.project.note = "Scripts don't run while drawing together.".into();
        return true;
    }
    // (a script in the folder, or an action plugin switched on: #404)
    let plugin = file.strip_prefix(crate::plugins::ACTION_RUN);
    let found = if plugin.is_some() {
        crate::plugins::action_scripts(&s.settings)
            .into_iter()
            .find(|x| x.file == file)
    } else {
        crate::scripts::list().into_iter().find(|x| x.file == file)
    };
    let Some(script) = found else {
        s.project.note = if plugin.is_some() {
            "That plugin is off or was removed (Settings › Plugins).".into()
        } else {
            format!("The script {file} isn't in the scripts folder any more.")
        };
        crate::scripts::refresh();
        return true;
    };
    let snap = snapshot(e, s);
    crate::crash::note(format!("script: {}", script.menu));
    // (an action plugin: safe mode knows which one, if Krayumi closes in it)
    if let Some(id) = plugin {
        crate::plugins::running(id);
        crate::shell::tour::did(s, "plugin:action-ran");
    }
    let ran = crate::scripts::run(&script.code, &snap);
    if plugin.is_some() {
        crate::plugins::done_running();
    }
    let out = match ran {
        Ok(o) => o,
        Err(why) => {
            s.project.note = format!("{} stopped: {why}. Nothing was changed.", script.menu);
            return true;
        }
    };
    let changed = make(e, s, &out.ops);
    s.scripts_run += 1;
    let said = out.said.join(" ");
    s.project.note = match (said.is_empty(), changed) {
        (false, _) => format!("{}: {said}", script.menu),
        (true, 0) => format!("{} ran: nothing to change.", script.menu),
        (true, n) => format!(
            "{} ran: {n} change{}.",
            script.menu,
            if n == 1 { "" } else { "s" }
        ),
    };
    true
}

/// A script's changes made: layer changes as one undo step, frames and actions after.
fn make(e: &mut Engine, s: &mut State, ops: &[Op]) -> usize {
    let mut first = true;
    let mut n = 0;
    for op in ops {
        let id = match op {
            Op::Rename(id, _) | Op::Opacity(id, _) | Op::Visible(id, _) => *id,
            Op::Frame(f) => {
                s.actions.push(Action::GoToFrame(*f));
                n += 1;
                continue;
            }
            Op::Act(name) => {
                s.actions.push(Action::Other(name.clone()));
                n += 1;
                continue;
            }
        };
        let Some(l) = e.painter.layers().iter().find(|l| l.id == id) else {
            continue;
        };
        let mut p = l.props.clone();
        match op {
            Op::Rename(_, name) => p.name = name.clone(),
            Op::Opacity(_, v) => p.opacity = *v,
            Op::Visible(_, on) => p.visible = *on,
            Op::Frame(_) | Op::Act(_) => {}
        }
        if p == l.props {
            continue;
        }
        if e.painter.set_layer_props(id, p, true) {
            if !first {
                e.painter.join_last_edits();
            }
            first = false;
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_action_plugin_shows_every_layer() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 48);
        e.tick(&mut s, std::time::Instant::now());
        let id = e.painter.layers()[0].id;
        let mut p = e.painter.layers()[0].props.clone();
        p.visible = false;
        p.opacity = 0.4;
        assert!(e.painter.set_layer_props(id, p, true));
        let out =
            crate::scripts::run(krayumi_plugins::SAMPLE_ACTION_CODE, &snapshot(&e, &s)).unwrap();
        assert!(make(&mut e, &mut s, &out.ops) >= 1);
        let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
        assert!(
            l.props.visible && l.props.opacity > 0.99,
            "{:?}",
            l.props.opacity
        );
        assert!(out.said.join(" ").contains("Showed"), "{:?}", out.said);
    }

    #[test]
    fn a_script_renames_layers_as_one_undo_step() {
        let _one = crate::scripts::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!(
            "krayumi-scripts-engine-test-{}",
            std::process::id()
        ));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        crate::scripts::refresh();
        crate::scripts::install_sample().unwrap();
        let mut s = State::demo();
        let mut e = Engine::new(64, 48);
        e.tick(&mut s, std::time::Instant::now());
        let names = |e: &Engine| -> Vec<String> {
            e.painter
                .layers()
                .iter()
                .rev()
                .map(|l| l.props.name.clone())
                .collect()
        };
        let before = names(&e);
        assert!(!before.is_empty());
        let run = format!("{RUN}{}", crate::scripts::SAMPLE_FILE);
        assert!(apply(&mut e, &mut s, &run));
        let after = names(&e);
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            assert_eq!(a, &format!("{}. {b}", i + 1));
        }
        assert!(s.project.note.contains("Numbered"), "{}", s.project.note);
        assert_eq!(s.scripts_run, 1);
        // one undo step takes every rename back
        e.apply(&mut s, &Action::Undo);
        assert_eq!(names(&e), before);
        // every plugin off: scripts don't run
        s.settings.plugins_all_off = true;
        assert!(apply(&mut e, &mut s, &run));
        assert_eq!(names(&e), before);
        assert_eq!(s.scripts_run, 1);
        s.settings.plugins_all_off = false;
        // a script with a mistake changes nothing
        std::fs::write(
            crate::scripts::dir().join("broken.rhai"),
            "rename_layer(1, \"x\"); let = ;",
        )
        .unwrap();
        crate::scripts::refresh();
        assert!(apply(&mut e, &mut s, &format!("{RUN}broken")));
        assert_eq!(names(&e), before);
        assert!(s.project.note.contains("Nothing was changed"));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        crate::scripts::refresh();
        let _ = std::fs::remove_dir_all(home);
    }
}
