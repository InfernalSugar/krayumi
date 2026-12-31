//! The app's own windows, each a modal card over the window (the design has none of them:
//! they're made in its language): New project (the current app's templates, Custom sizes and
//! frame rates), Settings, About (version, credits, the licences of what's built in),
//! Versions (File › Versions…) and Project settings.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::settings::{
    AUTOSAVE_CHOICES, FPS_MAX, SIDE_MIN, Settings, Theme, UI_SCALES, VERSIONS_MAX, Wheel,
    ZOOM_SPEEDS,
};
use crate::shell::engine::canvas_size;
use crate::shell::engine::files::{self, listing};
use crate::shell::home::{TEMPLATES, new_action_in};
use crate::shell::kit::{self, subtle, well};
use crate::state::{Action, State};

/// Every window's state (in [`State::dialogs`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DialogsUi {
    pub new_project: NewProject,
    pub workspaces: crate::shell::workspaces::CustomiseWin,
    pub settings: SettingsWin,
    pub about: About,
    pub project: ProjectSettings,
    /// Canvas size…
    pub canvas: CanvasWin,
    /// a layer's style
    pub style: crate::shell::style_ui::StyleWin,
    /// a fill layer's fill
    pub fill: crate::shell::fill_ui::FillWin,
    /// the Gradient tool's window
    pub gradient: crate::shell::gradient_ui::ToolWin,
    /// the selection's edge refined
    pub refine: crate::shell::refine_ui::RefineWin,
    /// the selection's edge stroked
    pub stroke: crate::shell::stroke_ui::StrokeWin,
    /// an image hose being made
    pub hose: crate::shell::hose_ui::HoseWin,
    /// your own gamut mask being made
    pub gamut: crate::shell::gamut_ui::GamutWin,
    /// layers lined up or spread out
    pub align: crate::shell::align_ui::AlignWin,
    /// a shape layer's shape
    pub shape: crate::shell::shape_ui::ShapeWin,
    /// a cut's or scene's window (`shell/scenes_ui.rs`)
    pub cut: crate::shell::scenes_ui::CutWin,
    /// File › Versions… showed at the last pass
    pub versions_was: bool,
    /// Compare (branches) showed at the last pass
    pub compare_was: bool,
}

/// The New project window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewProject {
    pub open: bool,
    was: bool,
    /// Custom's fields showing
    pub custom: bool,
    pub width: String,
    pub height: String,
    pub fps: String,
    /// the new project's colours: Display P3 (else sRGB), 16 bits a channel (else 8)
    pub p3: bool,
    pub deep: bool,
    /// a greyscale project (S14-T19)
    pub grey: bool,
}

impl NewProject {
    /// Opened, Custom's fields on Settings' new-project size.
    pub fn show(&mut self, s: &Settings) {
        self.open = true;
        self.custom = false;
        self.width = s.new_width.to_string();
        self.height = s.new_height.to_string();
        self.fps = s.new_fps.to_string();
        // (the usual colours each time: sRGB, 8 bits)
        self.p3 = false;
        self.deep = false;
    }

    /// Custom's size and rate, if they're within what a project takes.
    pub fn parsed(&self) -> Option<(u32, u32, u32)> {
        files::parse_size(&format!(
            "{}x{}@{}",
            self.width.trim(),
            self.height.trim(),
            self.fps.trim()
        ))
    }
}

/// The Settings window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsWin {
    pub open: bool,
    was: bool,
    /// the section showing (see [`SECTIONS`])
    pub section: usize,
    /// Keyboard shortcuts' search: an action's name or its key (#1150)
    pub keys_find: String,
    /// Calibrate the pen pressed (#1131): Settings gives way to its screen
    pub calibrate: bool,
    /// the new-project fields being typed
    fields: Option<[String; 3]>,
    /// the shortcut being changed (its action), and the key pressed for it (keysym, Ctrl,
    /// Shift, Alt: the shell hands it over as it is)
    pub capturing: Option<&'static str>,
    pub pressed: Option<(String, bool, bool, bool)>,
    /// why the key pressed can't be one; a key another action has (which), waiting for a
    /// choice; what changed when one was taken
    refused: String,
    taken: Option<(&'static str, String, Vec<&'static str>)>,
    swapped: String,
    /// what's typed in Quick ring's action search
    ring_query: String,
}

/// The About window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub open: bool,
    was: bool,
    /// the licences showing (rather than the credits)
    pub licences: bool,
    /// the privacy policy showing
    pub privacy: bool,
    /// Krayumi's promises showing (S15-T19)
    pub promises: bool,
}

/// The Canvas size window: the sides as typed (in `unit`), the side locked to the other,
/// resized with it or put by `anchor`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasWin {
    pub open: bool,
    was: bool,
    /// the size it opened on
    pub from: (u32, u32),
    pub width: String,
    pub height: String,
    /// 0 px, 1 cm, 2 inches
    pub unit: usize,
    pub locked: bool,
    pub scale: bool,
    /// one of [`canvas_size::ANCHORS`]
    pub anchor: usize,
    /// the print resolution (pixels an inch) as typed, and as it opened
    pub dpi: String,
    pub dpi_from: u32,
}

impl CanvasWin {
    /// Opened on the canvas as it is, printing at `dpi` pixels an inch.
    pub fn show(&mut self, w: u32, h: u32, dpi: f64) {
        let d = (dpi.round() as u32).clamp(1, crate::state::MOST_DPI);
        *self = CanvasWin {
            open: true,
            from: (w, h),
            width: w.to_string(),
            height: h.to_string(),
            locked: true,
            anchor: 4,
            dpi: d.to_string(),
            dpi_from: d,
            ..Default::default()
        };
    }

    /// The print resolution typed (1 to [`crate::state::MOST_DPI`]), if it's a number.
    pub fn typed_dpi(&self) -> Option<u32> {
        let v: f64 = self.dpi.trim().replace(',', ".").parse().ok()?;
        (v.is_finite() && v >= 1.0 && v <= crate::state::MOST_DPI as f64).then(|| v.round() as u32)
    }

    /// Pixels an inch for cm and inches: the resolution typed, else the one it opened on.
    fn ppi(&self) -> f64 {
        self.typed_dpi().unwrap_or(self.dpi_from.max(1)) as f64
    }

    fn to_px(&self, v: &str) -> Option<u32> {
        let v: f64 = v.trim().replace(',', ".").parse().ok()?;
        if !(v.is_finite() && v > 0.0) {
            return None;
        }
        let px = match self.unit {
            1 => v / 2.54 * self.ppi(),
            2 => v * self.ppi(),
            _ => v,
        };
        Some(px.round().max(1.0) as u32)
    }

    fn shown_px(&self, px: u32) -> String {
        match self.unit {
            1 => format!("{:.2}", px as f64 / self.ppi() * 2.54),
            2 => format!("{:.2}", px as f64 / self.ppi()),
            _ => px.to_string(),
        }
    }

    /// The size typed, in pixels.
    pub fn size(&self) -> Option<(u32, u32)> {
        Some((self.to_px(&self.width)?, self.to_px(&self.height)?))
    }

    pub fn plan(&self) -> Option<canvas_size::Plan> {
        Some(canvas_size::plan_resize(
            self.from,
            self.size()?,
            self.scale,
            canvas_size::ANCHORS[self.anchor.min(8)],
        ))
    }
}

/// The Project settings window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectSettings {
    pub open: bool,
    was: bool,
    pub fps: String,
    /// a new frame rate keeps the timing (S23-T24): picked, then changed with its button
    pub keep_timing: bool,
    /// greyscale turned on for a picture with colour: convert it, or keep it? (S14-T19)
    pub grey_ask: bool,
    /// Start colouring's colour map: 0 none, then `greyscale::MAPS`, then the palette's
    pub grey_map: usize,
}

pub const SECTIONS: [&str; 11] = [
    "General",
    "Pen and canvas",
    "Brushes",
    "Keyboard shortcuts",
    "Files",
    "Live collaboration",
    crate::shell::devices_ui::SECTION,
    crate::shell::check_ui::SECTION,
    crate::shell::account_ui::SECTION,
    FEATURES_SECTION,
    crate::shell::plugins_ui::SECTION,
];

/// Settings › Features (the optional extras: `shell::features`), before Plugins.
pub const FEATURES_SECTION: &str = "Features";
/// Settings › In live collaboration, hidden while that extra is off.
const TOGETHER_SECTION: usize = 5;

/// The windows that are up (drawn last, over everything), filling `win`.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    new_project(f, win, s);
    settings(f, win, s);
    about(f, win, s);
    versions(f, win, s);
    crate::shell::branches_ui::window(f, win, s);
    project_settings(f, win, s);
    canvas_window(f, win, s);
    crate::shell::style_ui::window(f, win, s);
    crate::shell::fill_ui::window(f, win, s);
    crate::shell::gradient_ui::window(f, win, s);
    crate::shell::refine_ui::window(f, win, s);
    crate::shell::stroke_ui::window(f, win, s);
    crate::shell::hose_ui::window(f, win, s);
    crate::shell::normal_map_ui::window(f, win, s);
    crate::shell::gamut_ui::window(f, win, s);
    crate::shell::align_ui::window(f, win, s);
    crate::shell::shape_ui::window(f, win, s);
    crate::shell::help_ui::window(f, win, s);
    crate::shell::tour::list(f, win, s);
    crate::shell::tour::practice_list(f, win, s);
    crate::shell::scenes_ui::window(f, win, s);
    crate::shell::creator::window(f, win, s);
    crate::shell::creator::texture_window(f, win, s);
    crate::shell::brushes_ui::confirm_delete(f, win, s);
    crate::shell::strips::confirm_delete_frame(f, win, s);
    crate::shell::workspaces::window(f, win, s);
    crate::shell::player_ui::window(f, win, s);
    crate::shell::pentest_ui::window(f, win, s);
    crate::shell::compose_ui::window(f, win, s);
}

// ---- New project ----

const NEW_SIZE: (f32, f32) = (640.0, 468.0);

fn new_project(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.new_project.open;
    let mut was = s.dialogs.new_project.was;
    let mut picked: Option<Action> = None;
    let np = &mut s.dialogs.new_project;
    // (and a row for the colours' switches)
    let h = if np.custom {
        NEW_SIZE.1 + 118.0
    } else {
        NEW_SIZE.1
    } + 38.0;
    kit::modal(
        f,
        "dialog/new",
        &mut open,
        &mut was,
        win,
        (NEW_SIZE.0, h),
        "New project",
        |f| {
            let t = f.theme();
            let area = f.remaining();
            let (cols, tw, th) = (3usize, (area.w - 24.0) / 3.0, 108.0);
            let rows = (TEMPLATES.len() + 1).div_ceil(cols);
            let grid = f.alloc(0.0, rows as f32 * (th + 12.0) - 12.0);
            for i in 0..=TEMPLATES.len() {
                let r = Rect::new(
                    grid.x + (i % cols) as f32 * (tw + 12.0),
                    grid.y + (i / cols) as f32 * (th + 12.0),
                    tw,
                    th,
                );
                let res = f.interact(id(&format!("dialog/new/{i}")), r);
                let on = i == TEMPLATES.len() && np.custom;
                let bg = if on || res.held {
                    well()
                } else if res.hovered {
                    crate::shell::header::mix(t.card, t.ink, 0.04)
                } else {
                    t.card
                };
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, bg)
                        .radius(18.0)
                        .border(if on { 2.0 } else { 1.0 }, if on { t.ink } else { t.line }),
                );
                let (name, note) = match TEMPLATES.get(i) {
                    Some(tp) => {
                        let k = 36.0 / tp.width.max(tp.height) as f32;
                        let (sw, sh) = (tp.width as f32 * k, tp.height as f32 * k);
                        let (cx, cy) = (r.x + 14.0 + 18.0, r.y + 14.0 + 18.0);
                        f.put(
                            Quad::rect(cx - sw / 2.0, cy - sh / 2.0, sw, sh, t.card)
                                .radius(3.0)
                                .border(2.0, t.ink),
                        );
                        (tp.name, tp.note)
                    }
                    None => {
                        let l = f.lay_out("+", &Style::display(28.0, t.ink).weight(700), None);
                        f.put_text(&l, r.x + 22.0, r.y + 14.0 + (36.0 - l.height) / 2.0);
                        ("Custom", "Any size and frame rate")
                    }
                };
                kit::put_line(
                    f,
                    name,
                    r.x + 14.0,
                    r.y + 60.0,
                    14.0,
                    t.ink,
                    700,
                    Some(r.w - 28.0),
                );
                kit::put_line(
                    f,
                    note,
                    r.x + 14.0,
                    r.y + 80.0,
                    12.0,
                    subtle(),
                    500,
                    Some(r.w - 28.0),
                );
                if res.clicked {
                    match TEMPLATES.get(i) {
                        Some(tp) => {
                            picked = Some(new_action_in(
                                tp.width,
                                tp.height,
                                tp.fps,
                                np.p3,
                                np.deep,
                                np.grey || tp.grey,
                            ))
                        }
                        None => np.custom = !np.custom,
                    }
                }
            }
            // the new project's colours (what Project settings and File change later)
            {
                let row = f.alloc(0.0, 26.0);
                f.column_in(Rect::new(row.x, row.y, 260.0, 26.0), 0.0, |f| {
                    f.toggle("dialog/new/p3", "Display P3 (wider colours)", &mut np.p3);
                });
                f.column_in(Rect::new(row.x + 280.0, row.y, 260.0, 26.0), 0.0, |f| {
                    f.toggle("dialog/new/deep", "16 bits a channel", &mut np.deep);
                });
            }
            {
                let row = f.alloc(0.0, 26.0);
                f.column_in(Rect::new(row.x, row.y, 540.0, 26.0), 0.0, |f| {
                    f.toggle(
                        "dialog/new/grey",
                        "Greyscale: paint the values in grey, colour them later",
                        &mut np.grey,
                    );
                });
            }
            if np.custom {
                let row = f.alloc(0.0, 72.0);
                let fw = (row.w - 2.0 * 12.0 - 120.0) / 3.0;
                let fields: [(&str, &mut String); 3] = [
                    ("Width (px)", &mut np.width),
                    ("Height (px)", &mut np.height),
                    ("Frames a second", &mut np.fps),
                ];
                for (k, (label, v)) in fields.into_iter().enumerate() {
                    let x = row.x + k as f32 * (fw + 12.0);
                    kit::put_line(f, label, x, row.y, 12.0, subtle(), 600, None);
                    f.column_in(Rect::new(x, row.y + 22.0, fw, 44.0), 0.0, |f| {
                        f.text_field(&format!("dialog/new/field/{k}"), v, "", fw);
                    });
                }
                let ok = np.parsed();
                let cr = Rect::new(row.right() - 108.0, row.y + 22.0, 108.0, 44.0);
                if kit::pill(
                    f,
                    "dialog/new/create",
                    cr,
                    "Create",
                    Kind::Primary,
                    ok.is_some(),
                ) && let Some((w, h, fps)) = ok
                {
                    picked = Some(new_action_in(w, h, fps, np.p3, np.deep, np.grey));
                }
                // Enter in a field creates it too
                if ok.is_some() && f.take_key("Return", false) {
                    let (w, h, fps) = ok.unwrap_or_default();
                    picked = Some(new_action_in(w, h, fps, np.p3, np.deep, np.grey));
                }
                let why = if ok.is_some() {
                    String::new()
                } else {
                    format!(
                        "Sides {SIDE_MIN}–{} px, 1–{FPS_MAX} frames a second.",
                        crate::shell::engine::canvas_size::most()
                    )
                };
                kit::text(f, &why, 12.0, t.coral, 600);
            }
        },
    );
    if picked.is_some() {
        open = false;
        was = false;
        f.close();
        f.unfocus();
    }
    s.dialogs.new_project.open = open;
    s.dialogs.new_project.was = was;
    if let Some(a) = picked {
        s.actions.push(a);
    }
}

// ---- Settings ----

const SETTINGS_SIZE: (f32, f32) = (980.0, 640.0);

/// The Settings sidebar's rows' spacing: `shown` of them fitting above About at its foot
/// (44 px and a gap), at most 48 px apart (#1150: Plugins was drawn over About).
fn section_pitch(nav_h: f32, shown: usize) -> f32 {
    ((nav_h - 44.0 - 8.0) / shown.max(1) as f32).clamp(24.0, 48.0)
}

