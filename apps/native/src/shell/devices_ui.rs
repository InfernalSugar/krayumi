//! Game controllers and tablet pads on screen (S14-T09; the reading and mapping are
//! [`crate::devices`]):
//!
//! - **Settings › Input devices**: the devices seen, and for the one picked what each of
//!   its controls does. Add a control: press it on the device, then choose what it does
//!   (any action Keyboard shortcuts has, from a drop-down with a search). Reset puts the usual layout back.
//! - **The card**: what the device's buttons do, for a moment after it's used (Settings
//!   can turn that off), or until shown again by its own button (Back on a controller).

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::devices::map::{self, Mapping, SHOW_MAP};
use crate::devices::{Control, label};
use crate::settings::Settings;
use crate::shell::kit;
use crate::state::State;

/// Settings' section.
pub const SECTION: &str = "Input devices";

/// What's known of devices while the app runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Devices {
    /// the devices seen (name, a game controller), the first time each was
    pub seen: Vec<(String, bool)>,
    /// the device picked in Settings
    pub pick: usize,
    /// Settings waits for a control on the picked device
    pub waiting: bool,
    /// a control just added, its action being chosen (its index in the list)
    pub choosing: Option<usize>,
    /// its drop-down: what's typed to find an action, the row the arrow keys are on, and the
    /// control it was opened for (another's: it starts afresh)
    pub find: String,
    pub find_at: usize,
    pub find_for: Option<usize>,
    /// the device used last, and until when its card shows (None: hidden)
    pub last: Option<(String, bool)>,
    pub card_until: Option<Instant>,
    /// the card shown by its button: stays until that's pressed again
    pub card_pinned: bool,
    /// the pen tablets the window knows (name, USB ids), as it last said
    pub tablets: Vec<krayumi_window::TabletInfo>,
    /// Windows: Wintab asked for, and in use (false: the driver doesn't offer it)
    pub wintab_on: bool,
    /// a remote's dial mode, as last turned (#1133): the device, the mode's name
    pub dial_mode: Option<(String, String)>,
}

/// What drives a tablet (`ids`: its USB ids), as Settings says it: the drivers' own apps
/// running, else the kernel's driver holding it (Linux), else that none was seen.
pub fn driver_words(found: &crate::devices::drivers::Found, ids: (u16, u16)) -> String {
    use crate::devices::drivers::kernel_words;
    let kernel = found
        .kernel
        .iter()
        .find(|(i, _)| *i == ids)
        .map(|(_, k)| kernel_words(k));
    match (found.running.as_slice(), kernel) {
        ([], Some(k)) => format!("Driver: {k}."),
        ([], None) => {
            "Driver: the system's own (no maker's driver or OpenTabletDriver running).".into()
        }
        (apps, _) => format!(
            "Driver: {} (running). Keys it's told to send keys come here as those keys; keys left to apps can be set below.",
            apps.join(", ")
        ),
    }
}

/// The pads of the tablets seen, as the pad's presses name them (`devices::from_pad`, in
/// the window's loop): "<tablet> pad" for one tablet, unless its pad was set up under the
/// old name.
pub fn tablet_pads(tablets: &[krayumi_window::TabletInfo], st: &Settings) -> Vec<String> {
    match tablets {
        [one]
            if !one.name.is_empty() && !st.device_maps.contains_key(crate::devices::TABLET_PAD) =>
        {
            vec![format!("{} pad", one.name)]
        }
        [] => Vec::new(),
        _ => vec![crate::devices::TABLET_PAD.to_string()],
    }
}

/// Whether the pen's eraser end is taken as its second side button: Settings says so, or on
/// Auto an XP-Pen is plugged in (its second button often comes as an eraser, #1105).
pub fn eraser_is_button(setting: &str, tablets: &[krayumi_window::TabletInfo]) -> bool {
    match setting {
        "button" => true,
        "eraser" => false,
        _ => tablets.iter().any(|t| t.brand() == Some("XP-Pen")),
    }
}

