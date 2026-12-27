//! Settings › Plugins (#970): add a plugin (a `.krayumi-plugin` file, or Krayumi's
//! sample), switch each on (its permissions shown and allowed first) or off, and remove it.
//! A filter plugin switched on shows under Adjust › Filters › Your plugins; an action
//! plugin (#404) in File › Scripts.

use std::cell::RefCell;

use krayumi_ui::ui::{Frame, Kind};

use super::kit;
use crate::settings::Settings;

/// Settings' section.
pub const SECTION: &str = "Plugins";

/// The section's own state, between frames (the window's thread only).
#[derive(Default)]
struct Here {
    /// the file dialog asked for a plugin
    asked: Option<super::dialog::Asked>,
    /// the plugin whose permissions are being asked (its id)
    asking: Option<String>,
    /// how the last add went
    note: String,
    /// what was switched on or added, for practice (taken by [`take_did`])
    did: Vec<&'static str>,
}

thread_local! {
    static HERE: RefCell<Here> = RefCell::new(Here::default());
}

/// Practice's events since last asked ("plugin:on", "plugin:added", "plugin:all-off").
pub fn take_did() -> Vec<&'static str> {
    HERE.with(|h| std::mem::take(&mut h.borrow_mut().did))
}

pub fn section(f: &mut Frame, st: &mut Settings) {
    let t = f.theme();
    HERE.with(|h| {
        let mut h = h.borrow_mut();
        // a file picked: added (switched off)
        if let Some(answer) = h.asked.as_ref().and_then(|a| a.answer()) {
            h.asked = None;
            if let Some(path) = answer {
                let read = std::fs::metadata(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|m| {
                        if m.len() as usize > krayumi_plugins::MAX_FILE {
                            Err("too big for a plugin (over 1 MB)".to_string())
                        } else {
                            std::fs::read(&path).map_err(|e| e.to_string())
                        }
                    });
                h.note = match read.and_then(|b| crate::plugins::install(&b, st)) {
                    Ok(p) => {
                        h.did.push("plugin:added");
                        format!(
                            "Added {}. It's off: switch it on below to use it.",
                            p.manifest.name
                        )
                    }
                    Err(e) => format!("That plugin couldn't be added: {e}."),
                };
            }
        }
    });
    kit::text(
        f,
        "Plugins add filters and actions made by others. A plugin does nothing until you switch it on, and it asks first for what it needs. It runs in a sandbox: it can't open your files or go online, and a plugin that fails or hangs is switched off without taking your work with it.",
        13.0,
        kit::subtle(),
        400,
    );
    let _ = f.alloc(0.0, 8.0);
    // every plugin off at once (Restricted mode); safe mode switched it on after a crash
    if let Some(name) = crate::plugins::safe_mode_reason()
        && st.plugins_all_off
    {
        kit::text(
            f,
            &format!(
                "Safe mode: Krayumi closed while {name} was running, so every plugin is off. Switch them back on below when you're ready, or remove that one."
            ),
            13.0,
            t.ink,
            600,
        );
    }
    let mut all_off = st.plugins_all_off;
    if f.toggle(
        "dialog/settings/plugins-all-off",
        "Turn every plugin off",
        &mut all_off,
    )
    .changed
    {
        crate::plugins::set_all_off(all_off, st);
        crate::settings::save(st);
        if all_off {
            HERE.with(|h| h.borrow_mut().did.push("plugin:all-off"));
        }
    }
    if st.plugins_all_off {
        kit::text(
            f,
            "Every plugin is off: nothing they add is offered. Each one's own switch is kept for when you turn them back on.",
            12.0,
            kit::subtle(),
            400,
        );
    }
    let _ = f.alloc(0.0, 8.0);
    let row = f.alloc(0.0, 44.0);
    let mut x = row.x;
    for (key, text) in [
        ("dialog/settings/plugins-add", "Add a plugin…"),
        ("dialog/settings/plugins-sample", "Add the sample"),
        (
            "dialog/settings/plugins-sample-action",
            "Add the sample action",
        ),
    ] {
        let pw = kit::pill_width(f, text);
        if kit::pill(
            f,
            key,
            krayumi_ui::ui::Rect::new(x, row.y, pw, 44.0),
            text,
            Kind::Secondary,
            true,
        ) {
            HERE.with(|h| {
                let mut h = h.borrow_mut();
                if key.ends_with("add") {
                    h.asked = Some(super::dialog::ask(super::dialog::Ask {
                        title: "Add a plugin".into(),
                        save: false,
                        name: None,
                        filters: vec![(
                            "Krayumi plugins".into(),
                            vec![format!("*.{}", crate::plugins::EXTENSION)],
                        )],
                    }));
                } else {
                    let added = if key.ends_with("action") {
                        crate::plugins::install_sample_action(st)
                    } else {
                        crate::plugins::install_sample(st)
                    };
                    h.note = match added {
                        Ok(p) => {
                            h.did.push("plugin:added");
                            format!(
                                "Added {}. It's off: switch it on below to use it.",
                                p.manifest.name
                            )
                        }
                        Err(e) => format!("The sample couldn't be added: {e}."),
                    };
                }
            });
        }
        x += pw + 10.0;
    }
    let note = HERE.with(|h| h.borrow().note.clone());
    if !note.is_empty() {
        kit::text(f, &note, 12.0, kit::subtle(), 500);
    }
    let _ = f.alloc(0.0, 8.0);
    scripts_part(f, st);
    let _ = f.alloc(0.0, 8.0);
    let list = crate::plugins::installed();
    if list.is_empty() {
        kit::text(
            f,
            "No plugins yet. Add the samples to see how they work: a sepia tone under Adjust › Filters, and Show every layer in File › Scripts.",
            13.0,
            kit::subtle(),
            500,
        );
        return;
    }
    let mut changed = false;
    for p in &list {
        let m = &p.manifest;
        let id = m.id.clone();
        kit::text(
            f,
            &format!(
                "{}  ·  {}  ·  {}{}",
                m.name,
                if m.kind == krayumi_plugins::Kind::Action {
                    "action"
                } else {
                    "filter"
                },
                m.version,
                if m.author.is_empty() {
                    String::new()
                } else {
                    format!("  ·  by {}", m.author)
                }
            ),
            14.0,
            t.ink,
            600,
        );
        if !m.about.is_empty() {
            kit::text(f, &m.about, 12.0, kit::subtle(), 400);
        }
        // signed by its author (an update must be too), or not
        let signed = match &p.signer {
            Some(k) => format!(
                "Signed by its author (key {}): an update must be signed by them too.",
                krayumi_plugins::sign::short(k)
            ),
            None => "Not signed: only switch it on if you trust where it came from.".into(),
        };
        kit::text(f, &signed, 12.0, kit::subtle(), 400);
        let on = crate::plugins::is_on(p, st);
        let asking = HERE.with(|h| h.borrow().asking.as_deref() == Some(id.as_str()));
        if asking {
            // its permissions, asked before it's switched on
            kit::text(f, "It asks to:", 12.0, t.ink, 600);
            for perm in &m.permissions {
                kit::text(f, &format!("•  {}", perm.says()), 12.0, t.ink, 400);
            }
            let r = f.alloc(0.0, 44.0);
            let allow = "Allow and switch on";
            let aw = kit::pill_width(f, allow);
            if kit::pill(
                f,
                &format!("dialog/settings/plugin/{id}/allow"),
                krayumi_ui::ui::Rect::new(r.x, r.y, aw, 44.0),
                allow,
                Kind::Primary,
                true,
            ) {
                crate::plugins::switch_on(p, st);
                HERE.with(|h| {
                    let mut h = h.borrow_mut();
                    h.asking = None;
                    h.did.push("plugin:on");
                    h.note = if m.kind == krayumi_plugins::Kind::Action {
                        format!("{} is on: find it in File › Scripts.", m.name)
                    } else {
                        format!(
                            "{} is on: find it under Adjust › Filters › Your plugins.",
                            m.name
                        )
                    };
                });
                changed = true;
            }
            let nw = kit::pill_width(f, "Not now");
            if kit::pill(
                f,
                &format!("dialog/settings/plugin/{id}/not-now"),
                krayumi_ui::ui::Rect::new(r.x + aw + 10.0, r.y, nw, 44.0),
                "Not now",
                Kind::Ghost,
                true,
            ) {
                HERE.with(|h| h.borrow_mut().asking = None);
            }
        } else {
            let mut want = on;
            if f.toggle(&format!("dialog/settings/plugin/{id}/on"), "On", &mut want)
                .changed
            {
                if want {
                    // (asked first: switched on by "Allow and switch on")
                    HERE.with(|h| h.borrow_mut().asking = Some(id.clone()));
                } else {
                    crate::plugins::switch_off(&id, st);
                    changed = true;
                }
            }
            if f.button(
                &format!("dialog/settings/plugin/{id}/remove"),
                "Remove",
                Kind::Ghost,
            )
            .clicked
            {
                crate::plugins::remove(&id, st);
                changed = true;
            }
        }
        let _ = f.alloc(0.0, 10.0);
    }
    if changed {
        crate::settings::save(st);
    }
}