#[cfg(test)]
#[test]
fn the_settings_sections_never_overlap_about() {
    // (the window's body under its title, at its usual size and a short one)
    for nav_h in [SETTINGS_SIZE.1 - 100.0, 340.0, 400.0, 480.0, 560.0] {
        for shown in [SECTIONS.len() - 1, SECTIONS.len()] {
            let pitch = section_pitch(nav_h, shown);
            let last_bottom = (shown - 1) as f32 * pitch + (pitch - 4.0);
            assert!(
                last_bottom <= nav_h - 44.0,
                "{shown} rows at {pitch} px end at {last_bottom}, past About at {}",
                nav_h - 44.0
            );
        }
    }
}

fn settings(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.settings.open;
    let mut was = s.dialogs.settings.was;
    let mut about = false;
    // (the colour being painted with: a choice wherever Settings picks a colour)
    let now = crate::shell::panel::hex_name(s.colour).to_lowercase();
    let now_brush = s.brush_id.clone();
    let st = &mut s.settings;
    let sw = &mut s.dialogs.settings;
    let devs = &mut s.devices;
    let chk = &mut s.check;
    let acct = &mut s.account;
    let mut chk_acts: Vec<Action> = Vec::new();
    kit::modal(
        f,
        "dialog/settings",
        &mut open,
        &mut was,
        win,
        SETTINGS_SIZE,
        "Settings",
        |f| {
            let t = f.theme();
            let area = f.remaining();
            // the sections, down the left
            let nav = Rect::new(area.x, area.y, 196.0, area.h);
            let together_on = crate::shell::features::on(st, crate::shell::features::TOGETHER);
            if !together_on && sw.section == TOGETHER_SECTION {
                sw.section = 0;
            }
            let mut row = 0usize;
            // (the rows spaced to fit above About at the foot: they overlapped it, #1150)
            let shown = SECTIONS.len() - usize::from(!together_on);
            let pitch = section_pitch(nav.h, shown);
            let row_h = pitch - 4.0;
            for (i, name) in SECTIONS.iter().enumerate() {
                // (an extra that's off: its section doesn't show)
                if i == TOGETHER_SECTION && !together_on {
                    continue;
                }
                let r = Rect::new(nav.x, nav.y + row as f32 * pitch, nav.w, row_h);
                row += 1;
                let res = f.interact(id(&format!("dialog/settings/section/{i}")), r);
                let on = sw.section == i;
                let (bg, fg) = if on {
                    (t.ink, t.on_ink)
                } else if res.hovered {
                    (well(), t.ink)
                } else {
                    (alpha(t.card, 0.0), t.ink)
                };
                f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(14.0));
                kit::put_line(
                    f,
                    name,
                    r.x + 16.0,
                    r.y + (r.h - 20.0) / 2.0,
                    14.0,
                    fg,
                    600,
                    Some(r.w - 24.0),
                );
                if res.clicked {
                    sw.section = i;
                }
            }
            // About: a row as the sections are (its words where theirs start)
            let ar = Rect::new(nav.x, nav.bottom() - 44.0, nav.w, 44.0);
            let res = f.interact(id("dialog/settings/about"), ar);
            if res.hovered {
                f.put(Quad::rect(ar.x, ar.y, ar.w, ar.h, well()).radius(14.0));
            }
            kit::put_line(
                f,
                "About Krayumi",
                ar.x + 16.0,
                ar.y + 12.0,
                14.0,
                t.ink,
                600,
                None,
            );
            if res.clicked {
                about = true;
            }
            let body = Rect::new(nav.right() + 28.0, area.y, area.w - nav.w - 28.0, area.h);
            if sw.section == 3 {
                // (its own list scrolls)
                f.column_in(body, 10.0, |f| keys_section(f, st, sw, body));
            } else {
                // a section taller than the window scrolls (its height as the last pass
                // measured it)
                let key = format!("settings/section-{}/height", sw.section);
                let content = f.value(&key, body.h).max(body.h);
                let mut measured = content;
                f.column_in(body, 0.0, |f| {
                    f.scroll_area("settings/section", body.h, content, |f| {
                        let top = f.alloc(0.0, 0.0).y;
                        kit::groups_end();
                        match sw.section {
                            0 => general(f, st, &now),
                            1 => pen(f, st, &now, sw),
                            2 => brushes_section(f, st, &now_brush),
                            4 => files_section(f, st, sw),
                            6 => crate::shell::devices_ui::section(f, st, devs),
                            7 => crate::shell::check_ui::section(f, st, chk, &mut chk_acts),
                            8 => crate::shell::account_ui::section(f, acct, st),
                            9 => crate::shell::features::section(f, st),
                            10 => crate::shell::plugins_ui::section(f, st),
                            _ => together(f, st),
                        }
                        kit::groups_end();
                        measured = f.alloc(0.0, 0.0).y - top + 12.0;
                    });
                });
                f.set_value(&key, measured);
            }
        },
    );
    s.actions.extend(chk_acts);
    // (a plugin added or switched on: practice's)
    for d in crate::shell::plugins_ui::take_did() {
        crate::shell::tour::did(s, d);
    }
    if about {
        open = false;
        was = false;
        f.close();
        s.dialogs.about.open = true;
    }
    if !open {
        s.dialogs.settings.fields = None;
    }
    // (a device's control is only waited for while its section shows)
    if !open || s.dialogs.settings.section != 6 {
        s.devices.waiting = false;
        s.devices.choosing = None;
    }
    // (a shortcut is only waited for while its section shows)
    if !open || s.dialogs.settings.section != 3 {
        let sw = &mut s.dialogs.settings;
        sw.capturing = None;
        sw.pressed = None;
        sw.taken = None;
    }
    s.dialogs.settings.open = open;
    s.dialogs.settings.was = was;
    // (Calibrate the pen: Settings gives way to its screen; the old offset off while it runs)
    if std::mem::take(&mut s.dialogs.settings.calibrate) {
        s.dialogs.settings.open = false;
        s.settings.pen_offset = [0.0, 0.0];
        s.pen_calibrate = Some(crate::shell::pen_calibrate::Calibration::default());
        // (over the drawing, where the pen's taps are read)
        s.home.hide();
        f.close();
    }
}

const ROW: f32 = 52.0;

/// A colour that can be the theme's own (empty): chips of `presets` and the colour being
/// painted with, and "The theme's".
fn own_colour(f: &mut Frame, name: &str, r: Rect, value: &mut String, presets: &[&str], now: &str) {
    let o = colour_options(presets, now);
    let mut v = value.clone();
    if kit::colour_chips(f, name, r, &mut v, &o) {
        *value = v;
    }
    let x = r.x + o.len() as f32 * 34.0 + 4.0;
    let text = "The theme's";
    let w = kit::pill_width(f, text);
    let picked = value.is_empty();
    if kit::pill(
        f,
        &format!("{name}/theme"),
        Rect::new(x, r.y + (r.h - 32.0) / 2.0, w, 32.0),
        text,
        if picked { Kind::Secondary } else { Kind::Ghost },
        true,
    ) {
        value.clear();
    }
}

fn general(f: &mut Frame, st: &mut Settings, now: &str) {
    kit::group(f, "Look");
    kit::setting(
        f,
        "Theme",
        "The page stays white (Paper look, below, can change it)",
        ROW,
        |f, r| {
            let mut i = match st.theme {
                Theme::Light => 0,
                Theme::Dark => 1,
                Theme::System => 2,
            };
            if kit::choices(
                f,
                "settings/theme",
                r,
                &["Light", "Dark", "As the system"],
                &mut i,
            ) {
                st.theme = [Theme::Light, Theme::Dark, Theme::System][i];
            }
        },
    );
    // (a subscriber's colour scheme, backdrop and paper look, right under the theme)
    looks(f, st);
    kit::setting(f, "Size of everything", "", ROW, |f, r| {
        let names = ["80%", "90%", "100%", "110%", "125%", "150%"];
        let mut i = UI_SCALES
            .iter()
            .position(|v| *v == st.ui_scale)
            .unwrap_or(2);
        if kit::choices(f, "settings/scale", r, &names, &mut i) {
            st.ui_scale = UI_SCALES[i];
        }
    });
    kit::setting(
        f,
        "Left-handed",
        "Tools on the right, the panels on the left",
        ROW,
        |f, r| {
            kit::switch(f, "settings/left", r, &mut st.left_handed);
        },
    );
    kit::setting(
        f,
        "No keyboard",
        "For a pen display or tablet without keys: a Shift button on the left edge, and tips name buttons, not keys",
        ROW,
        |f, r| {
            kit::switch(f, "settings/no-keyboard", r, &mut st.no_keyboard);
        },
    );
    kit::setting(
        f,
        "Game sounds",
        "Soft bells in games with friends: your turn, a right guess, the last seconds",
        ROW,
        |f, r| {
            kit::switch(f, "settings/game-sounds", r, &mut st.game_sounds);
        },
    );
    kit::setting(
        f,
        "Reduce transparency",
        "Cards, menus and toolbars solid, not frosted over the drawing",
        ROW,
        |f, r| {
            kit::switch(
                f,
                "settings/reduce-transparency",
                r,
                &mut st.reduce_transparency,
            );
        },
    );
    kit::setting(
        f,
        "Tooltips",
        "Notes when the pointer rests on a button",
        ROW,
        |f, r| {
            kit::switch(f, "settings/tooltips", r, &mut st.tooltips);
        },
    );
    kit::setting(
        f,
        "Reduce motion",
        "No sliding or easing; a still start-up screen; Help's previews stay still until played",
        ROW,
        |f, r| {
            kit::switch(f, "settings/reduce-motion", r, &mut st.reduce_motion);
        },
    );
    kit::setting(
        f,
        "Wide colour",
        "Display P3 projects in their full colours, on screens and systems that can show them",
        ROW,
        |f, r| {
            kit::switch(f, "settings/wide-colour", r, &mut st.wide_colour);
        },
    );
    kit::setting(
        f,
        "High contrast",
        "Stronger text and lines, pure white or black cards",
        ROW,
        |f, r| {
            kit::switch(f, "settings/high-contrast", r, &mut st.high_contrast);
        },
    );
    kit::group(f, "Saving");
    kit::setting(
        f,
        "Save by hand",
        "Off: every drawing is saved all the time, as you draw",
        ROW,
        |f, r| {
            let mut by_hand = !st.always_save;
            kit::switch(f, "settings/save-by-hand", r, &mut by_hand);
            st.always_save = !by_hand;
        },
    );
    kit::setting(
        f,
        "Ask “Save first?”",
        "Off: unsaved work is kept in a recovery copy",
        ROW,
        |f, r| {
            kit::switch(f, "settings/ask", r, &mut st.ask_to_save);
        },
    );
    kit::group(f, "Animation");
    kit::setting(
        f,
        "Ask before deleting a frame",
        "Off: deletes at once",
        ROW,
        |f, r| {
            kit::switch(f, "settings/ask-delete-frame", r, &mut st.ask_delete_frame);
        },
    );
    kit::setting(
        f,
        "New drawing follows the hold",
        "N makes a drawing as long as the one before (off: one frame)",
        ROW,
        |f, r| {
            kit::switch(f, "settings/new-follows-hold", r, &mut st.new_follows_hold);
        },
    );
    kit::setting(
        f,
        "Sound when stepping",
        "Plays a snippet per frame",
        ROW,
        |f, r| {
            kit::switch(f, "settings/scrub", r, &mut st.scrub_sound);
        },
    );
    kit::group(f, "Practice");
    kit::setting(
        f,
        "Offer a warm-up when I start",
        "A few minutes of scored drills when the app opens; always one click to skip",
        ROW,
        |f, r| {
            kit::switch(f, "settings/warmup-offer", r, &mut st.warmup_offer);
        },
    );
    {
        use crate::shell::engine::drawtime::BREAK_EVERY;
        kit::setting(
            f,
            "Remind me to take a break",
            "After this much drawing: rest your hand and eyes (a pause of five minutes counts)",
            ROW,
            |f, r| {
                let mut i = BREAK_EVERY
                    .iter()
                    .position(|m| *m == st.break_every)
                    .unwrap_or(0);
                if kit::choices(
                    f,
                    "settings/break-every",
                    r,
                    &["Off", "20 min", "30 min", "45 min", "1 h", "1½ h"],
                    &mut i,
                ) {
                    st.break_every = BREAK_EVERY[i];
                }
            },
        );
    }
    kit::group(f, "Voice");
    kit::setting(
        f,
        "Voice commands",
        "Say “undo”, “new layer”, “next frame”…: a small speech model on this computer, nothing you say is sent anywhere",
        ROW,
        |f, r| {
            kit::switch(f, "settings/voice", r, &mut st.voice_commands);
        },
    );
    if st.voice_commands {
        crate::shell::voice_ui::settings_part(f, st);
    }
    kit::group(f, "Progress");
    kit::setting(
        f,
        "Count my drawing time",
        "Hours drawn per day and per project, on the start page; idle time isn't counted",
        ROW,
        |f, r| {
            kit::switch(f, "settings/drawing-time", r, &mut st.drawing_time);
        },
    );
    if st.drawing_time {
        kit::setting(
            f,
            "Daily drawing goal",
            "A gentle aim shown on the start page; it never reminds you",
            ROW,
            |f, r| {
                let names = DRAWING_GOALS.map(|g| g.0);
                let mut i = DRAWING_GOALS
                    .iter()
                    .position(|g| g.1 == st.drawing_goal)
                    .unwrap_or(0);
                if kit::choices(f, "settings/drawing-goal", r, &names, &mut i)
                    && i < DRAWING_GOALS.len()
                {
                    st.drawing_goal = DRAWING_GOALS[i].1;
                }
            },
        );
    }
    kit::setting(
        f,
        "Show XP and levels",
        "Your level at the top, by Simple | Studio, and a small card when you level up; XP still counts when they’re hidden",
        ROW,
        |f, r| {
            kit::switch(f, "settings/show-xp", r, &mut st.show_xp);
        },
    );
    kit::group(f, "Start page");
    kit::setting(f, "Open the last project at start", "", ROW, |f, r| {
        kit::switch(f, "settings/reopen", r, &mut st.reopen_last);
    });
    kit::setting(
        f,
        "Palettes shown",
        "Recent palettes in the Colour panel",
        ROW,
        |f, r| {
            // (a slider: one to ten)
            let l = f.lay_out(
                &st.palettes_shown.clamp(1, 10).to_string(),
                &Style::body(14.0, f.theme().ink).weight(700),
                None,
            );
            let sw = (r.w - 40.0).clamp(120.0, 260.0);
            let mut v = st.palettes_shown.clamp(1, 10) as f32;
            f.row_in(
                Rect::new(r.x, r.y + (r.h - 24.0) / 2.0, sw, 24.0),
                0.0,
                |f| {
                    if f.slider("settings/palettes-shown", &mut v, 1.0, 10.0, sw)
                        .changed
                    {
                        st.palettes_shown = v.round() as u32;
                    }
                },
            );
            f.put_text(&l, r.x + sw + 14.0, r.y + (r.h - l.height) / 2.0);
        },
    );
    kit::setting(
        f,
        "Recent projects shown",
        "On the start page",
        ROW,
        |f, r| {
            let counts = [0u32, 6, 12, 24, 30];
            let names = ["None", "6", "12", "24", "30"];
            let mut i = counts
                .iter()
                .position(|c| *c == st.recent_count)
                .unwrap_or(2);
            if kit::choices(f, "settings/recent", r, &names, &mut i) {
                st.recent_count = counts[i];
            }
        },
    );
    kit::group(f, "Colours and the canvas");
    kit::setting(
        f,
        "Accent colour",
        "Buttons and what's picked",
        ROW,
        |f, r| {
            own_colour(
                f,
                "settings/accent",
                r,
                &mut st.accent,
                &["#3d6bff", "#22a05a", "#8b5cf6", "#d97706"],
                now,
            );
        },
    );
    kit::setting(
        f,
        "Around the canvas",
        "The colour round the page",
        ROW,
        |f, r| {
            own_colour(
                f,
                "settings/surround",
                r,
                &mut st.surround,
                &["#d9d6ce", "#8a8a8a", "#333333", "#16161a"],
                now,
            );
        },
    );
    kit::setting(
        f,
        "Grid round the canvas",
        "Faint dots that move with the canvas; off: the plain colour",
        ROW,
        |f, r| {
            kit::switch(f, "settings/desk-grid", r, &mut st.desk_grid);
        },
    );
    kit::setting(
        f,
        "See-through areas",
        "In the layers' pictures: a checkerboard",
        ROW,
        |f, r| {
            const SIZES: [u32; 4] = [6, 10, 16, 24];
            let names = ["6 px", "10 px", "16 px", "24 px"];
            let mut i = SIZES
                .iter()
                .position(|v| *v == st.checker_size)
                .unwrap_or(1);
            // the sizes, then the colours after them (where the sizes end, not a guess)
            let o = colour_options(&["#e9e6de", "#cccccc", "#c9d8f5"], now);
            let chips_w = o.len() as f32 * 34.0;
            let cr = Rect::new(r.x, r.y, (r.w - chips_w - 16.0).clamp(160.0, 300.0), r.h);
            if kit::choices(f, "settings/checker-size", cr, &names, &mut i) {
                st.checker_size = SIZES[i];
            }
            let rr = Rect::new(
                cr.right() + 16.0,
                r.y,
                (r.right() - cr.right() - 16.0).max(chips_w),
                r.h,
            );
            kit::colour_chips(f, "settings/checker-colour", rr, &mut st.checker_colour, &o);
        },
    );
}