#[cfg(test)]
#[test]
fn tablets_are_known_by_maker_and_an_xp_pen_eraser_is_a_button() {
    use krayumi_window::TabletInfo;
    let t = |name: &str, vid: u16| TabletInfo {
        name: name.into(),
        vid,
        pid: 0,
    };
    assert_eq!(t("Artist Pro 16 (Gen2)", 0x28bd).brand(), Some("XP-Pen"));
    assert_eq!(t("Kamvas 16", 0).brand(), Some("Huion"));
    assert_eq!(t("Wacom Intuos Pro M", 0).brand(), Some("Wacom"));
    assert_eq!(t("HID 256c:006d", 0x256c).brand(), Some("Huion"));
    assert_eq!(t("Some tablet", 0x1234).brand(), None);
    assert!(eraser_is_button("auto", &[t("Artist Pro 16", 0x28bd)]));
    assert!(!eraser_is_button("auto", &[t("Intuos", 0x056a)]));
    assert!(!eraser_is_button("eraser", &[t("Artist Pro 16", 0x28bd)]));
    assert!(eraser_is_button("button", &[]));
    for b in [Some("Wacom"), Some("XP-Pen"), Some("Huion"), None] {
        assert!(!tablet_advice(b).is_empty());
    }
}

/// What to try with each maker's tablet when pressure, tilt or the buttons don't come
/// through (#1105, #1130–#1133).
pub fn tablet_advice(brand: Option<&str>) -> &'static str {
    match brand {
        Some("Wacom") => {
            "Works with the system's own driver. On Windows, install Wacom's driver for the ExpressKeys and the pen's buttons; Wintab or Windows Ink both work."
        }
        Some("XP-Pen") => {
            "On Linux, if pressure or the keys are missing, install XP-Pen's own driver, or OpenTabletDriver, or your system's udev-hid-bpf fixes. On Windows, try Wintab below if pressure is missing."
        }
        Some("Huion") => {
            "On Linux, if pressure or the keys are missing, install Huion's own driver or OpenTabletDriver. On Windows, Huion suggests Wintab for drawing apps: switch below if pressure is missing."
        }
        _ => {
            "If pressure or the buttons are missing, install the maker's own driver, or OpenTabletDriver; on Windows, try Wintab below."
        }
    }
}

impl Devices {
    /// A device used: kept in the list; its card shows a moment.
    pub fn used(&mut self, device: &str, gamepad: bool, card: bool, now: Instant) {
        if !self.seen.iter().any(|(n, _)| n == device) {
            self.seen.push((device.to_string(), gamepad));
        }
        self.last = Some((device.to_string(), gamepad));
        if card {
            self.card_until = Some(now + Duration::from_secs(4));
        }
    }
}

/// A control seen: while Settings waits for one on the picked device, it's added there
/// (the usual layout copied first, if the device had none of its own) and its action is
/// chosen next. Returns whether it was taken.
pub fn seen(s: &mut State, device: &str, gamepad: bool, control: &Control) -> bool {
    let d = &mut s.devices;
    if !d.waiting {
        return false;
    }
    let Some((name, _)) = d.seen.get(d.pick).cloned() else {
        return false;
    };
    if name != device {
        return false;
    }
    d.waiting = false;
    let list = s
        .settings
        .device_maps
        .entry(name.clone())
        .or_insert_with(|| map::usual_for(&name, gamepad));
    let i = match list.iter().position(|m| m.control == *control) {
        Some(i) => i,
        None => {
            if list.len() >= map::MAX {
                return true;
            }
            // (at the top, where it's seen at once)
            list.insert(
                0,
                Mapping {
                    control: control.clone(),
                    action: String::new(),
                },
            );
            0
        }
    };
    s.devices.choosing = Some(i);
    true
}

/// An action a control can be given.
pub struct Choice {
    pub id: &'static str,
    pub label: String,
    pub group: &'static str,
}

/// Every action a control can be given, by Keyboard shortcuts' groups (what only a device
/// does first).
pub fn actions() -> Vec<Choice> {
    use crate::shell::shortcuts::{ACTIONS, GROUPS};
    let own = |id| Choice {
        id,
        label: map::action_label(id),
        group: "This device",
    };
    let mut out = vec![own(SHOW_MAP), own(map::DIAL_MODE)];
    for g in GROUPS {
        out.extend(ACTIONS.iter().filter(|a| a.group == g).map(|a| Choice {
            id: a.id,
            label: a.label.to_string(),
            group: a.group,
        }));
    }
    out
}

