//! The export dialog: a pop-up card under the header's Export button (the design has none:
//! it's made in the design's language, a white card, pill tabs, the coral main action).
//! Its settings live in [`State::export`]; its buttons push the export's actions
//! ([`crate::shell::engine::export::ops`]), which the engine carries out.
//!
//! Ctrl+E opens it too (as File › Export…).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::export::{
    FPS_CHOICES, Files, Format, SIZES, Status, format_name, is_video, ops, out_size, range,
};
use crate::shell::engine::frames::cuts;
use crate::shell::kit;
use crate::state::{Action, State};

// (the theme's colours: light or dark, as Settings says)

/// The system's dialog asked for a printer's profile, until it's answered.
static PROFILE_ASKED: std::sync::Mutex<Option<crate::shell::dialog::Asked>> =
    std::sync::Mutex::new(None);

/// Drop a printer's profile still being asked for (its answer, when it comes, is ignored).
fn forget_profile_ask() {
    if let Ok(mut a) = PROFILE_ASKED.lock() {
        *a = None;
    }
}

fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}

const NAME: &str = "export/dialog";

#[cfg(test)]
thread_local! {
    /// the room left in the card under its last row, in the last pass (checks)
    static LEFT: std::cell::Cell<f32> = const { std::cell::Cell::new(f32::NAN) };
}
const WIDTH: f32 = 452.0;
/// the card while exporting and once done
const CARD_WIDTH: f32 = 332.0;
const PAD: f32 = 24.0;
const GAP: f32 = 12.0;

/// The dialog, when it's up (and Ctrl+E). Drawn last, above everything.
pub fn build(f: &mut Frame, s: &mut State) {
    if !f.typing() && f.take_key("e", true) {
        s.actions.push(Action::File("Export…".into()));
    }
    let x = &mut s.export;
    if x.open && matches!(x.status, Status::Running { .. } | Status::Done(_)) {
        // while it runs, and once it's done: a card that leaves the canvas free (a pop-up
        // would take every press, and the window must go on being drawn in)
        if f.is_open(NAME) {
            f.close();
        }
        x.was_open = false;
        card(f, s);
        return;
    }
    let shown = f.is_open(NAME);
    if x.open && !shown {
        if x.was_open && !x.busy() {
            // a click elsewhere or Escape put it away
            x.open = false;
            x.was_open = false;
            s.actions.push(Action::Other(ops::CLOSE.into()));
            return;
        }
        f.open(NAME, 0.0, 0.0);
    } else if !x.open && shown {
        f.close();
    }
    // (a printer's profile asked for while the card was up: none once it's put away)
    if !x.open {
        forget_profile_ask();
    }
    x.was_open = x.open;
    if !x.open {
        return;
    }
    let anchor = s.header.layout.export;
    let want = height(f, s);
    // (never past the window's foot: the settings scroll then, the buttons staying)
    let top = anchor.bottom() + 10.0;
    let h = want.min(f.window().bottom() - 8.0 - top);
    let rect = Rect::new((anchor.right() - WIDTH).max(8.0), top, WIDTH, h);
    let mut actions = Vec::new();
    // (the card lays its content out in a column, GAP apart)
    f.popup_at(NAME, rect, kit::POPOVER_RADIUS, PAD, 1.0, |f| {
        let inner = f.remaining();
        // (what scrolls out of sight)
        let mut unseen = 0.0;
        let asking = matches!(s.export.status, Status::Idle | Status::Asking);
        match s.export.status.clone() {
            Status::Running { done, total } => running(f, done, total, &mut actions),
            Status::Done(p) => done(f, &p, &mut actions),
            Status::Failed(m) => failed(f, &m, &mut actions),
            Status::Idle | Status::Asking => {
                title(f, "Export");
                if h < want {
                    let content = want - 2.0 * PAD - 2.0 - 28.0 - 44.0 - 2.0 * GAP;
                    let room = f.remaining().h - 44.0 - GAP;
                    f.scroll_area("export/body", room, content, |f| {
                        let r = f.remaining();
                        f.column_in(Rect::new(r.x, r.y, r.w - 10.0, content), GAP, |f| {
                            settings(f, s);
                            let used = f.alloc(0.0, 0.0).y - r.y - GAP;
                            unseen = used - room;
                        });
                        let _ = f.alloc(0.0, content);
                    });
                } else {
                    settings(f, s);
                }
                buttons(f, s, &mut actions);
            }
        }
        let below = f.alloc(0.0, 0.0).y + unseen;
        // (the settings' height as drawn, for the next pass: rows change height with the
        // design, the fonts and the format, and a sum kept by hand falls behind)
        if asking {
            let need = below - inner.y + 2.0 - GAP + 2.0 * PAD;
            if (f.value(NEED, need) - need).abs() > 0.5 {
                // (its height follows in the next frame, without waiting for input)
                f.again_at(std::time::Instant::now());
            }
            f.set_value(NEED, need);
        }
        // (for checks: the room the card has left under what it drew; negative: too short)
        #[cfg(test)]
        LEFT.set(inner.bottom() + (want - h) - below);
    });
    s.actions.extend(actions);
}