/// A look's row in Settings: its label, note, name, the looks, the free one's name and
/// what's picked.
type LookRow<'a> = (
    &'static str,
    &'static str,
    &'static str,
    &'static [crate::looks::Look],
    &'static str,
    &'a mut String,
);

/// The subscription's looks (S17-T20): a colour scheme, what's behind the page and a paper
/// look, each picked from its names (the first: the free one). Without the subscription
/// they show what there is, not picked (what was picked is kept for when it's back).
fn looks(f: &mut Frame, st: &mut Settings) {
    use crate::looks::{BACKDROPS, PAPERS, SCHEMES};
    let on = crate::looks::subscriber();
    let rows: [LookRow; 3] = [
        (
            "Colour scheme",
            "Over Light or Dark: the whole interface in other colours",
            "settings/scheme",
            &SCHEMES,
            "Light or Dark",
            &mut st.scheme,
        ),
        (
            "Behind the page",
            "A desk, a mat or a gradient round the canvas (else Around the canvas, further down)",
            "settings/backdrop",
            &BACKDROPS,
            "The colour",
            &mut st.backdrop,
        ),
        (
            "Paper look",
            "How the page looks on screen; never in the drawing or its exports",
            "settings/paper-look",
            &PAPERS,
            "White",
            &mut st.paper_look,
        ),
    ];
    for (label, note, name, list, free, value) in rows {
        let note = if on {
            note.to_string()
        } else {
            format!("{note}. With the subscription (Settings › Account)")
        };
        kit::setting(f, label, &note, ROW, |f, r| {
            let mut names = vec![free];
            names.extend(list.iter().map(|l| l.name));
            if !on {
                // (what there is, to see: picking waits for the subscription)
                let text = names[1..].join(" · ");
                let l = f.lay_out(&text, &Style::body(13.0, subtle()).weight(600), Some(r.w));
                f.put_text(&l, r.x, r.y + (r.h - l.height) / 2.0);
                return;
            }
            let mut i = list
                .iter()
                .position(|l| l.id == value.as_str())
                .map_or(0, |i| i + 1);
            if kit::choices(f, name, r, &names, &mut i) {
                *value = if i == 0 {
                    String::new()
                } else {
                    list[i - 1].id.to_string()
                };
            }
        });
    }
}

/// Colour chips' choices: `presets`, then the colour being painted with (when it's another).
fn colour_options(presets: &[&str], now: &str) -> Vec<String> {
    let mut v: Vec<String> = presets.iter().map(|c| c.to_string()).collect();
    if !v.iter().any(|c| c.eq_ignore_ascii_case(now)) {
        v.push(now.to_string());
    }
    v
}

fn pen(f: &mut Frame, st: &mut Settings, now: &str, sw: &mut SettingsWin) {
    // the guides: the grid's size on a new canvas, their colours
    kit::group(f, "Grid and guides");
    kit::setting(
        f,
        "Grid on new canvases",
        "Its squares' size",
        ROW,
        |f, r| {
            const SIZES: [u32; 5] = [0, 25, 50, 100, 200];
            let names = ["An eighth", "25 px", "50 px", "100 px", "200 px"];
            let mut i = SIZES.iter().position(|v| *v == st.grid_size).unwrap_or(0);
            if kit::choices(f, "settings/grid-size", r, &names, &mut i) {
                st.grid_size = SIZES[i];
            }
        },
    );
    kit::setting(
        f,
        "Grid colour",
        "The last: the colour you're painting with",
        ROW,
        |f, r| {
            let o = colour_options(&["#3d6bff", "#22a05a", "#8b5cf6", "#16161a"], now);
            kit::colour_chips(f, "settings/grid-colour", r, &mut st.grid_colour, &o);
        },
    );
    // the selection: the area outside it shaded, its outline marching
    kit::group(f, "Selection");
    kit::setting(
        f,
        "Shade outside the selection",
        "0: not at all",
        ROW,
        |f, r| {
            let t = f.theme();
            let w = (r.w - 64.0).min(260.0);
            f.row_in(
                Rect::new(r.x, r.y + (r.h - 28.0) / 2.0, r.w, 28.0),
                12.0,
                |f| {
                    let mut v = st.selection_tint * 100.0;
                    if f.slider("settings/selection-tint", &mut v, 0.0, 80.0, w)
                        .changed
                    {
                        st.selection_tint = (v / 5.0).round() * 5.0 / 100.0;
                    }
                    let text = format!("{}%", (st.selection_tint * 100.0).round());
                    let l = f.lay_out(&text, &Style::body(13.0, t.ink).weight(600), None);
                    let lr = f.alloc(l.width, 28.0);
                    f.put_text(&l, lr.x, lr.y + (28.0 - l.height) / 2.0);
                },
            );
        },
    );
    kit::setting(
        f,
        "Marching ants",
        "Off: the outline stays still",
        ROW,
        |f, r| {
            kit::switch(f, "settings/ants", r, &mut st.marching_ants);
        },
    );
    kit::group(f, "Guides");
    kit::setting(
        f,
        "Guide colour",
        "Perspective, symmetry and the ruler",
        ROW,
        |f, r| {
            let o = colour_options(&["#e8492f", "#3d6bff", "#22a05a", "#16161a"], now);
            kit::colour_chips(f, "settings/guide-colour", r, &mut st.guide_colour, &o);
        },
    );
    kit::group(f, "Touch");
    kit::setting(f, "One finger", "Auto: until a pen is used", ROW, |f, r| {
        // (Off: touch does nothing at all, #1132)
        let ids = ["auto", "draw", "move", "off"];
        let mut i = ids.iter().position(|x| *x == st.fingers).unwrap_or(0);
        if kit::choices(
            f,
            "settings/fingers",
            r,
            &["Auto", "Draws", "Moves the view", "Off"],
            &mut i,
        ) {
            st.fingers = ids[i].into();
        }
    });
    kit::setting(
        f,
        "Tap to undo",
        "Two fingers undo, three redo",
        ROW,
        |f, r| {
            kit::switch(f, "settings/taps", r, &mut st.tap_gestures);
        },
    );
    gesture_rows(f, st);
    kit::group(f, "Pen");
    kit::setting(
        f,
        "Pen pressure and tilt",
        "Off: every stroke at a steady medium pressure",
        ROW,
        |f, r| {
            kit::switch(f, "settings/pressure", r, &mut st.pen_pressure);
        },
    );
    kit::group(f, "Scroll and zoom");
    kit::setting(f, "Scroll wheel", "Over the canvas", ROW, |f, r| {
        let mut i = (st.wheel == Wheel::Zoom) as usize;
        if kit::choices(f, "settings/wheel", r, &["Moves the view", "Zooms"], &mut i) {
            st.wheel = [Wheel::Scroll, Wheel::Zoom][i];
        }
    });
    kit::setting(
        f,
        "Zoom towards the pointer",
        "Off: towards the middle",
        ROW,
        |f, r| {
            kit::switch(f, "settings/zoom-pointer", r, &mut st.zoom_to_pointer);
        },
    );
    kit::setting(
        f,
        "Zoom speed",
        "How far each wheel step zooms",
        ROW,
        |f, r| {
            let names = ["Slowest", "Slow", "Normal", "Fast", "Fastest"];
            let mut i = ZOOM_SPEEDS
                .iter()
                .position(|v| *v == st.zoom_speed)
                .unwrap_or(2);
            if kit::choices(f, "settings/zoom-speed", r, &names, &mut i) {
                st.zoom_speed = ZOOM_SPEEDS[i];
            }
        },
    );
    kit::setting(f, "Zoom feel", "", ROW, |f, r| {
        let names = ["Smooth: glides", "Snappy: jumps"];
        let mut i = usize::from(!st.smooth_zoom);
        if kit::choices(f, "settings/zoom-feel", r, &names, &mut i) {
            st.smooth_zoom = i == 0;
        }
    });
    use crate::shell::engine::brushes::PEN_FEELS;
    kit::group(f, "Pressure");
    kit::setting(
        f,
        "Pen feel",
        "How hard to press for a full line",
        ROW,
        |f, r| {
            let names: Vec<&str> = PEN_FEELS.iter().map(|p| p.0).collect();
            // (a preset picked: its curve, to bend from; a bent one picks none)
            let near = PEN_FEELS.iter().position(|p| {
                (p.1 - st.pressure_firmness).abs() < 0.05
                    && (st.pressure_points.is_empty()
                        || st.pressure_points
                            == crate::shell::engine::brushes::firmness_points(p.1))
            });
            let mut i = near.unwrap_or(usize::MAX);
            if kit::choices(f, "settings/pen-feel", r, &names, &mut i) && i < PEN_FEELS.len() {
                st.pressure_firmness = PEN_FEELS[i].1;
                st.pressure_points = crate::shell::engine::brushes::firmness_points(PEN_FEELS[i].1);
            }
        },
    );
    kit::setting(
        f,
        "Calibrate the pen",
        &if st.pen_offset == [0.0, 0.0] {
            "On a pen display: tap five targets so strokes land under the tip".to_string()
        } else {
            format!(
                "The pen's readings move {:.0}, {:.0} px",
                st.pen_offset[0], st.pen_offset[1]
            )
        },
        ROW,
        |f, r| {
            let cw = kit::pill_width(f, "Calibrate");
            if kit::pill(
                f,
                "settings/pen-calibrate",
                Rect::new(r.x, r.y + (r.h - 40.0) / 2.0, cw, 40.0),
                "Calibrate",
                Kind::Secondary,
                true,
            ) {
                sw.calibrate = true;
            }
            let rw = kit::pill_width(f, "Reset");
            if kit::pill(
                f,
                "settings/pen-calibrate-reset",
                Rect::new(r.x + cw + 8.0, r.y + (r.h - 40.0) / 2.0, rw, 40.0),
                "Reset",
                Kind::Ghost,
                st.pen_offset != [0.0, 0.0],
            ) {
                st.pen_offset = [0.0, 0.0];
            }
        },
    );
    kit::setting(
        f,
        "Pressure curve",
        "Drag a point; click to add one, drag one off to take it away. The dot is your pen now.",
        196.0,
        |f, r| pressure_editor(f, st, r),
    );
    kit::group(f, "Smoothing");
    slider_row(
        f,
        "Smoothing: brush",
        "Wobbles shorter than the string never reach the paper",
        "settings/steady-brush",
        &mut st.smoothing.brush,
        (0.0, 1.0),
        |v| format!("{}%", (v * 100.0).round()),
    );
    kit::setting(
        f,
        "Stroke preview: brush",
        "While steady lines trail the pen, a thin line shows where the stroke is heading",
        ROW,
        |f, r| {
            let sm = &mut st.smoothing;
            if kit::switch(f, "settings/stroke-preview-brush", r, &mut sm.brush_preview) {
                // (Smudge goes with the brush)
                sm.smudge_preview = sm.brush_preview;
            }
        },
    );
    slider_row(
        f,
        "Smoothing: eraser",
        "Each painting tool keeps its own",
        "settings/steady-eraser",
        &mut st.smoothing.eraser,
        (0.0, 1.0),
        |v| format!("{}%", (v * 100.0).round()),
    );
    kit::setting(
        f,
        "Stroke preview: eraser",
        "The eraser's own",
        ROW,
        |f, r| {
            kit::switch(
                f,
                "settings/stroke-preview-eraser",
                r,
                &mut st.smoothing.eraser_preview,
            );
        },
    );
    slider_row(
        f,
        "Motion filtering",
        "Takes out the hand's tremor; the line doesn't trail behind",
        "settings/motion-filter",
        &mut st.motion_filter,
        (0.0, 1.0),
        |v| format!("{}%", (v * 100.0).round()),
    );
    slider_row(
        f,
        "Steady hands",
        "For a hand that shakes: wobbles and small back-and-forths taken out (the line follows a little behind)",
        "settings/steady-hands",
        &mut st.steady_hands,
        (0.0, 1.0),
        |v| {
            if v <= 0.0 {
                "Off".to_string()
            } else {
                format!("{}%", (v * 100.0).round())
            }
        },
    );
    slider_row(
        f,
        "Pressure smoothing",
        "Evens out a pen's shaky pressure",
        "settings/pressure-smoothing",
        &mut st.pressure_smoothing,
        (0.0, 1.0),
        |v| format!("{}%", (v * 100.0).round()),
    );
    kit::setting(
        f,
        "Draw ahead of the pen",
        "A short guess of where the line goes next, so it keeps up; off if it overshoots on sharp turns",
        ROW,
        |f, r| {
            kit::switch(f, "settings/pen-prediction", r, &mut st.pen_prediction);
        },
    );
    ring_setting(f, st, sw);
}

/// Daily drawing goals offered (minutes; 0: none).
pub const DRAWING_GOALS: [(&str, u32); 5] = [
    ("None", 0),
    ("15 m", 15),
    ("30 m", 30),
    ("1 h", 60),
    ("2 h", 120),
];