/// Scripts (#404): what they are, the sample, the folder they're kept in, and each one
/// found (run from File › Scripts).
fn scripts_part(f: &mut Frame, st: &mut Settings) {
    let t = f.theme();
    kit::text(f, "Scripts", 14.0, t.ink, 700);
    kit::text(
        f,
        "Scripts are short programs that change your project for you: rename, show, hide or fade layers, go to frames, and run the app's own commands. Put .rhai files in the scripts folder and they show in File › Scripts. A script can't open your files or go online, stops if it runs too long, and everything it changes is one step to undo.",
        12.0,
        kit::subtle(),
        400,
    );
    let row = f.alloc(0.0, 44.0);
    let mut x = row.x;
    for (key, text) in [
        ("dialog/settings/scripts-sample", "Add the sample script"),
        ("dialog/settings/scripts-folder", "Open the scripts folder"),
    ] {
        let pw = kit::pill_width(f, text);
        if kit::pill(
            f,
            key,
            krayumi_ui::ui::Rect::new(x, row.y, pw, 44.0),
            text,
            Kind::Secondary,
            !st.plugins_all_off,
        ) {
            HERE.with(|h| {
                let mut h = h.borrow_mut();
                if key.ends_with("sample") {
                    h.note = match crate::scripts::install_sample() {
                        Ok(sc) => {
                            h.did.push("script:added");
                            format!("Added {}: find it in File › Scripts.", sc.menu)
                        }
                        Err(e) => format!("The sample script couldn't be added: {e}."),
                    };
                } else {
                    let d = crate::scripts::dir();
                    let _ = std::fs::create_dir_all(&d);
                    crate::scripts::refresh();
                    crate::shell::engine::export::show_in_folder(&d.join(format!(
                        "{}.{}",
                        crate::scripts::SAMPLE_FILE,
                        crate::scripts::EXTENSION
                    )));
                }
            });
        }
        x += pw + 10.0;
    }
    let found = crate::scripts::list();
    let say = if st.plugins_all_off {
        "Scripts are off while every plugin is turned off.".to_string()
    } else if found.is_empty() {
        "No scripts yet.".to_string()
    } else {
        format!(
            "In File › Scripts: {}",
            found
                .iter()
                .map(|s| s.menu.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    kit::text(f, &say, 12.0, kit::subtle(), 500);
}