/// The card while exporting and once done: not a pop-up (it takes only presses on itself),
/// narrower, over the side panel.
fn card(f: &mut Frame, s: &mut State) {
    let anchor = s.header.layout.export;
    let w = CARD_WIDTH;
    let h = height(f, s);
    let rect = Rect::new((anchor.right() - w).max(8.0), anchor.bottom() + 10.0, w, h);
    let mut actions = Vec::new();
    let status = s.export.status.clone();
    f.overlay(|f| {
        f.block(rect);
        kit::glass(f, rect, kit::POPOVER_RADIUS);
        f.column_in(rect.inset(PAD), GAP, |f| match status {
            Status::Running { done: d, total } => running(f, d, total, &mut actions),
            Status::Done(p) => done(f, &p, &mut actions),
            _ => {}
        });
    });
    s.actions.extend(actions);
}

/// The settings' height as last drawn ([`build`] measures it each pass).
const NEED: &str = "export/need";

/// The card's height for what it shows: the settings as last drawn, else worked out.
fn height(f: &mut Frame, s: &State) -> f32 {
    let guess = worked_out_height(f, s);
    if matches!(s.export.status, Status::Idle | Status::Asking) {
        f.value(NEED, guess)
    } else {
        guess
    }
}

/// The card's height for what it shows, from its rows' usual heights (the first pass's).
fn worked_out_height(f: &mut Frame, s: &State) -> f32 {
    let x = &s.export;
    let rows: Vec<f32> = match &x.status {
        Status::Running { .. } => vec![28.0, 18.0, 8.0, 44.0],
        Status::Done(p) => {
            let inner = CARD_WIDTH - 2.0 * PAD;
            let lines = |f: &mut Frame, t: &str| {
                f.lay_out(t, &Style::body(13.0, subtle()).weight(600), Some(inner))
                    .height
            };
            let name = p
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let dir = p
                .parent()
                .map_or_else(String::new, |d| d.display().to_string());
            let a = lines(f, &format!("Exported to {name}")).max(18.0);
            let b = lines(f, &dir).max(16.0);
            vec![28.0, a, b, 44.0]
        }
        Status::Failed(m) => {
            let l = f.lay_out(m, &Style::body(13.0, subtle()), Some(WIDTH - 2.0 * PAD));
            vec![28.0, l.height, 44.0]
        }
        _ if x.format == Format::Psd && x.files == Files::Usual => {
            let sm = small_height(f);
            let mut v = vec![28.0, sm, 74.0, 44.0, sm, sm];
            if note(x).is_some() {
                v.push(sm);
            }
            v.push(44.0);
            v
        }
        _ => {
            let sm = small_height(f);
            let mut v = vec![28.0, sm, 74.0];
            if kinds(x).len() > 1 {
                v.push(44.0);
            }
            // the frames, the size, the frame rate (a label and tabs each), the summary
            v.extend([sm, 44.0, sm, 44.0, sm, 44.0, sm]);
            // the sprite sheet (pixel art), Webtoon strips, and For games and the web
            if s.pixel.on {
                v.push(f.theme().control_height);
            }
            v.push(f.theme().control_height);
            v.push(f.theme().control_height);
            if !s.stages.is_empty() {
                v.extend([sm, 44.0]);
            }
            if x.can_be_transparent() {
                v.push(26.0);
            }
            if matches!(x.format, Format::Gif | Format::Apng) {
                v.push(26.0);
            }
            // for print: the switch, and when on the paper's tabs and the exact-colours switch
            if matches!(x.format, Format::Tiff | Format::Pdf) {
                v.push(26.0);
                if x.print {
                    v.extend([44.0, 26.0]);
                    if x.press == crate::shell::engine::export::OWN_PROFILE && x.profile.is_some() {
                        v.push(sm);
                    }
                }
            }
            // black and white for print: the switch, and when on the resolutions and a note
            if x.format == Format::Png && x.files == Files::Usual
                || x.format == Format::Tiff && !x.print
            {
                v.push(26.0);
                if x.one_bit {
                    v.extend([44.0, sm]);
                }
            }
            // review burn-in: the switch; on, its three rows
            if burn_offered(x) {
                v.push(26.0);
                if x.burn.on {
                    v.extend([36.0, 36.0, 44.0, 36.0]);
                }
            }
            if note(x).is_some() {
                v.push(sm);
            }
            v.push(44.0);
            v
        }
    };
    rows.iter().sum::<f32>() + GAP * (rows.len() as f32 - 1.0) + 2.0 * PAD + 2.0
}