thread_local! {
    /// The pressure curve's point being dragged.
    static CURVE_DRAG: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Pen feel's curve (S18-T15): the pen's pressure across, the brush's up; its points dragged
/// (the ends only up and down), added with a click, taken away by dragging them off; the
/// pen's pressure now a dot on it.
fn pressure_editor(f: &mut Frame, st: &mut Settings, r: Rect) {
    use crate::shell::engine::brushes as br;
    let t = f.theme();
    let side = (r.h - 16.0).min(r.w).min(180.0);
    let b = Rect::new(r.x, r.y + (r.h - side) / 2.0, side, side);
    if st.pressure_points.len() < 2 {
        st.pressure_points = br::firmness_points(st.pressure_firmness);
    }
    let to = |p: [f32; 2]| (b.x + p[0] * b.w, b.bottom() - p[1] * b.h);
    let from = |x: f32, y: f32| {
        [
            ((x - b.x) / b.w).clamp(0.0, 1.0),
            ((b.bottom() - y) / b.h).clamp(0.0, 1.0),
        ]
    };
    // the box, its quarters, the straight line for reference
    f.put(Quad::rect(b.x, b.y, b.w, b.h, kit::well()).radius(8.0));
    for k in 1..4 {
        let u = k as f32 / 4.0;
        f.put(Quad::rect(b.x + u * b.w, b.y, 1.0, b.h, t.line));
        f.put(Quad::rect(b.x, b.y + u * b.h, b.w, 1.0, t.line));
    }
    let res = f.interact(id("settings/pressure-curve"), b.inset(-10.0));
    let p = f.pointer();
    let pts = st.pressure_points.clone();
    let near = |x: f32, y: f32| {
        pts.iter()
            .enumerate()
            .map(|(i, q)| {
                (i, {
                    let s = to(*q);
                    (s.0 - x).hypot(s.1 - y)
                })
            })
            .filter(|(_, d)| *d <= 12.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    if p.pressed && res.hovered {
        match near(p.x, p.y) {
            Some(i) => CURVE_DRAG.with(|c| c.set(Some(i))),
            None if b.contains(p.x, p.y) => {
                let mut v = pts.clone();
                v.push(from(p.x, p.y));
                st.pressure_points = br::clean_points(&v);
                let q = from(p.x, p.y);
                let i = st
                    .pressure_points
                    .iter()
                    .position(|x| (x[0] - q[0]).abs() < 1e-6);
                CURVE_DRAG.with(|c| c.set(i));
            }
            None => {}
        }
    }
    if let Some(i) = CURVE_DRAG.with(|c| c.get()) {
        if p.down && i < st.pressure_points.len() {
            let n = st.pressure_points.len();
            let mut q = from(p.x, p.y);
            // (the ends stay at the ends; one between stays between its neighbours)
            if i == 0 {
                q[0] = 0.0;
            } else if i == n - 1 {
                q[0] = 1.0;
            } else {
                let lo = st.pressure_points[i - 1][0] + 0.03;
                let hi = st.pressure_points[i + 1][0] - 0.03;
                q[0] = q[0].clamp(lo, hi.max(lo));
            }
            st.pressure_points[i] = q;
        } else if !p.down {
            // let go off the box (not an end): taken away
            let off = !b.inset(-24.0).contains(p.x, p.y);
            if off && i > 0 && i + 1 < st.pressure_points.len() {
                st.pressure_points.remove(i);
            }
            st.pressure_points = br::clean_points(&st.pressure_points);
            CURVE_DRAG.with(|c| c.set(None));
        }
    }
    // the curve
    let line: Vec<(f32, f32)> = (0..=48)
        .map(|k| {
            let x = k as f32 / 48.0;
            to([x, br::through(&st.pressure_points, x)])
        })
        .collect();
    for w in line.windows(2) {
        let (a, c) = (w[0], w[1]);
        let (dx, dy) = (c.0 - a.0, c.1 - a.1);
        let l = dx.hypot(dy).max(1e-3);
        let steps = (l / 1.5).ceil() as usize;
        for k in 0..=steps {
            let u = k as f32 / steps.max(1) as f32;
            let (x, y) = (a.0 + dx * u, a.1 + dy * u);
            f.put(Quad::rect(x - 1.25, y - 1.25, 2.5, 2.5, t.ink).radius(1.25));
        }
    }
    for q in &st.pressure_points {
        let (x, y) = to(*q);
        f.put(
            Quad::rect(x - 6.0, y - 6.0, 12.0, 12.0, t.card)
                .radius(6.0)
                .border(2.0, t.coral),
        );
    }
    // the pen now
    let raw = f32::from_bits(br::LAST_PEN_PRESSURE.load(std::sync::atomic::Ordering::Relaxed));
    if raw.is_finite() {
        let (x, y) = to([raw, br::through(&st.pressure_points, raw)]);
        f.put(Quad::rect(x - 5.0, y - 5.0, 10.0, 10.0, t.coral).radius(5.0));
    }
    // (while the pen's near, the curve keeps up with it)
    f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(50));
    let _ = res;
}

/// A setting with a slider and its value shown beside.
fn slider_row(
    f: &mut Frame,
    label: &str,
    hint: &str,
    name: &str,
    value: &mut f32,
    range: (f32, f32),
    shown: impl Fn(f32) -> String,
) {
    kit::setting(f, label, hint, ROW, |f, r| {
        let t = f.theme();
        let w = (r.w - 64.0).min(300.0);
        f.row_in(
            Rect::new(r.x, r.y + (r.h - 28.0) / 2.0, r.w, 28.0),
            12.0,
            |f| {
                let mut v = *value;
                if f.slider(name, &mut v, range.0, range.1, w).changed {
                    // (to two decimals, as the current app's steps)
                    *value = ((v * 100.0).round() / 100.0).clamp(range.0, range.1);
                }
                let l = f.lay_out(&shown(*value), &Style::body(13.0, t.ink).weight(600), None);
                let lr = f.alloc(l.width, 28.0);
                f.put_text(&l, lr.x, lr.y + (28.0 - l.height) / 2.0);
            },
        );
    });
}

fn brushes_section(f: &mut Frame, st: &mut Settings, now_brush: &str) {
    use crate::shell::engine::brushes as br;
    // the brush a new project starts with: the one in use now, or the usual round nib
    let current = if st.default_brush.is_empty() {
        br::STARTING_BRUSH.to_string()
    } else {
        st.default_brush.clone()
    };
    kit::group(f, "New projects");
    kit::setting(
        f,
        "New projects start with",
        &br::name(&current),
        ROW,
        |f, r| {
            let a = "The brush in use now";
            let wa = kit::pill_width(f, a);
            let y = r.y + (r.h - 36.0) / 2.0;
            if kit::pill(
                f,
                "settings/default-brush",
                Rect::new(r.x, y, wa, 36.0),
                a,
                Kind::Secondary,
                current != now_brush,
            ) {
                st.default_brush = if now_brush == br::STARTING_BRUSH {
                    String::new()
                } else {
                    now_brush.to_string()
                };
            }
            let b = "The round nib";
            let wb = kit::pill_width(f, b);
            if kit::pill(
                f,
                "settings/default-brush-usual",
                Rect::new(r.x + wa + 8.0, y, wb, 36.0),
                b,
                Kind::Ghost,
                !st.default_brush.is_empty(),
            ) {
                st.default_brush.clear();
            }
        },
    );
    // a mouse's strokes taper (it has no pressure to make points with) with a brush that
    // has no taper of its own
    kit::group(f, "Strokes");
    slider_row(
        f,
        "Mouse strokes taper",
        "For brushes with no taper of their own",
        "settings/mouse-taper",
        &mut st.mouse_taper,
        (0.0, 100.0),
        |v| {
            if v < 1.0 {
                "Off".into()
            } else {
                format!("{} px", v.round())
            }
        },
    );
    kit::setting(f, "Ask before deleting a brush", "", ROW, |f, r| {
        kit::switch(f, "settings/ask-delete", r, &mut st.ask_to_delete);
    });
    use crate::settings::Cursor;
    use crate::shell::engine::brushes::SIZE_TOPS;
    kit::group(f, "Pointer");
    kit::setting(
        f,
        "Pointer over the canvas",
        "With the brush and eraser (every other tool shows its own icon)",
        ROW,
        |f, r| {
            let mut i = match st.cursor {
                Cursor::Outline => 0,
                Cursor::Crosshair => 1,
                Cursor::Dot => 2,
            };
            if kit::choices(
                f,
                "settings/cursor",
                r,
                &["Brush outline", "Crosshair", "Dot"],
                &mut i,
            ) {
                st.cursor = [Cursor::Outline, Cursor::Crosshair, Cursor::Dot][i];
            }
        },
    );
    kit::setting(f, "Show it while drawing", "", ROW, |f, r| {
        kit::switch(
            f,
            "settings/cursor-painting",
            r,
            &mut st.cursor_while_painting,
        );
    });
    kit::setting(
        f,
        "A small brush shows a crosshair",
        "Off: a dot",
        ROW,
        |f, r| {
            kit::switch(
                f,
                "settings/crosshair-small",
                r,
                &mut st.crosshair_when_small,
            );
        },
    );
    kit::group(f, "Size");
    kit::setting(
        f,
        "Largest brush size",
        "The size slider and keys stop there",
        ROW,
        |f, r| {
            let names: Vec<String> = SIZE_TOPS
                .iter()
                .map(|k| format!("{}%", (k * 100.0).round()))
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut i = SIZE_TOPS
                .iter()
                .position(|v| (*v - st.max_brush_size).abs() < 0.01)
                .unwrap_or(SIZE_TOPS.len() - 1);
            if kit::choices(f, "settings/max-size", r, &names, &mut i) {
                st.max_brush_size = SIZE_TOPS[i];
            }
        },
    );
    kit::setting(
        f,
        "Size per brush",
        "Each brush keeps its size and opacity",
        ROW,
        |f, r| {
            kit::switch(f, "settings/per-brush", r, &mut st.per_brush_size);
        },
    );
    kit::setting(
        f,
        "Brush follows zoom",
        "Same size on screen at any zoom",
        ROW,
        |f, r| {
            kit::switch(f, "settings/follows-zoom", r, &mut st.brush_follows_zoom);
        },
    );
    kit::group(f, "Editing strokes");
    kit::setting(
        f,
        "Editable strokes per layer",
        "Strokes you can move and restyle",
        ROW,
        |f, r| {
            const COUNTS: [u32; 5] = [0, 50, 200, 500, 2000];
            let names = ["Off", "50", "200", "500", "2000"];
            let mut i = COUNTS
                .iter()
                .position(|&n| n >= st.editable_strokes)
                .unwrap_or(COUNTS.len() - 1);
            if kit::choices(f, "settings/editable-strokes", r, &names, &mut i) {
                st.editable_strokes = COUNTS[i];
            }
        },
    );
    kit::setting(
        f,
        "Hold on a stroke to move it",
        "Hold still on a stroke to lift it",
        ROW,
        |f, r| {
            kit::switch(f, "settings/hold-to-move", r, &mut st.hold_to_move);
        },
    );
    kit::setting(
        f,
        "Hold the pen still to pick a colour",
        "Off a stroke: the colour there, as the eyedropper (it picks as you move, and on lift)",
        ROW,
        |f, r| {
            kit::switch(f, "settings/hold-to-pick", r, &mut st.hold_to_pick);
        },
    );
    kit::setting(
        f,
        "Brush name over the canvas",
        "The pill at the top left with the brush, its size and opacity (Studio)",
        ROW,
        |f, r| {
            kit::switch(f, "settings/brush-pill", r, &mut st.brush_pill);
        },
    );
    kit::group(f, "Undo");
    kit::setting(f, "Undo steps", "More takes more memory", ROW, |f, r| {
        const STEPS: [u32; 5] = [20, 60, 100, 200, 500];
        let names = ["20", "60", "100", "200", "500"];
        let mut i = STEPS
            .iter()
            .position(|&n| n >= st.undo_steps)
            .unwrap_or(STEPS.len() - 1);
        if kit::choices(f, "settings/undo-steps", r, &names, &mut i) {
            st.undo_steps = STEPS[i];
        }
    });
    kit::group(f, "Shapes");
    kit::setting(
        f,
        "Snap shapes",
        "Hold still at a stroke’s end",
        ROW,
        |f, r| {
            kit::switch(f, "settings/quick-shape", r, &mut st.quick_shape);
        },
    );
    {
        let mut ms = st.shape_hold_ms as f32;
        slider_row(
            f,
            "Hold to snap",
            "How long to rest at a stroke's end",
            "settings/shape-hold",
            &mut ms,
            (200.0, 1500.0),
            |v| format!("{:.2} s", (v / 50.0).round() * 0.05),
        );
        st.shape_hold_ms = ((ms / 50.0).round() * 50.0) as u32;
    }
    kit::setting(
        f,
        "Curved shapes",
        "Corners become smooth curves",
        ROW,
        |f, r| {
            kit::switch(f, "settings/shape-curve", r, &mut st.shape_curve);
        },
    );
}

// ---- Keyboard shortcuts ----

/// Every action's key, by group; Change waits for a new one (Escape: not after all), Reset
/// puts the usual one back. A key another action has is named, and the user chooses (the
/// current app's).
fn keys_section(f: &mut Frame, st: &mut Settings, sw: &mut SettingsWin, area: Rect) {
    use crate::shell::shortcuts::{self as sc, ACTIONS, GROUPS};
    let t = f.theme();
    // a key pressed for the action waiting
    if let (Some(aid), Some((name, ctrl, shift, alt))) = (sw.capturing, sw.pressed.take()) {
        if name == "Escape" {
            sw.capturing = None;
            sw.refused.clear();
        } else if let Some(combo) = sc::combo_of(&name, ctrl, shift, alt) {
            if let Some(why) = sc::kept_for(&combo) {
                sw.refused = format!("{combo} is kept for {why}. Press another key.");
            } else {
                sw.refused.clear();
                sw.capturing = None;
                if combo != sc::key_of(&st.keys, aid) {
                    let others = sc::clashes(&st.keys, aid, &combo);
                    if others.is_empty() {
                        st.keys.insert(aid.into(), combo);
                    } else {
                        sw.taken = Some((aid, combo, others));
                    }
                }
            }
        }
    }
    let label = |id: &'static str| -> &'static str { sc::action(id).map_or(id, |a| a.label) };
    let intro = "Change, then press the new key or combo (Shift + S, Ctrl + Alt + U…; Esc to stop). A key another action has is named, and you choose.";
    // (found by an action's name or its key, #1150)
    f.text_field(
        "settings/keys/find",
        &mut sw.keys_find,
        "Find a shortcut: an action or a key",
        area.w - 12.0,
    );
    let find = sw.keys_find.trim().to_lowercase();
    let shows = |st: &Settings, a: &sc::Shortcut| {
        find.is_empty()
            || a.label.to_lowercase().contains(&find)
            || a.group.to_lowercase().contains(&find)
            || sc::key_of(&st.keys, a.id).to_lowercase().contains(&find)
    };
    let list_h = (area.bottom() - f.remaining().y).max(120.0);
    let il = f.lay_out(intro, &Style::body(13.0, subtle()), Some(area.w - 12.0));
    let row_h = 40.0;
    let head_h = 34.0;
    let extra = |sw: &SettingsWin, id: &str| -> f32 {
        let mut e = 0.0;
        if sw.capturing == Some(id) && !sw.refused.is_empty() {
            e += 22.0;
        }
        if sw.taken.as_ref().is_some_and(|x| x.0 == id) {
            e += 78.0;
        }
        e
    };
    let mut content = il.height + 12.0 + if sw.swapped.is_empty() { 0.0 } else { 26.0 };
    for g in GROUPS {
        if !ACTIONS.iter().any(|a| a.group == g && shows(st, a)) {
            continue;
        }
        content += head_h;
        for a in ACTIONS.iter().filter(|a| a.group == g && shows(st, a)) {
            content += row_h + extra(sw, a.id);
        }
    }
    if content <= il.height + 40.0 {
        content += 30.0;
    }
    let mut take: Option<(&'static str, String, Vec<&'static str>)> = None;
    let mut keep_taken = true;
    f.scroll_area("settings/keys", list_h, content, |f| {
        let top = f.alloc(0.0, content);
        let mut y = top.y;
        f.put_text(&il, top.x, y);
        y += il.height + 12.0;
        if !sw.swapped.is_empty() {
            let l = f.lay_out(
                &sw.swapped,
                &Style::body(13.0, t.ink).weight(600),
                Some(top.w),
            );
            f.put_text(&l, top.x, y);
            y += 26.0;
        }
        if !find.is_empty() && !ACTIONS.iter().any(|a| shows(st, a)) {
            let l = f.lay_out(
                &format!("No shortcut has \"{}\".", sw.keys_find.trim()),
                &Style::body(14.0, subtle()),
                Some(top.w),
            );
            f.put_text(&l, top.x, y);
        }
        for g in GROUPS {
            if !ACTIONS.iter().any(|a| a.group == g && shows(st, a)) {
                continue;
            }
            let l = f.lay_out(g, &Style::display(16.0, t.ink).weight(800), None);
            f.put_text(&l, top.x, y + head_h - l.height - 6.0);
            y += head_h;
            let in_group: Vec<_> = ACTIONS
                .iter()
                .filter(|a| a.group == g && shows(st, a))
                .collect();
            for a in in_group {
                let r = Rect::new(top.x, y, top.w, row_h);
                let l = f.lay_out(
                    a.label,
                    &Style::body(14.0, t.ink).weight(500),
                    Some(r.w * 0.5),
                );
                f.put_text(&l, r.x, r.y + (row_h - l.height) / 2.0);
                // the key, as a key cap
                let waiting = sw.capturing == Some(a.id);
                let text = if waiting {
                    "Press a key or a combo…".to_string()
                } else {
                    sc::key_of(&st.keys, a.id).to_string()
                };
                let kl = f.lay_out(&text, &Style::body(13.0, t.ink).weight(700), None);
                let kx = r.x + r.w * 0.5;
                let kr = Rect::new(kx, r.y + 5.0, kl.width + 20.0, row_h - 10.0);
                // (a click on the key changes it too, as Change does)
                let key_name = format!("settings/keys/{}/key", a.id);
                let key_clicked = f.interact(id(&key_name), kr).clicked;
                f.describe(
                    &key_name,
                    krayumi_ui::a11y::Role::Button,
                    &format!("{}: {} (click to change)", a.label, text),
                );
                f.put(
                    Quad::rect(
                        kr.x,
                        kr.y,
                        kr.w,
                        kr.h,
                        if waiting {
                            alpha(t.coral, 0.16)
                        } else {
                            well()
                        },
                    )
                    .radius(8.0),
                );
                f.put_text(&kl, kr.x + 10.0, kr.y + (kr.h - kl.height) / 2.0);
                // Change (Cancel while waiting), Reset when it isn't the usual one
                let bx = r.right() - 168.0;
                let change = if waiting { "Cancel" } else { "Change" };
                if kit::pill(
                    f,
                    &format!("settings/keys/{}/change", a.id),
                    Rect::new(bx, r.y + 4.0, 84.0, row_h - 8.0),
                    change,
                    Kind::Ghost,
                    true,
                ) || (key_clicked && !waiting)
                {
                    sw.swapped.clear();
                    sw.refused.clear();
                    keep_taken = false;
                    sw.capturing = if waiting { None } else { Some(a.id) };
                    sw.pressed = None;
                }
                if sc::key_of(&st.keys, a.id) != a.key
                    && kit::pill(
                        f,
                        &format!("settings/keys/{}/reset", a.id),
                        Rect::new(bx + 88.0, r.y + 4.0, 76.0, row_h - 8.0),
                        "Reset",
                        Kind::Ghost,
                        true,
                    )
                {
                    st.keys.insert(a.id.into(), a.key.into());
                }
                y += row_h;
                if waiting && !sw.refused.is_empty() {
                    let l = f.lay_out(
                        &sw.refused,
                        &Style::body(12.0, t.coral).weight(600),
                        Some(r.w),
                    );
                    f.put_text(&l, r.x, y);
                    y += 22.0;
                }
                if let Some((tid, combo, others)) = sw.taken.clone()
                    && tid == a.id
                {
                    let who: Vec<String> = others
                        .iter()
                        .map(|o| {
                            format!("{} ({})", label(o), sc::action(o).map_or("", |x| x.group))
                        })
                        .collect();
                    let l = f.lay_out(
                        &format!("{combo} is already used by {}.", who.join(" and ")),
                        &Style::body(13.0, t.ink).weight(600),
                        Some(r.w),
                    );
                    f.put_text(&l, r.x, y + 4.0);
                    let by = y + 4.0 + l.height + 8.0;
                    let mut x = r.x;
                    for (name, text) in [
                        ("use", "Use it here"),
                        ("another", "Pick another"),
                        ("cancel", "Cancel"),
                    ] {
                        let w = kit::pill_width(f, text);
                        let br = Rect::new(x, by, w, 34.0);
                        x += w + 8.0;
                        if kit::pill(
                            f,
                            &format!("settings/keys/taken/{name}"),
                            br,
                            text,
                            if name == "use" {
                                Kind::Primary
                            } else {
                                Kind::Ghost
                            },
                            true,
                        ) {
                            keep_taken = false;
                            match name {
                                "use" => take = Some((tid, combo.clone(), others.clone())),
                                "another" => sw.capturing = Some(tid),
                                _ => {}
                            }
                        }
                    }
                    y += 78.0;
                }
            }
        }
    });
    if !keep_taken {
        sw.taken = None;
    }
    // the key taken here: the actions that had it get this one's old key
    if let Some((aid, combo, others)) = take {
        let old = sc::key_of(&st.keys, aid).to_string();
        for o in &others {
            st.keys.insert((*o).into(), old.clone());
        }
        st.keys.insert(aid.into(), combo);
        let names: Vec<&str> = others.iter().map(|o| label(o)).collect();
        sw.swapped = format!(
            "{} now {} {old}.",
            names.join(" and "),
            if names.len() > 1 { "use" } else { "uses" }
        );
    }
}

fn files_section(f: &mut Frame, st: &mut Settings, sw: &mut SettingsWin) {
    let t = f.theme();
    kit::group(f, "Saving");
    kit::setting(
        f,
        "Recovery copy",
        "A recovery copy after a crash",
        ROW,
        |f, r| {
            let names = ["Never", "10 s", "20 s", "1 min", "5 min"];
            let mut i = AUTOSAVE_CHOICES
                .iter()
                .position(|v| *v == st.autosave_seconds)
                .unwrap_or(2);
            if kit::choices(f, "settings/autosave", r, &names, &mut i) {
                st.autosave_seconds = AUTOSAVE_CHOICES[i];
            }
        },
    );
    kit::setting(
        f,
        "Versions kept",
        "Earlier saves, in File › Versions…",
        ROW,
        |f, r| {
            let w = (r.w - 64.0).min(300.0);
            f.row_in(
                Rect::new(r.x, r.y + (r.h - 28.0) / 2.0, r.w, 28.0),
                12.0,
                |f| {
                    let mut v = st.versions_kept as f32;
                    if f.slider("settings/versions", &mut v, 0.0, VERSIONS_MAX as f32, w)
                        .changed
                    {
                        st.versions_kept = v.round() as u32;
                    }
                    let text = match st.versions_kept {
                        0 => "None".to_string(),
                        n => n.to_string(),
                    };
                    let l = f.lay_out(&text, &Style::body(13.0, t.ink).weight(600), None);
                    let lr = f.alloc(l.width, 28.0);
                    f.put_text(&l, lr.x, lr.y + (28.0 - l.height) / 2.0);
                },
            );
        },
    );
    // new projects: three fields, kept once they're right
    let fields = sw.fields.get_or_insert_with(|| {
        [
            st.new_width.to_string(),
            st.new_height.to_string(),
            st.new_fps.to_string(),
        ]
    });
    kit::group(f, "New projects");
    kit::setting(
        f,
        "New projects",
        "Width × height (px) and frames a second",
        ROW,
        |f, r| {
            let fw = ((r.w - 2.0 * 8.0) / 3.0).min(96.0);
            for (k, v) in fields.iter_mut().enumerate() {
                let x = r.x + k as f32 * (fw + 8.0);
                f.column_in(Rect::new(x, r.y + (r.h - 44.0) / 2.0, fw, 44.0), 0.0, |f| {
                    f.text_field(&format!("settings/new/{k}"), v, "", fw);
                });
            }
        },
    );
    if let Some((w, h, fps)) = files::parse_size(&format!(
        "{}x{}@{}",
        fields[0].trim(),
        fields[1].trim(),
        fields[2].trim()
    )) {
        (st.new_width, st.new_height, st.new_fps) = (w, h, fps);
    } else {
        kit::text(
            f,
            &format!(
                "Sides {SIDE_MIN}–{} px, 1–{FPS_MAX} frames a second.",
                crate::shell::engine::canvas_size::most()
            ),
            12.0,
            t.coral,
            600,
        );
    }
    // memory for frames: the drawings kept out of the painter, the rest on disk
    kit::group(f, "Memory");
    kit::setting(
        f,
        "Memory for frames, at most",
        "Past it, drawings wait on disk",
        ROW,
        |f, r| {
            const MB: [u32; 5] = [512, 1024, 2048, 4096, 8192];
            let names = ["0.5 GB", "1 GB", "2 GB", "4 GB", "8 GB"];
            let mut i = MB
                .iter()
                .position(|v| *v >= st.frame_memory_mb)
                .unwrap_or(4);
            if kit::choices(f, "settings/frame-memory", r, &names, &mut i) {
                st.frame_memory_mb = MB[i];
            }
        },
    );
    kit::setting(
        f,
        "Frames past it go to",
        "Empty: the app's cache folder",
        ROW,
        |f, r| {
            let w = r.w.min(380.0);
            f.column_in(
                Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, w, 44.0),
                0.0,
                |f| {
                    let mut v = st.frames_folder.clone();
                    if f.text_field("settings/frames-folder", &mut v, "/mnt/big-disk/krayumi", w)
                        .changed
                    {
                        st.frames_folder = v;
                    }
                },
            );
        },
    );
    // where the file dialogs start
    kit::group(f, "Folders");
    kit::setting(
        f,
        "Projects folder",
        "Where Open, Save and Export start",
        ROW,
        |f, r| {
            let w = r.w.min(380.0);
            f.column_in(
                Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, w, 44.0),
                0.0,
                |f| {
                    let mut v = st.project_folder.clone();
                    if f.text_field("settings/project-folder", &mut v, "/home/you/Drawings", w)
                        .changed
                    {
                        st.project_folder = v;
                    }
                },
            );
        },
    );
    let dir = st.project_folder.trim();
    if !dir.is_empty() && !std::path::Path::new(dir).is_dir() {
        kit::text(
            f,
            "There's no such folder: the dialogs start where the system says.",
            12.0,
            t.coral,
            600,
        );
    }
    // exports: the format the dialog starts on, videos' quality, the credits
    kit::group(f, "Export");
    kit::setting(
        f,
        "Export starts on",
        "The format the Export dialog picks first",
        ROW,
        |f, r| {
            let ids = [
                "mp4", "prores", "webm", "gif", "apng", "png", "psd", "layers",
            ];
            let names = [
                "MP4",
                "ProRes",
                "WebM",
                "GIF",
                "APNG",
                "PNG",
                "PSD",
                "PNG layers",
            ];
            let mut i = ids.iter().position(|x| *x == st.export_format).unwrap_or(0);
            if kit::choices(f, "settings/export-format", r, &names, &mut i) {
                st.export_format = ids[i].into();
            }
        },
    );
    kit::setting(
        f,
        "Video quality",
        "Best makes bigger files",
        ROW,
        |f, r| {
            let ids = ["best", "good", "small"];
            let names = ["Best", "Good", "Small files"];
            let mut i = ids
                .iter()
                .position(|x| *x == st.export_quality)
                .unwrap_or(0);
            if kit::choices(f, "settings/export-quality", r, &names, &mut i) {
                st.export_quality = ids[i].into();
            }
        },
    );
    kit::setting(
        f,
        "Credits in exports",
        "Your name and who drew with you",
        ROW,
        |f, r| {
            kit::switch(f, "settings/export-credits", r, &mut st.export_credits);
        },
    );
    f.alloc(0.0, 6.0);
    kit::text(f, "Where the app keeps its files", 14.0, t.ink, 600);
    for (what, dir) in [
        ("Settings and recent projects", crate::paths::config_dir()),
        ("Recovery copies and versions", crate::paths::state_dir()),
    ] {
        kit::text(
            f,
            &format!("{what}: {}", dir.display()),
            12.0,
            subtle(),
            500,
        );
    }
}