/// The actions `q` finds: every word of it in the action's name, its group or its key.
fn found(q: &str, keys: &crate::shell::shortcuts::Keymap) -> Vec<Choice> {
    let q = q.to_lowercase();
    let mut all = actions();
    all.retain(|c| {
        let key = crate::shell::shortcuts::key_of(keys, c.id);
        let text = format!("{} {} {key}", c.label, c.group).to_lowercase();
        q.split_whitespace().all(|w| text.contains(w))
    });
    all
}

const FIND: &str = "dialog/settings/device-find";
const LIST: &str = "dialog/settings/device-actions";
/// The drop-down's rows, its groups' heads, its search and its most height.
const PICK_ROW: f32 = 36.0;
const PICK_HEAD: f32 = 30.0;
const PICK_FIND: f32 = 60.0;
const PICK_MOST: f32 = 420.0;

/// The button that shows what a control does and opens its drop-down.
fn pick_button(f: &mut Frame, name: &str, r: Rect, text: &str, open: bool) -> bool {
    let t = f.theme();
    let res = f.interact(id(name), r);
    f.describe(name, Role::Button, text);
    let bg = if res.hovered || open {
        crate::shell::header::mix(kit::well(), t.ink, 0.06)
    } else {
        kit::well()
    };
    let line = if open { t.coral } else { t.line };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(12.0)
            .border(1.0, line),
    );
    let y = r.y + (r.h - 18.0) / 2.0;
    kit::put_line(f, text, r.x + 14.0, y, 13.0, t.ink, 600, Some(r.w - 48.0));
    let l = f.lay_out(
        if open { "▴" } else { "▾" },
        &Style::body(13.0, kit::subtle()).weight(600),
        None,
    );
    f.put_text(&l, r.right() - 14.0 - l.width, r.y + (r.h - l.height) / 2.0);
    res.clicked
}