/// What the dialog says about FFmpeg, if anything.
fn note(x: &crate::shell::engine::export::ExportUi) -> Option<&'static str> {
    match &x.videos {
        None => Some("Looking for FFmpeg…"),
        Some(v) if v.is_empty() => Some("MP4, ProRes and WebM need FFmpeg, which isn't installed."),
        Some(v) if !v.contains(&Format::Webm) => Some("This FFmpeg can't write WebM."),
        _ => None,
    }
}

fn title(f: &mut Frame, text: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(24.0, t.ink).weight(800), None);
    let r = f.alloc(0.0, 28.0);
    f.put_text(&l, r.x, r.y + (r.h - l.height) / 2.0);
}

/// A one-line [`small`]'s height (16, or the line's own when taller).
fn small_height(f: &mut Frame) -> f32 {
    f.lay_out("Ag", &Style::body(13.0, subtle()).weight(600), None)
        .height
        .max(16.0)
}

fn small(f: &mut Frame, text: &str, color: [f32; 4], h: f32) {
    let max = f.remaining().w;
    let l = f.lay_out(text, &Style::body(13.0, color).weight(600), Some(max));
    let r = f.alloc(0.0, h.max(l.height));
    f.put_text(&l, r.x, r.y);
}

fn settings(f: &mut Frame, s: &mut State) {
    let t = f.theme();
    // the format: a kind (video, GIF, APNG, PNG, PSD), then which of it
    small(f, "Format", subtle(), 16.0);
    let mut group = GROUPS
        .iter()
        .position(|g| g.1.contains(&s.export.format))
        .unwrap_or(0);
    let items: Vec<(&str, &str)> = GROUP_ICONS
        .iter()
        .copied()
        .zip(GROUPS.iter().map(|g| g.0))
        .collect();
    if f.icon_tabs("export/format", &items, &mut group, &[])
        .changed
    {
        let x = &mut s.export;
        // (a video: one this FFmpeg can write, MP4 first)
        x.format = GROUPS[group]
            .1
            .iter()
            .copied()
            .find(|fm| x.available(*fm) || x.videos.is_none())
            .unwrap_or(GROUPS[group].1[0]);
        x.files = match x.format {
            Format::Psd => Files::PerFrame,
            _ => Files::Usual,
        };
    }
    let ks = kinds(&s.export);
    if ks.len() > 1 {
        let names: Vec<&str> = ks.iter().map(|k| k.0).collect();
        let mut i = ks
            .iter()
            .position(|k| (k.1, k.2) == (s.export.format, s.export.files))
            .unwrap_or(0);
        if f.tabs("export/kind", &names, &mut i).changed {
            (s.export.format, s.export.files) = (ks[i].1, ks[i].2);
        }
    }
    if s.export.format == Format::Psd && s.export.files == Files::Usual {
        // the frame showing, at the document's size, with its layers
        small(f, "This frame", subtle(), 16.0);
        small(
            f,
            &format!(
                "Frame {} · {} × {} · layers, groups and masks",
                s.frame + 1,
                s.view.doc_w,
                s.view.doc_h
            ),
            t.ink,
            16.0,
        );
        if let Some(n) = note(&s.export) {
            small(f, n, subtle(), 16.0);
        }
        return;
    }
    // the frames: the cut, the loop range, the scene, every scene
    let (first, last) = range(s, true);
    small(f, "Frames", subtle(), 16.0);
    let scene_n = cuts::scene_len(s, s.cuts.scene);
    let all_n: u32 = (0..s.cuts.scenes.len())
        .map(|i| cuts::scene_len(s, i))
        .sum();
    let cut = format!("Whole cut · {}", s.frames);
    let looped = format!("Loop range · {}–{}", first + 1, last + 1);
    let scene = format!("Scene · {scene_n}");
    let all = format!("Everything · {all_n}");
    // (tab → (scope, loop only))
    let mut tabs: Vec<(&str, usize, bool)> = vec![(cut.as_str(), 0, false)];
    if s.sheet.loop_range.is_some() {
        tabs.push((&looped, 0, true));
    } else {
        s.export.loop_only = false;
    }
    tabs.push((&scene, 1, false));
    if s.cuts.scenes.len() > 1 {
        tabs.push((&all, 2, false));
    } else if s.export.scope == 2 {
        s.export.scope = 1;
    }
    let items: Vec<&str> = tabs.iter().map(|t| t.0).collect();
    let mut which = tabs
        .iter()
        .position(|t| t.1 == s.export.scope && (t.1 != 0 || t.2 == s.export.loop_only))
        .unwrap_or(0);
    if f.tabs("export/range", &items, &mut which).changed {
        s.export.scope = tabs[which].1;
        s.export.loop_only = tabs[which].2;
    }
    // the layers, by stage (when the layers have stages)
    if !s.stages.is_empty() {
        small(f, "Layers", subtle(), 16.0);
        use crate::shell::engine::export::SHOWS;
        let mut show = s.export.show.min(SHOWS.len() - 1);
        if f.tabs("export/show", &SHOWS, &mut show).changed {
            s.export.show = show;
        }
    }
    // the size (the first cut's camera's: the document's when it has none)
    small(f, "Size", subtle(), 16.0);
    // (pixel art: the whole multiples too)
    let offered = if s.pixel.on {
        SIZES.len()
    } else {
        crate::shell::engine::export::SIZES_USUAL
    };
    let names: Vec<&str> = SIZES.iter().take(offered).map(|z| z.0).collect();
    let mut size = s.export.size.min(offered - 1);
    if f.tabs("export/size", &names, &mut size).changed {
        s.export.size = size;
    }
    // pixel art: every frame in one picture for a game engine, with its JSON
    if s.pixel.on
        && f.button(
            "export/sprites",
            "Sprite sheet + JSON…",
            krayumi_ui::ui::Kind::Secondary,
        )
        .clicked
    {
        s.actions.push(crate::state::Action::Other(
            crate::shell::engine::pixel_art::SHEET.into(),
        ));
    }
    // a tall canvas as numbered webtoon strips (S19-T17)
    if f.button(
        "export/webtoon",
        "Webtoon strips…",
        krayumi_ui::ui::Kind::Secondary,
    )
    .clicked
    {
        s.export.open = false;
        s.actions.push(crate::state::Action::Other(
            crate::shell::engine::webtoon::OPEN.into(),
        ));
    }
    // for game engines and web pages: atlases, Godot, Unity, Lottie
    if f.button(
        "export/games",
        "For games and the web…",
        krayumi_ui::ui::Kind::Secondary,
    )
    .clicked
    {
        s.actions.push(crate::state::Action::Other(
            crate::shell::engine::game_export::OPEN.into(),
        ));
    }
    // 1×, 2×, 3× at once, for apps and web pages (#403)
    if f.button(
        "export/screens",
        "For screens (1×, 2×, 3×)…",
        krayumi_ui::ui::Kind::Secondary,
    )
    .clicked
    {
        s.export.open = false;
        s.actions.push(crate::state::Action::Other(
            crate::shell::engine::screens::OPEN.into(),
        ));
    }
    let video = is_video(s.export.format);
    let first_cut = match s.export.scope {
        2 => (0, 0),
        1 => (s.cuts.scene, 0),
        _ => (s.cuts.scene, s.cuts.cut),
    };
    let cam = cuts::camera_of(s, first_cut.0, first_cut.1);
    let (w, h) = out_size(
        s.export.size,
        cam.w.round() as u32,
        cam.h.round() as u32,
        video,
    );
    let n = match s.export.scope {
        1 => scene_n,
        2 => all_n,
        _ => {
            let (a, b) = range(s, s.export.loop_only);
            b - a + 1
        }
    };
    // the frame rate: the project's, or another (frames follow time)
    small(f, "Frame rate", subtle(), 16.0);
    let rates: Vec<u32> = std::iter::once(0)
        .chain(FPS_CHOICES.into_iter().filter(|r| *r != s.fps))
        .collect();
    let labels: Vec<String> = rates
        .iter()
        .map(|r| match r {
            0 => format!("{} fps", s.fps),
            r => r.to_string(),
        })
        .collect();
    let refs: Vec<&str> = labels.iter().map(|l| l.as_str()).collect();
    let mut ri = rates.iter().position(|r| *r == s.export.fps).unwrap_or(0);
    if f.tabs("export/fps", &refs, &mut ri).changed {
        s.export.fps = rates[ri];
    }
    let fps = if s.export.fps > 0 {
        s.export.fps
    } else {
        s.fps
    };
    // (another rate: each cut resampled on its own, as the export does)
    let n = if fps == s.fps {
        n
    } else {
        crate::shell::engine::export::frame_count(s)
    };
    let files = match (s.export.format, s.export.files) {
        (Format::Psd, _) => " · a Photoshop file a frame",
        (Format::Png, Files::PerLayer) => " · a sequence a layer",
        _ => "",
    };
    small(
        f,
        &format!("{w} × {h} · {fps} fps · {n} frames{files}"),
        t.ink,
        16.0,
    );
    if s.export.can_be_transparent() {
        let mut on = s.export.transparent;
        if f.toggle("export/transparent", "Transparent background", &mut on)
            .changed
        {
            s.export.transparent = on;
        }
    }
    // (not for print now: a printer's profile still being asked for isn't wanted)
    if !s.export.print || !matches!(s.export.format, Format::Tiff | Format::Pdf) {
        forget_profile_ask();
    }
    if matches!(s.export.format, Format::Tiff | Format::Pdf) {
        let mut on = s.export.print;
        if f.toggle("export/print", "For print (CMYK, for a printer)", &mut on)
            .changed
        {
            s.export.print = on;
        }
        if s.export.print {
            debug_assert_eq!(colour::print::Press::ALL.len(), 3);
            // (short: the paper and where its standard is used; then the printer's own)
            let names = [
                "Europe (FOGRA39)",
                "US (GRACoL)",
                "US magazine (SWOP)",
                "My printer’s…",
            ];
            // (the printer's profile chosen in the system's dialog, once it's answered)
            if let Some(a) = PROFILE_ASKED.lock().ok().and_then(|mut a| {
                let got = a.as_ref()?.answer()?;
                *a = None;
                Some(got)
            }) && let Some(path) = a
            {
                s.export.profile = Some(path);
                s.export.press = crate::shell::engine::export::OWN_PROFILE;
            }
            let r = f.alloc(0.0, 44.0);
            let mut picked = s.export.press.min(names.len() - 1);
            if crate::shell::kit::choices(f, "export/press", r, &names, &mut picked) {
                if picked == crate::shell::engine::export::OWN_PROFILE {
                    if let Ok(mut a) = PROFILE_ASKED.lock() {
                        *a = Some(crate::shell::dialog::ask(crate::shell::dialog::Ask {
                            title: "Your printer’s colour profile".into(),
                            save: false,
                            name: None,
                            filters: vec![(
                                "Colour profiles".into(),
                                vec!["*.icc".into(), "*.icm".into()],
                            )],
                        }));
                    }
                } else {
                    // (another paper picked: a profile still being asked for isn't wanted)
                    forget_profile_ask();
                    s.export.press = picked;
                }
            }
            if s.export.press == crate::shell::engine::export::OWN_PROFILE
                && let Some(p) = &s.export.profile
            {
                let name = p
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                small(f, &format!("Profile: {name}"), subtle(), 16.0);
            }
            let mut exact = s.export.relative;
            if f.toggle(
                "export/relative",
                "Keep the colours it can print exact (flat art)",
                &mut exact,
            )
            .changed
            {
                s.export.relative = exact;
            }
        }
    }
    // black and white for print (manga pages: screentones come out as crisp dots)
    if s.export.format == Format::Png && s.export.files == Files::Usual
        || s.export.format == Format::Tiff && !s.export.print
    {
        let mut on = s.export.one_bit;
        if f.toggle(
            "export/one-bit",
            "Black and white, 1 bit (manga print)",
            &mut on,
        )
        .changed
        {
            s.export.one_bit = on;
        }
        if s.export.one_bit {
            use crate::shell::engine::export::ONE_BIT_DPIS;
            let names: Vec<String> = ONE_BIT_DPIS.iter().map(|d| format!("{d} dpi")).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let r = f.alloc(0.0, 44.0);
            let mut picked = ONE_BIT_DPIS
                .iter()
                .position(|d| *d == s.export.one_bit_dpi)
                .unwrap_or(0);
            if crate::shell::kit::choices(f, "export/one-bit-dpi", r, &refs, &mut picked) {
                s.export.one_bit_dpi = ONE_BIT_DPIS[picked];
            }
            let (canvas, out) = (s.export.canvas_dpi, s.export.one_bit_dpi);
            let note = if canvas == out {
                format!("The canvas is {canvas} dpi.")
            } else {
                format!("The canvas is {canvas} dpi: scaled to {out} dpi.")
            };
            small(f, &note, subtle(), 16.0);
        }
    }
    if matches!(s.export.format, Format::Gif | Format::Apng) {
        let mut once = s.export.once;
        if f.toggle("export/once", "Play once (don't loop)", &mut once)
            .changed
        {
            s.export.once = once;
        }
    }
    burn_in(f, s);
    if let Some(n) = note(&s.export) {
        small(f, n, subtle(), 16.0);
    }
}