fn together(f: &mut Frame, st: &mut Settings) {
    let t = f.theme();
    kit::group(f, "Live collaboration");
    kit::setting(
        f,
        "Your name",
        "What the others see when you draw together",
        ROW,
        |f, r| {
            let w = r.w.min(320.0);
            f.column_in(
                Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, w, 44.0),
                0.0,
                |f| {
                    let mut name = st.share_name.clone();
                    if f.text_field("settings/share-name", &mut name, "Your name", w)
                        .changed
                    {
                        st.share_name = name.chars().take(40).collect();
                    }
                },
            );
        },
    );
    kit::text(
        f,
        "This computer is the same member as in the current app: the others still know you.",
        12.0,
        subtle(),
        500,
    );
    kit::setting(
        f,
        "Your own relay",
        "Empty: the public relays",
        ROW,
        |f, r| {
            let w = r.w.min(360.0);
            f.column_in(
                Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, w, 44.0),
                0.0,
                |f| {
                    let mut v = st.share_relay.clone();
                    if f.text_field("settings/relay", &mut v, "https://relay.example.com", w)
                        .changed
                    {
                        st.share_relay = v.chars().take(200).collect();
                    }
                },
            );
        },
    );
    if !st.share_relay.trim().is_empty()
        && crate::shell::engine::together::net::clean_relay(&st.share_relay).is_none()
    {
        kit::text(
            f,
            "That isn't a relay's address (https, and a name like relay.example.com): the public relays are used.",
            12.0,
            t.coral,
            600,
        );
    }
}

// ---- About and the licences ----

/// The licences of everything built into the app (generated: `tools/licences/notices.sh`).
pub const NOTICES: &str = include_str!("../../licences/third-party.txt");

/// The app's privacy policy (docs/app/PRIVACY.md): every time it goes online, and what it
/// sends.
pub const PRIVACY: &str = include_str!("../../../../docs/app/PRIVACY.md");

/// Krayumi's promises (S15-T19, docs/app/PROMISES.md): free forever, your files are yours,
/// offline with no account, every system an equal; krayumi.com shows the same page.
pub const PROMISES: &str = include_str!("../../../../docs/app/PROMISES.md");

const ABOUT_SIZE: (f32, f32) = (680.0, 700.0);

/// The supporters' names for the credits (S17-T12): `assets/credits/supporters.txt`, one a
/// line, taken from krayumi.com before each release (tools/release/supporters.mjs).
const SUPPORTERS_FILE: &str = include_str!("../../assets/credits/supporters.txt");

/// The supporters listed in About, in the file's order (comments and blank lines left out).
pub fn supporters() -> Vec<&'static str> {
    SUPPORTERS_FILE
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The credits, a paragraph each: (heading, text).
pub const CREDITS: &[(&str, &str)] = &[
    (
        "Brushes",
        "The brushes paint with a port of the MyPaint brush engine. Most come from these \
         packs, all CC0 (no rights reserved; renamed here): the MyPaint brush pack, by its \
         artists (the MyPaint team, David Revoy, Brien Dieterle, Guillaume Loussarévian, \
         Ramón Miranda, Marcelo “Tanda” Cerviño); Aotz, by Anderson Prado; Dirty, by Anna \
         Timm; Concept Design, by Ramón Miranda (its brush settings). The Animation set and \
         Hair strands are Krayumi’s own.",
    ),
    (
        "Fonts",
        "Bricolage Grotesque and Inter, under the SIL Open Font License 1.1.",
    ),
    (
        "Video",
        "Video export uses the FFmpeg installed on this computer. It isn’t part of \
         Krayumi: its own licence applies (LGPL or GPL, as it was built).",
    ),
];

fn about(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.about.open;
    let mut was = s.dialogs.about.was;
    let a = &mut s.dialogs.about;
    let check_updates = &mut s.settings.check_updates;
    let update = &mut s.update;
    kit::modal(
        f,
        "dialog/about",
        &mut open,
        &mut was,
        win,
        ABOUT_SIZE,
        if a.privacy {
            "Privacy"
        } else if a.promises {
            "Our promises"
        } else if a.licences {
            "Licences"
        } else {
            "About Krayumi"
        },
        |f| {
            let t = f.theme();
            if a.licences || a.privacy || a.promises {
                let area = f.remaining();
                let back = Rect::new(area.x, area.y, kit::pill_width(f, "Back"), 44.0);
                if kit::pill(f, "dialog/about/back", back, "Back", Kind::Secondary, true) {
                    a.licences = false;
                    a.privacy = false;
                    a.promises = false;
                }
                f.alloc(0.0, 44.0);
                let view = f.remaining();
                if a.privacy {
                    text_view(f, view, PRIVACY, "dialog/about/privacy-text");
                } else if a.promises {
                    text_view(f, view, PROMISES, "dialog/about/promises-text");
                } else {
                    text_view(f, view, NOTICES, "dialog/about/notices");
                }
                return;
            }
            let row = f.alloc(0.0, 56.0);
            f.put(Quad::rect(row.x, row.y + 6.0, 44.0, 44.0, t.coral).radius(14.0));
            f.icon(
                crate::shell::header::PENCIL,
                row.x + 12.0,
                row.y + 18.0,
                20.0,
                t.on_coral,
            );
            kit::put_line(
                f,
                "Krayumi",
                row.x + 60.0,
                row.y + 6.0,
                20.0,
                t.ink,
                800,
                None,
            );
            kit::put_line(
                f,
                &format!("Version {} · beta, native", env!("CARGO_PKG_VERSION")),
                row.x + 60.0,
                row.y + 32.0,
                13.0,
                subtle(),
                600,
                None,
            );
            kit::text(
                f,
                "A drawing and frame-by-frame animation app.",
                14.0,
                t.ink,
                500,
            );
            for (h, body) in CREDITS {
                f.alloc(0.0, 2.0);
                kit::text(f, h, 14.0, t.ink, 700);
                kit::text(f, body, 13.0, subtle(), 500);
            }
            // the subscribers who chose to be listed (S17-T12): thank you
            let names = supporters();
            if !names.is_empty() {
                f.alloc(0.0, 2.0);
                kit::text(f, "Supporters", 14.0, t.ink, 700);
                kit::text(
                    f,
                    &format!("Thank you for keeping Krayumi going: {}.", names.join(", ")),
                    13.0,
                    subtle(),
                    500,
                );
            }
            f.alloc(0.0, 2.0);
            kit::text(
                f,
                &format!(
                    "Built from {} open-source Rust crates. Their licences come with the app.",
                    notice_count()
                ),
                13.0,
                subtle(),
                500,
            );
            // updates from the website (the current app's switch and Check now), and the
            // licences, side by side under it
            f.alloc(0.0, 2.0);
            f.toggle(
                "dialog/about/check-updates",
                "Tell me when there's a new version",
                &mut *check_updates,
            );
            let row = f.alloc(0.0, 44.0);
            let w1 = kit::pill_width(f, "Check now");
            let b1 = Rect::new(row.x, row.y, w1, 44.0);
            if kit::pill(
                f,
                "dialog/about/check-now",
                b1,
                "Check now",
                Kind::Secondary,
                true,
            ) {
                update.asks.push(crate::shell::update_ui::UpdateAsk::Check);
                update.checks += 1;
            }
            let w2 = kit::pill_width(f, "Licences");
            let b2 = Rect::new(b1.right() + 10.0, row.y, w2, 44.0);
            if kit::pill(
                f,
                "dialog/about/licences",
                b2,
                "Licences",
                Kind::Secondary,
                true,
            ) {
                a.licences = true;
            }
            let w3 = kit::pill_width(f, "Privacy");
            let b3 = Rect::new(b2.right() + 10.0, row.y, w3, 44.0);
            if kit::pill(
                f,
                "dialog/about/privacy",
                b3,
                "Privacy",
                Kind::Secondary,
                true,
            ) {
                a.privacy = true;
            }
            let w4 = kit::pill_width(f, "Our promises");
            let b4 = Rect::new(b3.right() + 10.0, row.y, w4, 44.0);
            if kit::pill(
                f,
                "dialog/about/promises",
                b4,
                "Our promises",
                Kind::Secondary,
                true,
            ) {
                a.promises = true;
            }
            if let Some(line) = &update.checked {
                kit::text(f, line, 13.0, subtle(), 500);
            }
        },
    );
    // (closed: it opens on About again, never on the page it was left on)
    if !open {
        s.dialogs.about.licences = false;
        s.dialogs.about.privacy = false;
        s.dialogs.about.promises = false;
    }
    s.dialogs.about.open = open;
    s.dialogs.about.was = was;
}