/// The drop-down under `button`: a search, then every action it finds, one a line under its
/// group, with its key. What was picked; None in `Some` closes it with nothing picked.
fn pick_action(
    f: &mut Frame,
    d: &mut Devices,
    button: Rect,
    now: &str,
    keys: &crate::shell::shortcuts::Keymap,
) -> Option<Option<&'static str>> {
    let t = f.theme();
    let fresh = d.find_for != d.choosing;
    if fresh {
        d.find_for = d.choosing;
        d.find.clear();
    }
    let before = d.find.clone();
    let list = found(&before, keys);
    if fresh {
        d.find_at = list.iter().position(|c| c.id == now).unwrap_or(0);
    }
    d.find_at = d.find_at.min(list.len().saturating_sub(1));
    // each action's place in the list (its group's head over the first of each)
    let mut tops = Vec::with_capacity(list.len());
    let mut y = 0.0;
    for (i, c) in list.iter().enumerate() {
        if i == 0 || list[i - 1].group != c.group {
            y += PICK_HEAD;
        }
        tops.push(y);
        y += PICK_ROW;
    }
    let content = y.max(PICK_ROW + 12.0) + 8.0;
    // under the button where it fits, else over it
    let win = f.window();
    let w = button.w.max(340.0);
    let below = win.bottom() - 12.0 - button.bottom() - 6.0;
    let above = button.y - 6.0 - win.y - 12.0;
    // (as tall for any search, so it doesn't jump about as one's typed)
    let up = below < 260.0 && above > below;
    let h = PICK_MOST.min(if up { above } else { below }).max(200.0);
    let r = Rect::new(
        (button.right() - w).max(win.x + 12.0),
        if up {
            button.y - 6.0 - h
        } else {
            (button.bottom() + 6.0).min(win.bottom() - 12.0 - h)
        },
        w,
        h,
    );
    // Escape, or a press anywhere else, closes it (its button does that itself)
    let p = f.pointer();
    if f.escaped() || (p.pressed && !r.contains(p.x, p.y) && !button.contains(p.x, p.y)) {
        f.unfocus();
        return Some(None);
    }
    let last = list.len().saturating_sub(1);
    let mut moved = fresh;
    if f.take_key("Down", false) {
        d.find_at = (d.find_at + 1).min(last);
        moved = true;
    }
    if f.take_key("Up", false) {
        d.find_at = d.find_at.saturating_sub(1);
        moved = true;
    }
    let mut picked = None;
    if f.take_key("Return", false) || f.take_key("KP_Enter", false) {
        picked = list.get(d.find_at).map(|c| c.id);
    }
    let view = h - PICK_FIND - 6.0;
    if moved && let Some(&top) = tops.get(d.find_at) {
        let key = format!("{LIST}/scroll");
        let off = f.value(&key, 0.0);
        let to = if fresh {
            top - (view - PICK_ROW) / 2.0
        } else {
            off.min(top - PICK_HEAD).max(top + PICK_ROW + 8.0 - view)
        };
        let to = to.clamp(0.0, (content - view).max(0.0));
        f.set_value(&key, to);
        f.set_value(&format!("{key}/to"), to);
    }
    let (at, mut q) = (d.find_at, before.clone());
    f.drop_down(r, |f| {
        kit::glass(f, r, kit::POPOVER_RADIUS);
        let fh = t.control_height;
        let fr = Rect::new(r.x + 10.0, r.y + 10.0, r.w - 20.0, fh);
        f.column_in(fr, 0.0, |f| {
            f.text_field_led(FIND, &mut q, "Search actions", fr.w, 26.0);
        });
        if !f.has_focus(FIND) {
            f.focus(FIND, q.len());
        }
        f.icon(
            crate::shell::hub::icons::SEARCH,
            fr.x + 13.0,
            fr.y + (fh - 18.0) / 2.0,
            18.0,
            kit::subtle(),
        );
        let lr = Rect::new(r.x + 6.0, r.y + PICK_FIND, r.w - 10.0, view);
        if list.is_empty() {
            kit::put_line(
                f,
                "No action by that name.",
                lr.x + 12.0,
                lr.y + 10.0,
                13.0,
                kit::subtle(),
                500,
                Some(lr.w - 24.0),
            );
            return;
        }
        f.column_in(lr, 0.0, |f| {
            f.scroll_area(LIST, view, content, |f| {
                let a = f.remaining();
                for (i, c) in list.iter().enumerate() {
                    let row = Rect::new(a.x, a.y + tops[i], a.w, PICK_ROW);
                    if i == 0 || list[i - 1].group != c.group {
                        kit::put_line(
                            f,
                            c.group,
                            row.x + 12.0,
                            row.y - PICK_HEAD + 11.0,
                            11.5,
                            kit::subtle(),
                            700,
                            None,
                        );
                    }
                    let name = format!("dialog/settings/device-action/{}", c.id);
                    let res = f.interact(id(&name), row);
                    f.describe(&name, Role::ListItem, &c.label);
                    if res.clicked {
                        picked = Some(c.id);
                    }
                    if i == at || res.hovered {
                        f.put(
                            Quad::rect(row.x, row.y, row.w, row.h, alpha(t.ink, 0.08)).radius(10.0),
                        );
                    }
                    let on = c.id == now;
                    let key = crate::shell::shortcuts::key_of(keys, c.id);
                    let key = f.lay_out(key, &Style::body(12.0, kit::subtle()).weight(600), None);
                    let ty = row.y + (row.h - 18.0) / 2.0;
                    f.put_text(
                        &key,
                        row.right() - 12.0 - key.width,
                        row.y + (row.h - key.height) / 2.0,
                    );
                    if on {
                        kit::put_line(f, "✓", row.x + 12.0, ty, 13.0, t.coral, 700, None);
                    }
                    kit::put_line(
                        f,
                        &c.label,
                        row.x + 34.0,
                        ty,
                        13.0,
                        t.ink,
                        if on { 700 } else { 500 },
                        Some(row.w - 34.0 - 24.0 - key.width),
                    );
                }
            });
        });
    });
    if q != before {
        // (what's found now: from its top)
        d.find = q;
        d.find_at = 0;
        f.set_value(&format!("{LIST}/scroll"), 0.0);
        f.set_value(&format!("{LIST}/scroll/to"), 0.0);
        f.again_at(Instant::now());
    }
    picked.map(|a| {
        f.unfocus();
        Some(a)
    })
}