/// Whether this export can have review burn-in (S23-T29): a video, an animation or a
/// picture sequence (not files written a frame or a layer at a time).
fn burn_offered(x: &crate::shell::engine::export::ExportUi) -> bool {
    x.files == Files::Usual && !matches!(x.format, Format::Psd | Format::Pdf | Format::Cbz)
}

/// Review burn-in: the switch; on, which names and numbers, where, how big, a watermark.
fn burn_in(f: &mut Frame, s: &mut State) {
    use crate::shell::engine::export::burn::{PLACES, SIZES};
    if !burn_offered(&s.export) {
        return;
    }
    let mut on = s.export.burn.on;
    if f.toggle(
        "export/burn",
        "Review burn-in (cut, frame, timecode)",
        &mut on,
    )
    .changed
    {
        // (an action, so practice sees it)
        s.actions.push(Action::Other(
            if on {
                crate::shell::engine::export::ops::BURN_ON
            } else {
                crate::shell::engine::export::ops::BURN_OFF
            }
            .into(),
        ));
    }
    if !s.export.burn.on {
        return;
    }
    let b = &mut s.export.burn;
    let mut fields = [
        ("project", "Project", b.project),
        ("scene", "Scene", b.scene),
        ("cut", "Cut", b.cut),
        ("frame", "Frame", b.frame),
        ("timecode", "Timecode", b.timecode),
        ("date", "Date", b.date),
    ];
    for half in fields.chunks_mut(3) {
        f.row(36.0, |f| {
            for (key, label, on) in half.iter_mut() {
                let kind = if *on { Kind::Primary } else { Kind::Secondary };
                if f.button(&format!("export/burn-{key}"), label, kind).clicked {
                    *on = !*on;
                }
            }
        });
    }
    [b.project, b.scene, b.cut, b.frame, b.timecode, b.date] = fields.map(|x| x.2);
    let arrows = ["↖", "↑", "↗", "↙", "↓", "↘"];
    let mut place = b.place.min(PLACES.len() - 1);
    if f.tabs("export/burn-place", &arrows, &mut place).changed {
        b.place = place;
    }
    f.row(36.0, |f| {
        f.text_field(
            "export/burn-watermark",
            &mut b.watermark,
            "Watermark (none)",
            170.0,
        );
        for (i, (_, name)) in SIZES.iter().enumerate() {
            let kind = if b.size == i {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            if f.button(&format!("export/burn-size-{i}"), &name[..1], kind)
                .clicked
            {
                b.size = i;
            }
        }
    });
}

/// Export… and Cancel.
fn buttons(f: &mut Frame, s: &State, actions: &mut Vec<Action>) {
    let asking = s.export.status == Status::Asking;
    let can = s.export.available(s.export.format) && !asking;
    f.row(44.0, |f| {
        f.then_right();
        let label = if asking {
            "Choosing a file…"
        } else {
            "Export…"
        };
        let kind = if can { Kind::Primary } else { Kind::Secondary };
        if f.button("export/go", label, kind).clicked && can {
            actions.push(Action::Other(ops::START.into()));
        }
        let back = if asking { ops::CANCEL } else { ops::CLOSE };
        if f.button("export/close", "Cancel", Kind::Ghost).clicked {
            actions.push(Action::Other(back.into()));
        }
    });
}

fn running(f: &mut Frame, done: u32, total: u32, actions: &mut Vec<Action>) {
    let t = f.theme();
    title(f, "Exporting…");
    small(
        f,
        &format!("Frame {} of {total}", done.min(total)),
        t.ink,
        18.0,
    );
    let r = f.alloc(0.0, 8.0);
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.line).radius(4.0));
    let u = if total > 0 {
        done as f32 / total as f32
    } else {
        0.0
    };
    if u > 0.0 {
        f.put(Quad::rect(r.x, r.y, (r.w * u).max(8.0), r.h, t.coral).radius(4.0));
    }
    f.row(44.0, |f| {
        f.then_right();
        if f.button("export/cancel", "Cancel", Kind::Secondary).clicked {
            actions.push(Action::Other(ops::CANCEL.into()));
        }
    });
}