/// How many crates the notices name.
pub fn notice_count() -> usize {
    NOTICES
        .lines()
        .filter(|l| l.starts_with("- ") && l.contains(" (") && l.ends_with(')'))
        .count()
}

/// The notices, scrolled; only the lines in view are laid out.
fn text_view(f: &mut Frame, view: Rect, text: &str, key: &str) {
    let t = f.theme();
    const LINE: f32 = 17.0;
    let lines: Vec<&str> = text.lines().collect();
    let content = lines.len() as f32 * LINE;
    let max = (content - view.h).max(0.0);
    let free = true;
    let off = f.glide_scroll(key, view, max, free);
    f.put(Quad::rect(view.x, view.y, view.w, view.h, well()).radius(14.0));
    let start = f.here();
    let first = (off / LINE).floor() as usize;
    let last = (((off + view.h) / LINE).ceil() as usize + 1).min(lines.len());
    for (i, l) in lines.iter().enumerate().take(last).skip(first) {
        let y = view.y + 8.0 + i as f32 * LINE - off;
        let (size, weight, color) = if l.starts_with("## ") || l.starts_with("# ") {
            (13.0, 700, t.ink)
        } else {
            (12.0, 500, subtle())
        };
        let text = l.trim_start_matches('#').trim_start();
        kit::put_line(f, text, view.x + 14.0, y, size, color, weight, None);
    }
    f.clip_from(start, view.inset(4.0));
    let _ = off;
    f.scroll_bar(
        key,
        Rect::new(view.right() - 8.0, view.y, 4.0, view.h),
        view.h,
        max,
        alpha(t.ink, 0.25),
        24.0,
    );
}

// ---- Versions (File › Versions…) ----

const VERSIONS_SIZE: (f32, f32) = (620.0, 600.0);

fn versions(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.project.versions_open;
    let mut was = s.dialogs.versions_was;
    let mut picked = None;
    let list = s.project.versions.clone();
    let name = s.project.name.clone();
    let kept = s.settings.versions_kept;
    let mut br = s.branches.clone();
    let mut ask: Option<String> = None;
    kit::modal(
        f,
        "dialog/versions",
        &mut open,
        &mut was,
        win,
        VERSIONS_SIZE,
        "Versions",
        |f| {
            let t = f.theme();
            // saves kept, or the project's branches
            let tr = f.alloc(0.0, t.control_height);
            kit::choices(
                f,
                "dialog/versions/tab",
                tr,
                &["Saves", "Branches"],
                &mut br.tab,
            );
            if br.tab == 1 {
                ask = crate::shell::branches_ui::tab(f, &mut br);
                return;
            }
            kit::text(
                f,
                &format!(
                    "Each save of {name} keeps the file it replaces ({}). One opens as {name}, \
                     its changes unsaved.",
                    match kept {
                        0 => "none are kept now: Settings › Files".to_string(),
                        n => format!("the newest {n}"),
                    }
                ),
                13.0,
                subtle(),
                500,
            );
            let Some(list) = list else {
                kit::text(f, "…", 14.0, subtle(), 500);
                return;
            };
            if list.is_empty() {
                kit::text(f, "No earlier versions yet.", 14.0, t.ink, 600);
                return;
            }
            let view = f.remaining();
            const ROW_H: f32 = 76.0;
            let content = list.len() as f32 * ROW_H;
            let key = "dialog/versions/scroll";
            let max = (content - view.h).max(0.0);
            let off = f.glide_scroll(key, view, max, true);
            let start = f.here();
            let now = std::time::SystemTime::now();
            for (i, v) in list.iter().enumerate() {
                let y = view.y + i as f32 * ROW_H - off;
                if y + ROW_H < view.y || y > view.bottom() {
                    continue;
                }
                let row = Rect::new(view.x, y, view.w, 64.0);
                kit::thumb(
                    f,
                    &format!("versions/{}", v.path.display()),
                    Rect::new(row.x, row.y, 88.0, 64.0),
                    v.thumb.as_ref(),
                    12.0,
                );
                let when = v
                    .modified
                    .map_or_else(String::new, |m| listing::ago(m, now));
                kit::put_line(
                    f,
                    &when,
                    row.x + 104.0,
                    row.y + 10.0,
                    15.0,
                    t.ink,
                    700,
                    None,
                );
                let mut d = vec![listing::bytes(v.bytes)];
                if let Some((w, h)) = v.size {
                    d.insert(0, format!("{w} × {h}"));
                }
                kit::put_line(
                    f,
                    &d.join(" · "),
                    row.x + 104.0,
                    row.y + 34.0,
                    13.0,
                    subtle(),
                    500,
                    None,
                );
                let ow = kit::pill_width(f, "Open");
                let inside = view.contains(f.pointer().x, f.pointer().y);
                if kit::pill(
                    f,
                    &format!("dialog/versions/{i}"),
                    Rect::new(row.right() - ow, row.y + 10.0, ow, 44.0),
                    "Open",
                    Kind::Secondary,
                    true,
                ) && inside
                {
                    picked = Some(v.path.clone());
                }
            }
            f.clip_from(start, view);
        },
    );
    if picked.is_some() {
        open = false;
        was = false;
        f.close();
    }
    s.project.versions_open = open;
    s.dialogs.versions_was = was;
    s.branches.tab = br.tab;
    s.branches.new_name = br.new_name;
    if let Some(a) = ask {
        // (switching opens another branch in place: the window goes so it shows)
        if a.starts_with("Branches: switch ") {
            s.project.versions_open = false;
        }
        s.actions.push(Action::Other(a));
    }
    if let Some(p) = picked {
        s.actions.push(Action::File(format!(
            "{}{}",
            files::OPEN_VERSION,
            p.to_string_lossy()
        )));
    }
}

// ---- Project settings ----

const PROJECT_SIZE: (f32, f32) = (620.0, 720.0);

/// File › Project settings…'s frame rates offered as buttons.
const RATES: [u32; 6] = [8, 12, 15, 24, 25, 30];

fn project_settings(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.project.open;
    let mut was = s.dialogs.project.was;
    let (w, h) = (s.view.doc_w, s.view.doc_h);
    let name = s.project.name.clone();
    // (keeping the timing: the rate picked waits for its button)
    let keep = s.dialogs.project.keep_timing;
    let mut fps = if keep {
        s.dialogs
            .project
            .fps
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|v| (1..=FPS_MAX).contains(v))
            .unwrap_or(s.fps)
    } else {
        s.fps
    };
    let now_fps = s.fps;
    let mut convert: Option<u32> = None;
    let sharing = s.together.live();
    let mut change_canvas = false;
    let deep = s.project.deep;
    let mut depth_to = None;
    let mut pixel = s.pixel;
    let pixel_feature = crate::shell::features::on(&s.settings, crate::shell::features::PIXEL);
    let palette_n = s.palette.len().max(1) as i32;
    let mut grey = s.grey;
    let mut grey_do: Option<String> = None;
    let p = &mut s.dialogs.project;
    kit::modal(
        f,
        "dialog/project",
        &mut open,
        &mut was,
        win,
        PROJECT_SIZE,
        "Project settings",
        |f| {
            let t = f.theme();
            kit::setting(f, "Project", "", ROW, |f, r| {
                kit::put_line(f, &name, r.x, r.y + 16.0, 14.0, t.ink, 600, None);
            });
            kit::setting(f, "Canvas", "Every frame of every layer", ROW, |f, r| {
                kit::put_line(
                    f,
                    &format!("{w} × {h} px"),
                    r.x,
                    r.y + 16.0,
                    14.0,
                    t.ink,
                    600,
                    None,
                );
                let b = Rect::new(r.x + 130.0, r.y + 6.0, 120.0, 40.0);
                if kit::pill(f, "project/canvas", b, "Change…", Kind::Secondary, !sharing) {
                    change_canvas = true;
                }
            });
            kit::setting(
                f,
                "Colour depth",
                "16 bits: smooth gradients, files twice the size",
                ROW,
                |f, r| {
                    let names = ["8 bits", "16 bits"];
                    let i = deep as usize;
                    let mut picked = i;
                    if kit::choices(f, "project/depth", r, &names, &mut picked) && picked != i {
                        depth_to = Some(picked == 1);
                    }
                },
            );
            // (the extra off: the switch shows only to turn a project's pixel art off)
            if pixel_feature || pixel.on {
                kit::setting(
                    f,
                    "Pixel art",
                    "Whole pixels: no smoothing, a pixel grid, crisp scaling",
                    ROW,
                    |f, r| {
                        kit::switch(f, "project/pixel-art", r, &mut pixel.on);
                    },
                );
            }
            if pixel.on {
                kit::setting(
                    f,
                    "Pixel-perfect lines",
                    "No doubled corners",
                    ROW,
                    |f, r| {
                        kit::switch(f, "project/pixel-perfect", r, &mut pixel.perfect);
                    },
                );
                kit::setting(
                    f,
                    "Only the palette's colours",
                    "What you paint is the palette's nearest colour",
                    ROW,
                    |f, r| {
                        kit::switch(f, "project/pixel-palette", r, &mut pixel.limit_palette);
                    },
                );
                kit::setting(
                    f,
                    "Numbered palette",
                    "Pixels belong to the palette: change a palette colour and it changes everywhere",
                    ROW,
                    |f, r| {
                        kit::switch(f, "project/pixel-indexed", r, &mut pixel.indexed);
                    },
                );
                kit::setting(
                    f,
                    "Colour cycling",
                    &format!(
                        "Palette colours {} to {} go round, {} steps a second",
                        pixel.cycle.from + 1,
                        pixel.cycle.to + 1,
                        pixel.cycle.speed
                    ),
                    ROW,
                    |f, r| {
                        // its first and last palette colour, its speed (− and +), on
                        let mut x = r.x;
                        let y = r.y + (r.h - 36.0) / 2.0;
                        for (name, which) in [("from", 0usize), ("to", 1), ("speed", 2)] {
                            let v = match which {
                                0 => (pixel.cycle.from + 1) as f32,
                                1 => (pixel.cycle.to + 1) as f32,
                                _ => pixel.cycle.speed,
                            };
                            let minus = kit::pill(
                                f,
                                &format!("project/cycle-{name}-"),
                                Rect::new(x, y, 30.0, 36.0),
                                "−",
                                Kind::Ghost,
                                true,
                            );
                            kit::put_line(
                                f,
                                &format!("{v}"),
                                x + 34.0,
                                y + 9.0,
                                13.0,
                                f.theme().ink,
                                600,
                                None,
                            );
                            let plus = kit::pill(
                                f,
                                &format!("project/cycle-{name}+"),
                                Rect::new(x + 58.0, y, 30.0, 36.0),
                                "+",
                                Kind::Ghost,
                                true,
                            );
                            let d = i32::from(plus) - i32::from(minus);
                            if d != 0 {
                                match which {
                                    0 => {
                                        pixel.cycle.from = (pixel.cycle.from as i32 + d)
                                            .clamp(0, palette_n - 1)
                                            as u32
                                    }
                                    1 => {
                                        pixel.cycle.to = (pixel.cycle.to as i32 + d)
                                            .clamp(0, palette_n - 1)
                                            as u32
                                    }
                                    _ => {
                                        pixel.cycle.speed =
                                            (pixel.cycle.speed + d as f32).clamp(1.0, 30.0)
                                    }
                                }
                            }
                            x += 96.0;
                        }
                        kit::switch(
                            f,
                            "project/cycle-on",
                            Rect::new(x, r.y, 50.0, r.h),
                            &mut pixel.cycle.on,
                        );
                    },
                );
            }
            greyscale_rows(f, p, &mut grey, &mut grey_do);
            kit::setting(f, "Frames a second", "", ROW, |f, r| {
                let names: Vec<String> = RATES.iter().map(|r| r.to_string()).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let mut i = RATES.iter().position(|r| *r == fps).unwrap_or(usize::MAX);
                let mut picked = i;
                if kit::choices(f, "project/fps", r, &names, &mut picked) && picked != i {
                    i = picked;
                    fps = RATES[i];
                    p.fps = fps.to_string();
                }
            });
            kit::setting(f, "Or any rate", "1–60", ROW, |f, r| {
                f.column_in(
                    Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 96.0, 44.0),
                    0.0,
                    |f| {
                        if f.text_field("project/fps-field", &mut p.fps, "", 96.0)
                            .changed
                            && let Ok(v) = p.fps.trim().parse::<u32>()
                            && (1..=FPS_MAX).contains(&v)
                        {
                            fps = v;
                        }
                    },
                );
            });
            kit::setting(
                f,
                "Keep the timing",
                "Exposures, keys, sound and markers re-spaced so everything happens at the same second",
                ROW,
                |f, r| {
                    kit::switch(f, "project/keep-timing", r, &mut p.keep_timing);
                },
            );
            if p.keep_timing && fps != now_fps {
                kit::setting(
                    f,
                    &format!("{now_fps} → {fps} fps"),
                    "One undo step; a report says which drawings had to be held longer or left out",
                    ROW,
                    |f, r| {
                        let label = format!("Change to {fps} fps");
                        let w = kit::pill_width(f, &label) + 40.0;
                        if kit::pill(
                            f,
                            "project/keep-timing-apply",
                            Rect::new(r.x, r.y + (r.h - 40.0) / 2.0, w, 40.0),
                            &label,
                            Kind::Primary,
                            true,
                        ) {
                            convert = Some(fps);
                        }
                    },
                );
            }
            if sharing {
                kit::text(
                    f,
                    "Live collaboration: the others see the new rate as you change it.",
                    12.0,
                    subtle(),
                    500,
                );
            }
        },
    );
    s.dialogs.project.open = open;
    s.dialogs.project.was = was;
    {
        use crate::shell::engine::greyscale as gs;
        if grey.on != s.grey.on && grey_do.is_none() {
            grey_do = Some(if grey.on { gs::TURN_ON } else { gs::OFF }.into());
        }
        if grey.steps != s.grey.steps {
            s.actions.push(crate::state::Action::Other(format!(
                "{}{}",
                gs::STEPS,
                grey.steps
            )));
        }
        if let Some(a) = grey_do {
            s.actions.push(crate::state::Action::Other(a));
        }
    }
    {
        use crate::shell::engine::pixel_art as pa;
        let a = &mut s.actions;
        if pixel.on != s.pixel.on {
            a.push(crate::state::Action::Other(
                if pixel.on { pa::ON } else { pa::OFF }.into(),
            ));
        }
        if pixel.perfect != s.pixel.perfect {
            a.push(crate::state::Action::Other(pa::PERFECT.into()));
        }
        if pixel.limit_palette != s.pixel.limit_palette {
            a.push(crate::state::Action::Other(pa::LIMIT.into()));
        }
        if pixel.indexed != s.pixel.indexed {
            a.push(crate::state::Action::Other(
                if pixel.indexed {
                    pa::INDEXED_ON
                } else {
                    pa::INDEXED_OFF
                }
                .into(),
            ));
        }
        if pixel.cycle != s.pixel.cycle {
            let c = pixel.cycle;
            a.push(crate::state::Action::Other(if c.on {
                format!("{}{} {} {}", pa::CYCLE, c.from, c.to, c.speed)
            } else {
                pa::CYCLE_OFF.into()
            }));
            // (the range kept while it's off)
            s.pixel.cycle.from = c.from;
            s.pixel.cycle.to = c.to;
            s.pixel.cycle.speed = c.speed;
        }
    }
    if let Some(to) = convert {
        s.actions.push(crate::state::Action::Other(format!(
            "{}{to}",
            crate::shell::engine::frames::rate::PREFIX
        )));
    } else if fps != s.fps && !s.dialogs.project.keep_timing {
        s.fps = fps;
    }
    if let Some(deep) = depth_to {
        let v = if deep { "16" } else { "8" };
        s.actions.push(crate::state::Action::Other(format!(
            "{}{v}",
            crate::shell::engine::files::DEPTH
        )));
    }
    if change_canvas {
        s.dialogs.project.open = false;
        s.dialogs.project.was = false;
        f.close();
        let dpi = s.dpi();
        s.dialogs.canvas.show(w, h, dpi);
    }
}