/// Settings › Input devices.
pub fn section(f: &mut Frame, st: &mut Settings, d: &mut Devices) {
    let t = f.theme();
    let w = f.remaining().w.max(300.0);
    kit::text(
        f,
        "Game controllers and your tablet's own buttons, rings and dials can do anything a key can. A device starts with the usual layout; change any control here.",
        13.0,
        kit::subtle(),
        400,
    );
    kit::group(f, "Controllers and pads");
    kit::setting(
        f,
        "Show what the buttons do",
        "A card over the canvas for a moment each time a device's button is pressed",
        44.0,
        |f, r| {
            kit::switch(f, "dialog/settings/device-card", r, &mut st.device_card);
        },
    );
    // the pen tablets: what the system says is plugged in, and what helps each maker's
    let _ = f.alloc(0.0, 8.0);
    kit::text(f, "Pen tablets", 15.0, t.ink, 700);
    if d.tablets.is_empty() {
        kit::text(
            f,
            "None seen yet: plug one in and bring its pen near it. (On Windows with Windows Ink the tablet's name isn't told; the pen still works.)",
            13.0,
            kit::subtle(),
            400,
        );
    }
    let drivers = crate::devices::drivers::now();
    for tb in d.tablets.clone() {
        let brand = tb.brand();
        let ids = if tb.vid != 0 {
            format!(" · {:04x}:{:04x}", tb.vid, tb.pid)
        } else {
            String::new()
        };
        kit::text(
            f,
            &format!(
                "{}{}{}",
                tb.name,
                brand.map_or(String::new(), |b| format!(" ({b})")),
                ids
            ),
            13.0,
            t.ink,
            600,
        );
        kit::text(
            f,
            &driver_words(&drivers, (tb.vid, tb.pid)),
            12.5,
            t.ink,
            500,
        );
        kit::text(f, tablet_advice(brand), 12.5, kit::subtle(), 400);
    }
    // (a tablet's pad is listed below as soon as the tablet is seen, to set its keys up
    // before they're first pressed)
    for pad in tablet_pads(&d.tablets, st) {
        if !d.seen.iter().any(|(n, _)| *n == pad) {
            d.seen.push((pad, false));
        }
    }
    kit::group(f, "Pen");
    kit::setting(
        f,
        "The pen's eraser end",
        "Auto: an XP-Pen's second button often comes as an eraser; it's a side button there",
        52.0,
        |f, r| {
            let ids = ["auto", "eraser", "button"];
            let mut i = ids
                .iter()
                .position(|x| *x == st.pen_eraser_end)
                .unwrap_or(0);
            if kit::choices(
                f,
                "dialog/settings/eraser-end",
                r,
                &["Auto", "The Eraser", "A side button"],
                &mut i,
            ) {
                st.pen_eraser_end = ids[i].into();
            }
        },
    );
    if cfg!(windows) {
        kit::setting(
            f,
            "Pen input",
            if st.pen_wintab && !d.wintab_on {
                "Wintab isn't offered by the driver here: Windows Ink is used"
            } else {
                "Windows Ink, or Wintab (the driver's own: try it if pressure is missing)"
            },
            52.0,
            |f, r| {
                let mut i = usize::from(st.pen_wintab);
                if kit::choices(
                    f,
                    "dialog/settings/pen-api",
                    r,
                    &["Windows Ink", "Wintab"],
                    &mut i,
                ) {
                    st.pen_wintab = i == 1;
                }
            },
        );
        // a screenless tablet's area (#1130): Wintab's to set; Windows Ink follows the
        // driver's control panel
        if d.wintab_on {
            kit::setting(
                f,
                "Tablet covers",
                "For a tablet without a screen: the part of the screen it draws on",
                52.0,
                |f, r| {
                    let ids = ["desktop", "monitor", "window"];
                    let mut i = ids.iter().position(|x| *x == st.tablet_area).unwrap_or(0);
                    if kit::choices(
                        f,
                        "dialog/settings/tablet-area",
                        r,
                        &["All screens", "This screen", "Krayumi's window"],
                        &mut i,
                    ) {
                        st.tablet_area = ids[i].into();
                    }
                },
            );
            kit::setting(
                f,
                "Keep the tablet's shape",
                "No squashed lines: only the part of the tablet with the screen's shape is used",
                52.0,
                |f, r| {
                    kit::switch(
                        f,
                        "dialog/settings/tablet-shape",
                        r,
                        &mut st.tablet_keep_shape,
                    );
                },
            );
            kit::setting(
                f,
                "Turned for the left hand",
                "The tablet upside down, its keys on the right",
                52.0,
                |f, r| {
                    kit::switch(f, "dialog/settings/tablet-turned", r, &mut st.tablet_turned);
                },
            );
        }
    } else if !d.tablets.is_empty() {
        kit::text(
            f,
            "What a tablet without a screen covers, and turning it for the left hand, are set in your desktop's tablet settings (GNOME and KDE: Settings › Tablet; Hyprland: input:tablet:output and transform).",
            12.0,
            kit::subtle(),
            500,
        );
    }
    let _ = f.alloc(0.0, 8.0);
    if d.seen.is_empty() {
        let _ = f.alloc(0.0, 8.0);
        kit::text(
            f,
            "No controller or tablet pad seen yet. Plug one in and press any button on it. (Keypads whose own app sends keys, such as TourBox Console, need nothing here: set those keys in Keyboard shortcuts.)",
            13.0,
            t.ink,
            600,
        );
        return;
    }
    // the devices, as choices
    let names: Vec<String> = d.seen.iter().map(|(n, _)| n.clone()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut pick = d.pick.min(refs.len() - 1);
    let r = f.alloc(w, 44.0);
    if kit::choices(f, "dialog/settings/device", r, &refs, &mut pick) {
        d.waiting = false;
        d.choosing = None;
    }
    d.pick = pick;
    let (dev, gamepad) = d.seen[pick].clone();
    let own = st.device_maps.contains_key(&dev);
    let list: Vec<Mapping> = st
        .device_maps
        .get(&dev)
        .cloned()
        .unwrap_or_else(|| map::usual_for(&dev, gamepad));
    kit::text(
        f,
        if own {
            "Your own layout for this device."
        } else {
            "The usual layout (changing anything makes it this device's own)."
        },
        12.0,
        kit::subtle(),
        600,
    );
    let _ = f.alloc(0.0, 4.0);
    let r = f.alloc(w, 44.0);
    let aw = kit::pill_width(f, "Add a control…");
    let waiting = d.waiting;
    let add_text = if waiting {
        "Press it on the device…"
    } else {
        "Add a control…"
    };
    let aw = aw.max(kit::pill_width(f, add_text));
    if kit::pill(
        f,
        "dialog/settings/device-add",
        Rect::new(r.x, r.y, aw, 44.0),
        add_text,
        Kind::Secondary,
        true,
    ) {
        d.waiting = !waiting;
        d.choosing = None;
    }
    let rw = kit::pill_width(f, "Usual layout");
    if own
        && kit::pill(
            f,
            "dialog/settings/device-reset",
            Rect::new(r.x + aw + 8.0, r.y, rw, 44.0),
            "Usual layout",
            Kind::Ghost,
            true,
        )
    {
        st.device_maps.remove(&dev);
        d.choosing = None;
    }
    if waiting {
        kit::text(
            f,
            "Press a button, push a stick, or turn a ring or dial on the device. Already listed? You'll change what it does.",
            12.0,
            kit::subtle(),
            400,
        );
    }
    let _ = f.alloc(0.0, 8.0);
    // its controls: what each is, what it does, ✕; the one being changed has its
    // drop-down open
    let mut remove: Option<usize> = None;
    let mut set: Option<(usize, &'static str)> = None;
    for (i, m) in list.iter().enumerate() {
        let row = f.alloc(w, 40.0);
        let open = d.choosing == Some(i);
        kit::put_line(
            f,
            &label(&m.control, gamepad),
            row.x,
            row.y + 11.0,
            13.0,
            t.ink,
            600,
            None,
        );
        let what = if m.action.is_empty() {
            "Choose…".to_string()
        } else {
            map::action_label(&m.action)
        };
        let br = Rect::new(
            row.x + 200.0,
            row.y + 2.0,
            (w - 200.0 - 48.0).max(120.0),
            36.0,
        );
        let name = format!("dialog/settings/device-map/{i}");
        let mut closed = false;
        if pick_button(f, &name, br, &what, open) {
            d.choosing = if open { None } else { Some(i) };
            d.find_for = None;
            closed = open;
        }
        let xr = Rect::new(br.right() + 8.0, row.y + 2.0, 36.0, 36.0);
        if kit::pill(
            f,
            &format!("dialog/settings/device-x/{i}"),
            xr,
            "✕",
            Kind::Ghost,
            true,
        ) {
            remove = Some(i);
        }
        if open
            && !closed
            && let Some(p) = pick_action(f, d, br, &m.action, &st.keys)
        {
            match p {
                Some(aid) => set = Some((i, aid)),
                None => {
                    d.choosing = None;
                    d.find_for = None;
                }
            }
        }
    }
    if d.choosing.is_none() && d.find_for.take().is_some() {
        f.unfocus();
    }
    if let Some((i, aid)) = set {
        let l = st
            .device_maps
            .entry(dev.clone())
            .or_insert_with(|| list.clone());
        if let Some(m) = l.get_mut(i) {
            m.action = aid.to_string();
        }
        d.choosing = None;
    }
    if let Some(i) = remove {
        let l = st
            .device_maps
            .entry(dev.clone())
            .or_insert_with(|| list.clone());
        if i < l.len() {
            l.remove(i);
        }
        d.choosing = None;
    }
}

/// The card: what the last device's controls do, over the canvas's bottom middle.
pub fn card(f: &mut Frame, canvas: Rect, s: &mut State) {
    let now = Instant::now();
    let shown = s.devices.card_pinned || s.devices.card_until.is_some_and(|u| u > now);
    if !shown {
        s.devices.card_until = None;
        return;
    }
    if let Some(u) = s.devices.card_until
        && !s.devices.card_pinned
    {
        f.again_at(u);
    }
    let Some((dev, gamepad)) = s.devices.last.clone() else {
        return;
    };
    let list: Vec<Mapping> = s
        .settings
        .device_maps
        .get(&dev)
        .cloned()
        .unwrap_or_else(|| map::usual_for(&dev, gamepad));
    let rows: Vec<(String, String)> = list
        .iter()
        .filter(|m| !m.action.is_empty())
        .map(|m| (label(&m.control, gamepad), map::action_label(&m.action)))
        .collect();
    let cols = 2usize;
    let per = rows.len().div_ceil(cols).max(1);
    // (wide enough that an action's words, "Undo (hold: keeps undoing)", keep to a line)
    let (cw, rh) = (320.0, 22.0);
    let w = cw * cols as f32 + 32.0;
    let h = 16.0 + 26.0 + per as f32 * rh + 16.0;
    let r = Rect::new(
        canvas.x + (canvas.w - w) / 2.0,
        canvas.bottom() - h - 20.0,
        w,
        h,
    );
    f.overlay(|f| {
        let t = f.theme();
        f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.92)).radius(18.0));
        f.name_rect("devices/card", r);
        // (a remote's dial: its mode now, #1133)
        let head_text = match &s.devices.dial_mode {
            Some((d, mode)) if *d == dev => format!("{dev} · Dial: {mode}"),
            _ => dev.clone(),
        };
        let head = f.lay_out(&head_text, &Style::body(14.0, t.on_ink).weight(700), None);
        f.put_text(&head, r.x + 16.0, r.y + 14.0);
        for (k, (c, a)) in rows.iter().enumerate() {
            let (col, row) = (k / per, k % per);
            let x = r.x + 16.0 + col as f32 * cw;
            let y = r.y + 16.0 + 26.0 + row as f32 * rh;
            let cl = f.lay_out(
                c,
                &Style::body(12.0, alpha(t.on_ink, 0.7)).weight(600),
                None,
            );
            f.put_text(&cl, x, y);
            let al = f.lay_out(
                a,
                &Style::body(12.0, t.on_ink).weight(600),
                Some(cw - 120.0),
            );
            f.put_text(&al, x + 118.0, y);
        }
    });
    let _ = id("devices/card");
}