fn done(f: &mut Frame, p: &std::path::Path, actions: &mut Vec<Action>) {
    let t = f.theme();
    title(f, "Exported");
    let name = p
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let dir = p
        .parent()
        .map_or_else(String::new, |d| d.display().to_string());
    small(f, &format!("Exported to {name}"), t.ink, 18.0);
    small(f, &dir, alpha(subtle(), 0.9), 16.0);
    f.row(44.0, |f| {
        f.then_right();
        if f.button("export/done", "Done", Kind::Primary).clicked {
            actions.push(Action::Other(ops::CLOSE.into()));
        }
        if f.button("export/show", "Show in folder", Kind::Secondary)
            .clicked
        {
            actions.push(Action::Other(ops::SHOW.into()));
        }
    });
}

fn failed(f: &mut Frame, m: &str, actions: &mut Vec<Action>) {
    title(f, "Couldn't export");
    small(f, m, subtle(), 16.0);
    f.row(44.0, |f| {
        f.then_right();
        if f.button("export/fail-back", "Back", Kind::Primary).clicked {
            actions.push(Action::Other(ops::BACK.into()));
        }
        if f.button("export/fail-close", "Close", Kind::Ghost).clicked {
            actions.push(Action::Other(ops::CLOSE.into()));
        }
    });
}

