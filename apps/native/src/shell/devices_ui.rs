//! Game controllers and tablet pads on screen (S14-T09; the reading and mapping are
//! [`crate::devices`]):
//!
//! - **Settings › Input devices**: the devices seen, and for the one picked what each of
//!   its controls does. Add a control: press it on the device, then choose what it does
//!   (any action Keyboard shortcuts has, listed under its row). Reset puts the usual layout back.
//! - **The card**: what the device's buttons do, for a moment after it's used (Settings
//!   can turn that off), or until shown again by its own button (Back on a controller).

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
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

/// Every action a control can be given: (id, its words), by Keyboard shortcuts' groups.
pub fn actions() -> Vec<(&'static str, String)> {
    use crate::shell::shortcuts::{ACTIONS, GROUPS};
    let mut out = vec![
        (SHOW_MAP, map::action_label(SHOW_MAP)),
        (map::DIAL_MODE, map::action_label(map::DIAL_MODE)),
    ];
    for g in GROUPS {
        for a in ACTIONS.iter().filter(|a| a.group == g) {
            out.push((a.id, a.label.to_string()));
        }
    }
    out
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
    // its controls: what each is, what it does, ✕; the one being changed has every action
    // under it to pick from
    let mut remove: Option<usize> = None;
    let mut set: Option<(usize, &'static str)> = None;
    let all = actions();
    for (i, m) in list.iter().enumerate() {
        let row = f.alloc(w, 40.0);
        let open = d.choosing == Some(i);
        if open {
            f.put(
                Quad::rect(
                    row.x - 6.0,
                    row.y,
                    row.w + 12.0,
                    row.h,
                    alpha(t.coral, 0.12),
                )
                .radius(10.0),
            );
        }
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
        if kit::pill(
            f,
            &format!("dialog/settings/device-map/{i}"),
            br,
            &format!("{what} {}", if open { "▴" } else { "▾" }),
            Kind::Secondary,
            true,
        ) {
            d.choosing = if open { None } else { Some(i) };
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
        if !open {
            continue;
        }
        // every action, as small pills flowing across
        let (gap, ph) = (6.0, 36.0);
        let mut x = row.x + 12.0;
        let mut y = row.bottom() + 6.0;
        let right = row.x + w;
        let mut place: Vec<(Rect, &'static str, String)> = Vec::new();
        for (aid, words) in &all {
            let pw = kit::pill_width(f, words);
            if x + pw > right {
                x = row.x + 12.0;
                y += ph + gap;
            }
            place.push((Rect::new(x, y, pw, ph), aid, words.clone()));
            x += pw + gap;
        }
        let _ = f.alloc(w, y + ph + 10.0 - row.bottom());
        for (r, aid, words) in place {
            let on = m.action == aid;
            if kit::pill(
                f,
                &format!("dialog/settings/device-action/{aid}"),
                r,
                &words,
                if on { Kind::Primary } else { Kind::Ghost },
                true,
            ) {
                set = Some((i, aid));
            }
        }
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
        assert!(actions().iter().any(|(a, _)| *a == "undo"));
    }
}