/// The tablet's mapping as Settings has it (#1130).
pub fn tablet_mapping(st: &crate::settings::Settings) -> krayumi_window::TabletMapping {
    use krayumi_window::{TabletArea, TabletMapping};
    TabletMapping {
        area: match st.tablet_area.as_str() {
            "monitor" => TabletArea::Monitor,
            "window" => TabletArea::Window,
            _ => TabletArea::Desktop,
        },
        keep_aspect: st.tablet_keep_shape,
        turned: st.tablet_turned,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings says what drives a tablet: the maker's app or OpenTabletDriver running,
    /// else the kernel's driver holding it; and lists its pad before a key is pressed.
    #[test]
    fn settings_names_the_tablets_driver_and_lists_its_pad() {
        use crate::devices::drivers::Found;
        let ids = (0x256c, 0x006d);
        let kernel = Found {
            running: Vec::new(),
            kernel: vec![(ids, "uclogic".into())],
        };
        assert!(driver_words(&kernel, ids).contains("hid-uclogic"));
        let app = Found {
            running: vec!["Huion's driver"],
            ..kernel.clone()
        };
        assert!(driver_words(&app, ids).contains("Huion's driver (running)"));
        assert!(driver_words(&Found::default(), ids).contains("system's own"));
        let st = Settings::default();
        let one = krayumi_window::TabletInfo {
            name: "Huion Kamvas 13".into(),
            vid: ids.0,
            pid: ids.1,
        };
        assert_eq!(
            tablet_pads(std::slice::from_ref(&one), &st),
            vec!["Huion Kamvas 13 pad"]
        );
        assert_eq!(
            tablet_pads(&[one.clone(), one], &st),
            vec![crate::devices::TABLET_PAD]
        );
        assert!(tablet_pads(&[], &st).is_empty());
        // the card no longer pops up unless asked for
        assert!(!st.device_card);
    }

    /// The drop-down's search: by name, group or key, in any order.
    #[test]
    fn actions_are_found_by_name_group_or_key() {
        let keys = crate::shell::shortcuts::defaults();
        let ids = |q: &str| found(q, &keys).iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids("").len(), actions().len());
        assert_eq!(ids("  UNDO "), ["undo"]);
        assert!(ids("select lasso").contains(&"select-lasso"));
        assert!(ids("ctrl+z").contains(&"undo"));
        assert!(ids("animation frame").contains(&"next-frame"));
        assert!(ids("no such thing").is_empty());
    }

    #[test]
    fn a_control_pressed_while_waiting_is_added_and_its_action_chosen() {
        let mut s = State::demo();
        let now = Instant::now();
        s.devices.used("Pad X", true, true, now);
        assert_eq!(s.devices.seen.len(), 1);
        assert!(s.devices.card_until.is_some());
        // not waiting: nothing taken
        assert!(!seen(&mut s, "Pad X", true, &"button:9".to_string()));
        s.devices.waiting = true;
        assert!(seen(&mut s, "Pad X", true, &"button:9".to_string()));
        let l = &s.settings.device_maps["Pad X"];
        assert_eq!(
            l.len(),
            map::usual(true).len() + 1,
            "the usual layout copied, then it"
        );
        assert_eq!(l[0].control, "button:9");
        assert_eq!(l[0].action, "");
        assert_eq!(s.devices.choosing, Some(0));
        // one already there: its row is chosen again, not added twice
        s.devices.waiting = true;
        assert!(seen(&mut s, "Pad X", true, &"button:0".to_string()));
        assert_eq!(
            s.settings.device_maps["Pad X"].len(),
            map::usual(true).len() + 1
        );
        assert_eq!(s.devices.choosing, Some(1));
        // another device's control isn't taken
        s.devices.waiting = true;
        assert!(!seen(&mut s, "Other", true, &"button:0".to_string()));
        assert!(actions().iter().any(|a| a.id == "undo"));
    }
}