/// Project settings' greyscale rows (S14-T19): the switch (and, turned on for a picture
/// with colour, convert it or keep it), the value swatches, and Start colouring with its
/// colour map.
fn greyscale_rows(
    f: &mut Frame,
    p: &mut ProjectSettings,
    grey: &mut crate::shell::engine::greyscale::Greyscale,
    act: &mut Option<String>,
) {
    use crate::shell::engine::greyscale as gs;
    kit::setting(
        f,
        "Greyscale",
        "Paint the values in grey, then colour them: every colour you pick paints as its grey",
        ROW,
        |f, r| {
            kit::switch(f, "project/greyscale", r, &mut grey.on);
        },
    );
    if p.grey_ask {
        kit::setting(
            f,
            "Convert the picture to greys?",
            "Undo brings the colours back",
            ROW,
            |f, r| {
                let y = r.y + (r.h - 40.0) / 2.0;
                if kit::pill(
                    f,
                    "project/greyscale-convert",
                    Rect::new(r.x, y, 120.0, 40.0),
                    "Convert",
                    Kind::Primary,
                    true,
                ) {
                    *act = Some(gs::CONVERT.into());
                    p.grey_ask = false;
                }
                if kit::pill(
                    f,
                    "project/greyscale-keep",
                    Rect::new(r.x + 128.0, y, 190.0, 40.0),
                    "Keep it, grey from now",
                    Kind::Secondary,
                    true,
                ) {
                    *act = Some(gs::ON.into());
                    p.grey_ask = false;
                }
            },
        );
    }
    if !grey.on {
        return;
    }
    kit::setting(
        f,
        "Value swatches",
        "Steps from black to white",
        ROW,
        |f, r| {
            let names = ["5", "9"];
            let i = usize::from(grey.steps > 5);
            let mut picked = i;
            if kit::choices(f, "project/greyscale-steps", r, &names, &mut picked) && picked != i {
                grey.steps = if picked == 0 { 5 } else { 9 };
            }
        },
    );
    kit::setting(
        f,
        "Colour map",
        "Start colouring with the values mapped to colours (as light as the greys)",
        ROW,
        |f, r| {
            let names = ["None", "Warm", "Skin", "Foliage", "Sunset", "Palette"];
            let mut picked = p.grey_map.min(names.len() - 1);
            kit::choices(f, "project/greyscale-map", r, &names, &mut picked);
            p.grey_map = picked;
        },
    );
    kit::setting(
        f,
        "Start colouring",
        "Greyscale off, and a Colour layer on top: colour that keeps your values",
        ROW,
        |f, r| {
            let b = Rect::new(r.x, r.y + (r.h - 40.0) / 2.0, 170.0, 40.0);
            if kit::pill(
                f,
                "project/start-colouring",
                b,
                "Start colouring",
                Kind::Primary,
                true,
            ) {
                *act = Some(start_colouring_action(p.grey_map));
                grey.on = false;
            }
        },
    );
}

/// Start colouring with the colour map picked (0 none, then `greyscale::MAPS`, then the
/// palette's).
pub fn start_colouring_action(map: usize) -> String {
    use crate::shell::engine::greyscale as gs;
    match map {
        0 => gs::START.into(),
        k if k <= gs::MAPS.len() => format!("{}{}", gs::START_WITH, gs::MAPS[k - 1].0),
        _ => format!("{}{}", gs::START_WITH, gs::PALETTE_MAP),
    }
}

// ---- Canvas size ----

/// The action setting the drawing's print resolution: this and the pixels an inch.
pub const PRINT_DPI: &str = "Print resolution: ";

const CANVAS_SIZE: (f32, f32) = (760.0, 848.0);

/// Canvas size…: a new width and height (pixels, cm or inches), the New project sizes, a
/// locked aspect, and either where the drawing sits on the new canvas (the anchor: more room,
/// or a crop) or the drawing resized with it; a small picture of the new canvas against the
/// old. Every frame of every layer changes, in one undo step.
fn canvas_window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.canvas.open;
    let mut was = s.dialogs.canvas.was;
    let mut apply: Option<canvas_size::Plan> = None;
    let mut other: Option<&str> = None;
    let c = &mut s.dialogs.canvas;
    kit::modal(
        f,
        "dialog/canvas",
        &mut open,
        &mut was,
        win,
        CANVAS_SIZE,
        "Canvas size",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                &format!(
                    "Now {} × {} px. Every frame of every layer changes with it.",
                    c.from.0, c.from.1
                ),
                13.0,
                subtle(),
                500,
            );
            // the sizes: a side typed keeps the other in step while locked
            let (ow, oh) = c.size().unwrap_or(c.from);
            let mut changed: Option<&str> = None;
            kit::setting(f, "Width", "", ROW, |f, r| {
                f.column_in(
                    Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 140.0, 44.0),
                    0.0,
                    |f| {
                        if f.text_field("canvas/width", &mut c.width, "", 140.0)
                            .changed
                        {
                            changed = Some("w");
                        }
                    },
                );
            });
            kit::setting(f, "Height", "", ROW, |f, r| {
                f.column_in(
                    Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 140.0, 44.0),
                    0.0,
                    |f| {
                        if f.text_field("canvas/height", &mut c.height, "", 140.0)
                            .changed
                        {
                            changed = Some("h");
                        }
                    },
                );
            });
            if c.locked {
                match changed {
                    Some("w") => {
                        if let Some(w) = c.to_px(&c.width) {
                            let h =
                                ((w as f64 * oh as f64 / ow.max(1) as f64).round() as u32).max(1);
                            c.height = c.shown_px(h);
                        }
                    }
                    Some(_) => {
                        if let Some(h) = c.to_px(&c.height) {
                            let w =
                                ((h as f64 * ow as f64 / oh.max(1) as f64).round() as u32).max(1);
                            c.width = c.shown_px(w);
                        }
                    }
                    None => {}
                }
            }
            // the print resolution: what cm and inches mean, kept with the drawing
            kit::setting(
                f,
                "Resolution",
                "Pixels an inch when it's printed",
                ROW,
                |f, r| {
                    let px = c.size();
                    f.column_in(
                        Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 140.0, 44.0),
                        0.0,
                        |f| {
                            if f.text_field("canvas/dpi", &mut c.dpi, "300", 140.0).changed
                                && c.unit != 0
                                && let Some((w, h)) = px
                            {
                                // the pixels stay: the print size they make changes
                                c.width = c.shown_px(w);
                                c.height = c.shown_px(h);
                            }
                        },
                    );
                },
            );
            kit::setting(
                f,
                "In",
                "Pixels, or centimetres and inches at the resolution",
                ROW,
                |f, r| {
                    let mut u = c.unit;
                    if kit::choices(f, "canvas/unit", r, &["Pixels", "cm", "Inches"], &mut u)
                        && u != c.unit
                    {
                        let px = c.size();
                        c.unit = u;
                        if let Some((w, h)) = px {
                            c.width = c.shown_px(w);
                            c.height = c.shown_px(h);
                        }
                    }
                },
            );
            kit::setting(
                f,
                "Keep the shape",
                "Width and height change together",
                ROW,
                |f, r| {
                    kit::switch(f, "canvas/lock", r, &mut c.locked);
                },
            );
            kit::setting(f, "Sizes", "", ROW, |f, r| {
                let names: Vec<String> = TEMPLATES
                    .iter()
                    .map(|t| format!("{} × {}", t.width, t.height))
                    .collect();
                let mut x = r.x;
                for (i, n) in names.iter().enumerate() {
                    let w = kit::pill_width(f, n) - 14.0;
                    if x + w > r.right() {
                        break;
                    }
                    let b = Rect::new(x, r.y + 8.0, w, 36.0);
                    x += w + 6.0;
                    if kit::pill(f, &format!("canvas/preset/{i}"), b, n, Kind::Ghost, true) {
                        c.unit = 0;
                        c.width = TEMPLATES[i].width.to_string();
                        c.height = TEMPLATES[i].height.to_string();
                    }
                }
            });
            kit::setting(
                f,
                "Resize the drawing",
                "Off: it keeps its size, and the anchor says where it goes",
                ROW,
                |f, r| {
                    kit::switch(f, "canvas/scale", r, &mut c.scale);
                },
            );
            // the anchor (when not resizing), and the picture of old against new
            let area = f.alloc(0.0, 170.0);
            if !c.scale {
                let l = f.lay_out("Anchor", &Style::body(t.text, t.ink).weight(600), None);
                f.put_text(&l, area.x, area.y);
                for (i, _) in canvas_size::ANCHORS.iter().enumerate() {
                    let b = Rect::new(
                        area.x + (i % 3) as f32 * 40.0,
                        area.y + 28.0 + (i / 3) as f32 * 40.0,
                        36.0,
                        36.0,
                    );
                    let res = f.interact(id(&format!("canvas/anchor/{i}")), b);
                    let on = c.anchor == i;
                    const PLACES: [&str; 9] = [
                        "top left",
                        "top",
                        "top right",
                        "left",
                        "middle",
                        "right",
                        "bottom left",
                        "bottom",
                        "bottom right",
                    ];
                    f.describe(
                        &format!("canvas/anchor/{i}"),
                        krayumi_ui::a11y::Role::Tab,
                        &format!("Keep the drawing at the {}", PLACES[i.min(8)]),
                    );
                    if let Some(n) = f.node(id(&format!("canvas/anchor/{i}"))) {
                        n.selected = Some(on);
                    }
                    f.put(
                        Quad::rect(
                            b.x,
                            b.y,
                            b.w,
                            b.h,
                            if on {
                                t.ink
                            } else if res.hovered {
                                alpha(t.ink, 0.12)
                            } else {
                                well()
                            },
                        )
                        .radius(8.0),
                    );
                    if res.clicked {
                        c.anchor = i;
                    }
                }
            }
            if let Some(p) = c.plan() {
                // both canvases to scale: the old one where the drawing goes, the new one
                let pr = Rect::new(area.x + 200.0, area.y, 160.0, 160.0);
                let old = if p.scale {
                    (0.0, 0.0, p.to.0 as f32, p.to.1 as f32)
                } else {
                    (p.dx as f32, p.dy as f32, p.from.0 as f32, p.from.1 as f32)
                };
                let x0 = old.0.min(0.0);
                let y0 = old.1.min(0.0);
                let x1 = (old.0 + old.2).max(p.to.0 as f32);
                let y1 = (old.1 + old.3).max(p.to.1 as f32);
                let k = pr.w / (x1 - x0).max(y1 - y0).max(1.0);
                let bx = |x: f32, y: f32, w: f32, h: f32| {
                    Rect::new(
                        pr.x + (x - x0) * k,
                        pr.y + (y - y0) * k,
                        (w * k).max(1.0),
                        (h * k).max(1.0),
                    )
                };
                let n = bx(0.0, 0.0, p.to.0 as f32, p.to.1 as f32);
                f.put(Quad::rect(n.x, n.y, n.w, n.h, [1.0, 1.0, 1.0, 1.0]).border(2.0, t.ink));
                let o = bx(old.0, old.1, old.2, old.3);
                f.put(Quad::rect(o.x, o.y, o.w, o.h, alpha(t.coral, 0.25)).border(1.5, t.coral));
                let l = f.lay_out(
                    "White: the new canvas. Coral: the drawing.",
                    &Style::body(12.0, subtle()),
                    Some(area.right() - pr.right() - 20.0),
                );
                f.put_text(&l, pr.right() + 20.0, pr.y);
            }
            // the whole canvas, other ways: a frame on the canvas, or mirrored
            let row = f.alloc(0.0, 44.0);
            let mut x = row.x;
            for (k, (label, act)) in [
                ("Crop on the canvas…", crate::shell::engine::crop::START),
                ("Flip horizontally", crate::shell::engine::crop::FLIP_H),
                ("Flip vertically", crate::shell::engine::crop::FLIP_V),
            ]
            .into_iter()
            .enumerate()
            {
                let w = kit::pill_width(f, label);
                if kit::pill(
                    f,
                    &format!("canvas/other/{k}"),
                    Rect::new(x, row.y, w, 44.0),
                    label,
                    Kind::Secondary,
                    true,
                ) {
                    other = Some(act);
                }
                x += w + 8.0;
            }
            // why it can't, or Apply
            let dpi_to = c.typed_dpi();
            let dpi_changed = dpi_to.is_some_and(|d| d != c.dpi_from);
            let check = c
                .plan()
                .ok_or_else(|| "Type a width and a height.".to_string())
                .and_then(|p| match p.check() {
                    // the same size at another resolution: only that changes
                    Err(_) if dpi_changed && !p.changes() => Ok(p),
                    r => r.map(|_| p),
                })
                .and_then(|p| {
                    dpi_to
                        .map(|_| p)
                        .ok_or_else(|| "Type a resolution from 1 to 9600.".to_string())
                });
            let row = f.alloc(0.0, 44.0);
            if let Err(why) = &check {
                let l = f.lay_out(
                    why,
                    &Style::body(13.0, t.coral).weight(600),
                    Some(row.w - 160.0),
                );
                f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
            }
            let b = Rect::new(row.right() - 120.0, row.y, 120.0, 44.0);
            if kit::pill(f, "canvas/apply", b, "Apply", Kind::Primary, check.is_ok()) {
                apply = check.ok();
            }
        },
    );
    if let Some(p) = apply {
        open = false;
        was = false;
        f.close();
        if let Some(d) = s.dialogs.canvas.typed_dpi()
            && d != s.dialogs.canvas.dpi_from
        {
            s.actions.push(Action::Other(format!("{PRINT_DPI}{d}")));
        }
        if p.changes() {
            s.actions
                .push(Action::Other(canvas_size::resize_action(&p)));
        }
    } else if let Some(act) = other {
        open = false;
        was = false;
        f.close();
        s.actions.push(Action::Other(act.into()));
    }
    s.dialogs.canvas.open = open;
    s.dialogs.canvas.was = was;
}

/// Opens Project settings on the project's own values.
pub fn open_project_settings(s: &mut State) {
    s.dialogs.project.open = true;
    s.dialogs.project.fps = s.fps.to_string();
}