/// The dialog's kinds of format, and the formats of each.
/// Each format kind's icon (24 × 24), in [`GROUPS`]' order.
const GROUP_ICONS: [&str; 7] = [
    "M3 6h14v12H3z M17 10l4-3v10l-4-3",
    "M4 5h16v14H4z M8 10h2 M8 14h2 M13 10v4 M16 10h-1v4",
    "M4 5h16v14H4z M9 9l6 3-6 3z",
    "M4 4h16v16H4z M4 15l5-5 5 5 3-3 3 3",
    "M3 6h12v12H3z M9 3h12v12",
    "M6 3h9l4 4v14H6z M15 3v4h4",
    "M4 4h16v16H4z M4 9h16 M9 9v11",
];
const GROUPS: [(&str, &[Format]); 7] = [
    ("Video", &[Format::Mp4, Format::Prores, Format::Webm]),
    ("GIF", &[Format::Gif]),
    ("APNG", &[Format::Apng]),
    ("PNG", &[Format::Png]),
    (
        "Pictures",
        &[Format::Jpeg, Format::Webp, Format::Tiff, Format::Avif],
    ),
    ("PDF", &[Format::Pdf, Format::Cbz]),
    ("PSD", &[Format::Psd]),
];

/// Which of the picked kind: (its name, format, files); one for a kind with no choice.
fn kinds(x: &crate::shell::engine::export::ExportUi) -> Vec<(&'static str, Format, Files)> {
    match x.format {
        Format::Mp4 | Format::Prores | Format::Webm => [Format::Mp4, Format::Prores, Format::Webm]
            .into_iter()
            .filter(|fm| x.available(*fm) || x.videos.is_none())
            .map(|fm| (format_name(fm), fm, Files::Usual))
            .collect(),
        Format::Png => vec![
            ("Sequence", Format::Png, Files::Usual),
            ("A sequence a layer", Format::Png, Files::PerLayer),
        ],
        Format::Psd => vec![
            ("Every frame", Format::Psd, Files::PerFrame),
            ("This frame", Format::Psd, Files::Usual),
        ],
        Format::Jpeg | Format::Webp | Format::Tiff | Format::Avif => {
            [Format::Jpeg, Format::Webp, Format::Tiff, Format::Avif]
                .into_iter()
                .map(|fm| (format_name(fm), fm, Files::Usual))
                .collect()
        }
        // a document of pages, or a comic book (CBZ) for comic readers
        Format::Pdf | Format::Cbz => vec![
            ("PDF document", Format::Pdf, Files::Usual),
            ("Comic book (CBZ)", Format::Cbz, Files::Usual),
        ],
        f => vec![(format_name(f), f, Files::Usual)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Workspace;

    /// The card is as tall as what it draws, whatever the format, the kinds of it, the
    /// stages, the frame rate and FFmpeg.
    #[test]
    fn the_cards_height_fits_what_it_draws() {
        use krayumi_gpu::{Error, Gpu, Renderer2d};
        let gpu = match Gpu::new() {
            Ok(g) => g,
            Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
                eprintln!("skipped: {e}");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        let mut r = Renderer2d::new(&gpu).unwrap();
        let mut ui = krayumi_ui::ui::Ui::new(1.0);
        ui.text.wait_for_fonts();
        let mut left = |s: &mut State| -> f32 {
            LEFT.set(f32::NAN);
            for _ in 0..3 {
                ui.pass(&mut r, 1440.0, 900.0, |f| {
                    crate::shell::build(f, s, 1440.0, 900.0);
                });
                s.actions.clear();
            }
            LEFT.get()
        };
        let base = || {
            let mut s = State::demo();
            s.workspace = Workspace::Animate;
            s.export.open = true;
            s.export.videos = Some(vec![Format::Mp4, Format::Prores, Format::Webm]);
            s
        };
        let mut cases: Vec<(&str, State)> = vec![("mp4", base())];
        for (name, format, files, videos) in [
            ("prores", Format::Prores, Files::Usual, None),
            ("gif", Format::Gif, Files::Usual, None),
            ("apng", Format::Apng, Files::Usual, None),
            ("png", Format::Png, Files::Usual, None),
            ("png layers", Format::Png, Files::PerLayer, None),
            ("psd each", Format::Psd, Files::PerFrame, None),
            ("psd one", Format::Psd, Files::Usual, None),
            ("jpeg", Format::Jpeg, Files::Usual, None),
            ("pdf", Format::Pdf, Files::Usual, None),
            ("cbz", Format::Cbz, Files::Usual, None),
            ("no ffmpeg", Format::Gif, Files::Usual, Some(Vec::new())),
            (
                "mp4 only",
                Format::Mp4,
                Files::Usual,
                Some(vec![Format::Mp4]),
            ),
        ] {
            let mut s = base();
            (s.export.format, s.export.files) = (format, files);
            if let Some(v) = videos {
                s.export.videos = Some(v);
            }
            cases.push((name, s));
        }
        let mut s = base();
        s.export.format = Format::Tiff;
        s.export.print = true;
        cases.push(("tiff for print", s));
        let mut s = base();
        s.export.format = Format::Png;
        s.export.one_bit = true;
        s.export.canvas_dpi = 350;
        cases.push(("png, 1 bit", s));
        let mut s = base();
        s.export.format = Format::Tiff;
        s.export.one_bit = true;
        cases.push(("tiff, 1 bit", s));
        let mut s = base();
        s.export.format = Format::Pdf;
        s.export.print = true;
        s.export.press = crate::shell::engine::export::OWN_PROFILE;
        s.export.profile = Some("/x/printer.icc".into());
        cases.push(("pdf for print, own profile", s));
        let mut s = base();
        s.export.format = Format::Webm;
        s.export.transparent = true;
        s.stages.insert(s.sheet.tracks[0].layer, "rough".into());
        s.export.fps = 12;
        cases.push(("webm, stages, 12 fps", s));
        let mut s = base();
        s.export.burn.on = true;
        cases.push(("mp4 with review burn-in", s));
        for (name, mut s) in cases {
            let got = left(&mut s);
            eprintln!("{name}: {got} left");
            // (what the column has after its last row's gap: the card's 2 spare pixels)
            assert!((got - (2.0 - GAP)).abs() < 0.5, "{name}: {got} left");
        }
    }

    /// The dialog in each of its states, drawn off-screen (no window): `PP_SHOTS` = where.
    #[test]
    #[ignore = "pictures: PP_SHOTS=dir cargo test -p krayumi-native -- --ignored export_dialog_pictures"]
    fn export_dialog_pictures() {
        let dir = std::env::var("PP_SHOTS").expect("PP_SHOTS");
        let base = || {
            let mut s = State::demo();
            s.workspace = Workspace::Animate;
            s.export.open = true;
            s.export.videos = Some(vec![Format::Mp4, Format::Webm]);
            s
        };
        let mut shots: Vec<(&str, State)> = Vec::new();
        shots.push(("settings-mp4", base()));
        let mut s = base();
        s.export.format = Format::Png;
        s.export.one_bit = true;
        s.export.canvas_dpi = 350;
        shots.push(("settings-png-1bit", s));
        let mut s = base();
        s.export.format = Format::Png;
        s.export.transparent = true;
        s.export.size = 3;
        s.sheet.loop_range = Some((4, 15));
        s.export.loop_only = true;
        shots.push(("settings-png-loop", s));
        let mut s = base();
        s.export.videos = Some(Vec::new());
        s.export.format = Format::Gif;
        shots.push(("no-ffmpeg", s));
        let mut s = base();
        s.export.status = Status::Running {
            done: 17,
            total: 48,
        };
        shots.push(("running", s));
        let mut s = base();
        s.export.status = Status::Done("/home/ana/Films/Ember/Cut 2.mp4".into());
        shots.push(("done", s));
        let mut s = base();
        s.export.status = Status::Failed("ffmpeg stopped: No space left on device".into());
        shots.push(("failed", s));
        let mut s = base();
        s.export.format = Format::Psd;
        shots.push(("settings-psd", s));
        for (name, mut s) in shots {
            crate::shell::render_png(&mut s, 1440, 900, 1.0, &format!("{dir}/export-{name}.png"))
                .unwrap();
        }
    }
}