/// Settings' "Quick ring": the right-click ring's buttons in order (up, down, take out),
/// then those that can be added; "More…" always stays (everything else is in its menu).
fn ring_setting(f: &mut Frame, st: &mut Settings, sw: &mut SettingsWin) {
    use crate::shell::ring::{self, Spot};
    let t = f.theme();
    f.alloc(0.0, 8.0);
    kit::text(f, "Quick ring", 15.0, t.ink, 700);
    kit::text(
        f,
        "A right-click on the canvas opens it. Its buttons, clockwise from the top:",
        12.0,
        alpha(t.ink, 0.6),
        500,
    );
    // (as the ring has them: repeats and unknown ones left out, at most twelve)
    let list: Vec<Spot> = ring::spots_of(&st.ring);
    let mut change: Option<Vec<Spot>> = None;
    let n = list.len();
    for (i, spot) in list.iter().enumerate() {
        let r = f.alloc(0.0, 36.0);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.04)).radius(12.0));
        if *spot == Spot::Colour {
            f.put(Quad::rect(r.x + 10.0, r.y + 9.0, 18.0, 18.0, t.coral).radius(9.0));
        } else {
            f.icon(spot.icon(), r.x + 10.0, r.y + 9.0, 18.0, t.ink);
        }
        kit::put_line(
            f,
            spot.name(),
            r.x + 38.0,
            r.y + 9.0,
            13.0,
            t.ink,
            600,
            None,
        );
        let mut x = r.right() - 6.0;
        let mut button = |f: &mut Frame, name: &str, text: &str, enabled: bool| -> bool {
            x -= 30.0;
            kit::pill(
                f,
                &format!("settings/ring/{i}/{name}"),
                Rect::new(x, r.y + 4.0, 28.0, 28.0),
                text,
                Kind::Ghost,
                enabled,
            )
        };
        if button(f, "out", "×", *spot != Spot::More && n > 1) {
            let mut v = list.clone();
            v.remove(i);
            change = Some(v);
        }
        if button(f, "down", "↓", i + 1 < n) {
            let mut v = list.clone();
            v.swap(i, i + 1);
            change = Some(v);
        }
        if button(f, "up", "↑", i > 0) {
            let mut v = list.clone();
            v.swap(i, i - 1);
            change = Some(v);
        }
    }
    // those that can be added, as pills that wrap (the actions: searched, below)
    let absent: Vec<Spot> = ring::all()
        .into_iter()
        .filter(|x| !list.contains(x) && !matches!(x, Spot::Action(_)))
        .collect();
    if n < ring::MAX_SPOTS && !absent.is_empty() {
        kit::text(f, "Add a button:", 12.0, alpha(t.ink, 0.6), 600);
        let w = f.remaining().w;
        let mut rows: Vec<Vec<(Spot, f32)>> = vec![Vec::new()];
        let mut used = 0.0;
        for x in &absent {
            let pw = kit::pill_width(f, x.name()) - 8.0;
            if used + pw > w && rows.last().is_some_and(|r| !r.is_empty()) {
                rows.push(Vec::new());
                used = 0.0;
            }
            if let Some(r) = rows.last_mut() {
                r.push((*x, pw));
            }
            used += pw + 6.0;
        }
        for row in rows {
            let r = f.alloc(0.0, 32.0);
            let mut x = r.x;
            for (spot, pw) in row {
                if kit::pill(
                    f,
                    &format!("settings/ring/add/{}", spot.key()),
                    Rect::new(x, r.y, pw, 32.0),
                    spot.name(),
                    Kind::Secondary,
                    true,
                ) {
                    let mut v = list.clone();
                    // (in before More…, which stays last unless moved)
                    let at = v.iter().position(|y| *y == Spot::More).unwrap_or(v.len());
                    v.insert(at, spot);
                    change = Some(v);
                }
                x += pw + 6.0;
            }
        }
    }
    if n < ring::MAX_SPOTS {
        // any keyboard-shortcut action, found by its name
        kit::text(
            f,
            "Or any shortcut action (type to find one):",
            12.0,
            alpha(t.ink, 0.6),
            600,
        );
        let w = f.remaining().w.min(420.0);
        f.text_field(
            "settings/ring/search",
            &mut sw.ring_query,
            "Search actions: fit, save, onion…",
            w,
        );
        let q = sw.ring_query.trim().to_lowercase();
        let found: Vec<Spot> = ring::ring_actions()
            .map(|a| Spot::Action(a.id))
            .filter(|x| !list.contains(x))
            .filter(|x| {
                q.is_empty()
                    || x.long_name().to_lowercase().contains(&q)
                    || x.name().to_lowercase().contains(&q)
                    || matches!(x, Spot::Action(a) if crate::shell::shortcuts::action(a)
                        .is_some_and(|s| s.group.to_lowercase().contains(&q)))
            })
            .collect();
        const SHOWN: usize = 8;
        for spot in found.iter().take(SHOWN) {
            let r = f.alloc(0.0, 34.0);
            let r = Rect::new(r.x, r.y, w, r.h);
            let res = f.interact(id(&format!("settings/ring/add/{}", spot.key())), r);
            if res.hovered {
                f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.06)).radius(10.0));
            }
            f.icon(spot.icon(), r.x + 10.0, r.y + 8.0, 18.0, t.ink);
            let group = match spot {
                Spot::Action(a) => crate::shell::shortcuts::action(a).map_or("", |s| s.group),
                _ => "",
            };
            let gl = f.lay_out(
                group,
                &Style::body(11.0, alpha(t.ink, 0.5)).weight(600),
                None,
            );
            kit::put_line(
                f,
                spot.long_name(),
                r.x + 38.0,
                r.y + 9.0,
                13.0,
                t.ink,
                600,
                Some(r.w - 60.0 - gl.width),
            );
            f.put_text(
                &gl,
                r.right() - 10.0 - gl.width,
                r.y + (r.h - gl.height) / 2.0,
            );
            if res.clicked {
                let mut v = list.clone();
                let at = v.iter().position(|y| *y == Spot::More).unwrap_or(v.len());
                v.insert(at, *spot);
                change = Some(v);
            }
        }
        if found.len() > SHOWN {
            kit::text(
                f,
                &format!("{} more: type to narrow them down.", found.len() - SHOWN),
                12.0,
                alpha(t.ink, 0.5),
                500,
            );
        } else if found.is_empty() {
            kit::text(f, "No action by that name.", 12.0, alpha(t.ink, 0.5), 500);
        }
    } else if n >= ring::MAX_SPOTS {
        kit::text(
            f,
            &format!("At most {} buttons.", ring::MAX_SPOTS),
            12.0,
            alpha(t.ink, 0.6),
            600,
        );
    }
    let r = f.alloc(0.0, 36.0);
    let text = "As it came";
    let pw = kit::pill_width(f, text);
    if kit::pill(
        f,
        "settings/ring/reset",
        Rect::new(r.x, r.y + 2.0, pw, 32.0),
        text,
        Kind::Ghost,
        true,
    ) {
        change = Some(ring::SPOTS.to_vec());
    }
    if let Some(v) = change {
        st.ring = v.iter().map(|x| x.key()).collect();
    }
    let mut colours = st.ring_colours as f32;
    slider_row(
        f,
        "Colours on the ring",
        "The last colours you painted with, round the ring's foot: one tap paints with one",
        "settings/ring-colours",
        &mut colours,
        (0.0, ring::COLOURS_MAX as f32),
        |v| match v.round() as u32 {
            0 => "None".into(),
            n => n.to_string(),
        },
    );
    st.ring_colours = (colours.round() as u32).min(ring::COLOURS_MAX);
}

/// Gestures and pen buttons (S18-T27): each finger gesture on or off with its action, how
/// long a finger is held, two fingers held to keep undoing, and the pen's two buttons.
fn gesture_rows(f: &mut Frame, st: &mut Settings) {
    use crate::shell::gestures;
    use crate::shell::touch::Gesture;
    let t = f.theme();
    f.alloc(0.0, 8.0);
    kit::text(f, "Gestures and pen buttons", 15.0, t.ink, 700);
    kit::text(
        f,
        "Give each one any action: the quick ring, the eyedropper, or anything with a keyboard shortcut.",
        12.0,
        alpha(t.ink, 0.6),
        500,
    );
    // an action's pill: its menu lists every action (the menu scrolls)
    let pick = |f: &mut Frame, key: &str, r: Rect, now: &str, pen: bool| -> Option<String> {
        let menu = format!("settings/gesture-menu/{key}");
        let label = gestures::label(now);
        let w = (r.w - 64.0).clamp(120.0, 300.0);
        let pr = Rect::new(r.right() - w, r.y + (r.h - 36.0) / 2.0, w, 36.0);
        let (_, l) = crate::shell::header::fit_text(
            f,
            &format!("{label} ▾"),
            &Style::body(13.0, t.ink).weight(600),
            w - 20.0,
        );
        let res = f.interact(id(&format!("settings/gesture/{key}")), pr);
        f.put(
            Quad::rect(
                pr.x,
                pr.y,
                pr.w,
                pr.h,
                if res.hovered {
                    alpha(t.ink, 0.1)
                } else {
                    alpha(t.ink, 0.05)
                },
            )
            .radius(18.0),
        );
        f.put_text(&l, pr.x + 12.0, pr.y + (pr.h - l.height) / 2.0);
        if res.clicked {
            f.open(&menu, pr.x, pr.bottom() + 4.0);
        }
        let choices = gestures::choices(pen);
        f.menu(&menu, |m| {
            m.max_height(360.0);
            for (_, name) in &choices {
                m.item(name, "");
            }
        })
        .and_then(|picked| choices.into_iter().find(|c| c.1 == picked).map(|c| c.0))
    };
    for g in Gesture::ALL {
        let (usual, on0) = gestures::usual(g);
        let mut on = st.gesture_on.get(g.key()).copied().unwrap_or(on0);
        let now = st
            .gesture_do
            .get(g.key())
            .cloned()
            .unwrap_or_else(|| usual.to_string());
        let mut chosen = None;
        let mut flipped = false;
        kit::setting(f, g.name(), "", ROW, |f, r| {
            flipped = kit::switch(f, &format!("settings/gesture-on/{}", g.key()), r, &mut on);
            chosen = pick(f, g.key(), r, &now, false);
        });
        if flipped {
            st.gesture_on.insert(g.key().into(), on);
        }
        if let Some(c) = chosen {
            st.gesture_do.insert(g.key().into(), c);
            st.gesture_on.insert(g.key().into(), true);
        }
    }
    let mut hold = st.hold_ms as f32;
    slider_row(
        f,
        "Hold for",
        "How long a finger is held still for its gesture",
        "settings/hold-ms",
        &mut hold,
        (200.0, 1500.0),
        |v| format!("{:.1} s", v / 1000.0),
    );
    st.hold_ms = (hold / 50.0).round() as u32 * 50;
    kit::setting(
        f,
        "Hold two fingers to keep undoing",
        "Two fingers held still undo again and again until lifted",
        ROW,
        |f, r| {
            kit::switch(f, "settings/held-undo", r, &mut st.held_undo);
        },
    );
    for (k, name) in ["Pen button 1", "Pen button 2"].into_iter().enumerate() {
        let now = gestures::pen_action(st, k);
        let mut chosen = None;
        kit::setting(
            f,
            name,
            if k == 0 {
                "The side button nearest the tip"
            } else {
                ""
            },
            ROW,
            |f, r| {
                chosen = pick(f, &format!("pen-{k}"), r, &now, true);
            },
        );
        if let Some(c) = chosen {
            while st.pen_buttons.len() < 2 {
                let k = st.pen_buttons.len().min(1);
                st.pen_buttons.push(gestures::PEN_USUAL[k].into());
            }
            st.pen_buttons[k] = c;
        }
    }
    // a live test (#1162): press a pen button over Settings and see which, and what it does
    let (held, last) = gestures::pen_now();
    let fresh = |k: u32| {
        held & (1 << k) != 0
            || last.is_some_and(|(b, at)| {
                b == k && at.elapsed() < std::time::Duration::from_millis(700)
            })
    };
    kit::setting(
        f,
        "Try them",
        "Press a pen button with the pen over this window: it lights up",
        ROW,
        |f, r| {
            let mut x = r.x;
            for k in 0..2u32 {
                let text = format!(
                    "Button {}: {}",
                    k + 1,
                    gestures::label(&gestures::pen_action(st, k as usize))
                );
                let on = fresh(k);
                let fg = if on { t.on_coral } else { t.ink };
                let l = f.lay_out(&text, &Style::body(12.5, fg).weight(600), None);
                let c = Rect::new(x, r.y + (r.h - 32.0) / 2.0, l.width + 24.0, 32.0);
                let name = format!("settings/pen-try/{k}");
                f.name_rect(&name, c);
                if let Some(n) = f.node(id(&name)) {
                    n.selected = Some(on);
                }
                let bg = if on { t.coral } else { alpha(t.ink, 0.06) };
                f.put(Quad::rect(c.x, c.y, c.w, c.h, bg).radius(16.0));
                f.put_text(&l, c.x + 12.0, c.y + (c.h - l.height) / 2.0);
                x = c.right() + 8.0;
            }
        },
    );
    if last.is_some_and(|(_, at)| at.elapsed() < std::time::Duration::from_millis(700)) {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every crate built into the app (what `cargo tree` says the Linux build has, its
    /// normal dependencies, not the workspace's own), by name and version.
    fn built_in() -> Option<std::collections::BTreeSet<(String, String)>> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let out = std::process::Command::new(env!("CARGO"))
            .args([
                "tree",
                "-p",
                "krayumi-native",
                "-e",
                "normal",
                "--target",
                "x86_64-unknown-linux-gnu",
                "--prefix",
                "none",
                "--offline",
                "--locked",
                "-f",
                "{p}",
            ])
            .current_dir(root)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(
            String::from_utf8_lossy(&out.stdout)
                .lines()
                // (the workspace's own crates have a path: "(/…)")
                .filter(|l| !l.contains("(/"))
                .filter_map(|l| {
                    let mut w = l.split_whitespace();
                    let name = w.next()?;
                    let v = w.next()?.strip_prefix('v')?;
                    (!name.starts_with("krayumi-")).then(|| (name.to_string(), v.to_string()))
                })
                .collect(),
        )
    }

    /// S15-T19: the promises show whole in the About window and say each one.
    #[test]
    fn the_promises_show_whole_and_say_each_one() {
        for l in PROMISES.lines() {
            assert!(
                l.chars().count() <= 96,
                "too long for the About window: {l}"
            );
        }
        for what in [
            "free and open-source",
            "No feature is ever locked",
            ".krayumi",
            "MIT licence",
            "works offline",
            "never goes online",
            "optional subscription",
            "never handle your money",
        ] {
            assert!(
                PROMISES.to_lowercase().contains(&what.to_lowercase()),
                "the promises don't say {what}"
            );
        }
    }

    #[test]
    fn the_privacy_policy_shows_whole_and_names_every_way_online() {
        // (the About window shows it a line at a time: no line too long to read)
        for l in PRIVACY.lines() {
            assert!(
                l.chars().count() <= 96,
                "too long for the About window: {l}"
            );
        }
        for what in [
            "Checking for updates",
            "Reporting a bug",
            "Drawing review with AI",
            "Live collaboration",
            "Community brushes",
            "Posting to the community",
            "Find references",
        ] {
            assert!(PRIVACY.contains(what), "the privacy policy covers {what}");
        }
    }

    #[test]
    fn the_notices_name_every_crate_built_in() {
        let listed: std::collections::BTreeSet<(String, String)> = NOTICES
            .lines()
            .filter_map(|l| {
                let rest = l.strip_prefix("- ")?;
                let (name, rest) = rest.split_once(' ')?;
                let (version, _) = rest.split_once(" (")?;
                Some((name.to_string(), version.to_string()))
            })
            .collect();
        let Some(built) = built_in() else {
            eprintln!("skipped: cargo metadata didn't run (offline, crates not downloaded)");
            return;
        };
        let missing: Vec<_> = built.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "not in apps/native/licences/third-party.txt (run tools/licences/notices.sh): {missing:?}"
        );
        assert!(notice_count() >= built.len());
        for font in ["Bricolage Grotesque", "Inter"] {
            assert!(NOTICES.contains(&format!("## The font {font} (OFL-1.1)")));
        }
    }

    /// The supporters file (S17-T12): its comment lines never show as names.
    #[test]
    fn the_supporters_file_lists_only_names() {
        assert!(SUPPORTERS_FILE.starts_with("# Supporters"));
        assert!(
            supporters()
                .iter()
                .all(|n| !n.is_empty() && !n.starts_with('#'))
        );
    }

    #[test]
    fn the_credits_name_each_built_in_brush_and_its_licence() {
        let all: String = CREDITS.iter().map(|(_, t)| *t).collect();
        // every bundled brush's author (or pack) is credited
        for b in crate::shell::engine::brushes::brushes() {
            let who = match b.author {
                "MyPaint Classic" | "MyPaint Experimental" => "MyPaint team",
                "Krayumi" => "Krayumi’s own",
                a => a,
            };
            assert!(all.contains(who), "{} by {} isn't credited", b.id, b.author);
        }
        assert!(all.contains("CC0"));
        assert!(all.contains("FFmpeg"));
    }

    #[test]
    fn new_projects_take_the_current_apps_sizes() {
        let mut np = NewProject::default();
        np.show(&Settings::default());
        assert_eq!(np.parsed(), Some((1920, 1080, 24)));
        np.width = "63".into();
        assert_eq!(np.parsed(), None);
        np.width = "8192".into();
        np.fps = "61".into();
        assert_eq!(np.parsed(), None);
        np.fps = " 60 ".into();
        assert_eq!(np.parsed(), Some((8192, 1080, 60)));
    }
}
