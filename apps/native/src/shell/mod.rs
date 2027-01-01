//! The app's shell: header, tool column, the canvas in its card, the side panel and the
//! bottom strip, laid out as the design's FullApp artboards, in a window or off-screen.
//!
//! Each piece lives in its own file and has one job: draw itself in its region from the
//! [`State`], change the state, and push [`crate::state::Action`]s.

pub mod a11y_names;
#[cfg(test)]
mod a11y_tests;
pub mod account_ui;
pub mod actions_pop;
pub mod actions_ui;
pub mod adjust_list;
pub mod adjust_ui;
pub mod align_ui;
pub mod artboards_ui;
pub mod badges_ui;
pub mod batch_ui;
pub mod beats_ui;
pub mod board_ui;
pub mod boil_ui;
pub mod bones_ui;
pub mod branches_ui;
pub mod break_ui;
pub mod brushes_ui;
pub mod bug_ui;
pub mod camera_ui;
pub mod canvas;
pub mod chart_ui;
pub mod check_ui;
pub mod clips_ui;
pub mod cloud_ui;
pub mod coach_ui;
pub mod colorize_ui;
pub mod colour_script_ui;
pub mod colour_values;
pub mod compose_ui;
pub mod comps_ui;
pub mod corner_cards;
pub mod corners;
#[cfg(test)]
mod corners_tests;
pub mod courses_ui;
pub mod crash_ui;
pub mod creator;
pub mod creator_advanced;
pub mod demo;
pub mod devices_ui;
#[cfg(feature = "devtools")]
pub mod devtools_ui;
pub mod dialog;
pub mod dialogs;
pub mod drills_ui;
pub mod engine;
pub mod export_ui;
pub mod features;
pub mod fill_check_ui;
pub mod fill_ui;
pub mod film_ui;
pub mod find_ui;
pub mod finish_ui;
pub mod gallery;
pub mod gallery_files;
pub mod game_ui;
pub mod games_ui;
pub mod gamut;
pub mod gamut_ui;
pub mod gestures;
pub mod gradient_ui;
pub mod guide;
pub mod guided_ui;
pub mod handoff_ui;
pub mod header;
pub mod help;
pub mod help_ui;
pub mod history_ui;
pub mod home;
pub mod hose_ui;
pub mod hub;
pub mod inbetween_ui;
pub mod kit;
pub mod labels_ui;
pub mod layout;
pub mod lesson_photos;
pub mod library_ui;
pub mod light_guide_ui;
pub mod light_ui;
pub mod line_weight_ui;
pub mod lipsync_ui;
pub mod live_ui;
pub mod mannequin_ui;
pub mod mixer_ui;
pub mod mode;
pub mod moodboard_ui;
pub mod motion_ui;
pub mod navigator_ui;
pub mod normal_map_ui;
pub mod notes_ui;
#[cfg(test)]
mod offline_tests;
#[cfg(test)]
mod pack_kinds_tests;
pub mod paint3d_ui;
pub mod palette;
pub mod palette_files;
pub mod palettes;
pub mod panel;
pub mod panels_ui;
pub mod paper_ui;
pub mod particles_ui;
pub mod path_preview;
pub mod pdf_ui;
pub mod pen_calibrate;
pub mod pencil_ui;
pub mod pentest_ui;
pub mod perform_ui;
pub mod phone_ui;
pub mod player_ui;
pub mod plugins_ui;
pub mod pose_window;
pub mod post_ui;
pub mod print_ui;
pub mod printing;
pub mod profile_ui;
pub mod prompts_ui;
pub mod rate_ui;
pub mod record_ui;
pub mod redraw_ui;
pub mod refine_ui;
pub mod refs;
pub mod replay_ui;
pub mod reports_ui;
pub mod retime_ui;
pub mod ring;
pub mod scan_ui;
pub mod scene3d_ui;
pub mod scenes_ui;
#[cfg(test)]
mod screens_tests;
pub mod screens_ui;
#[cfg(test)]
mod shadow_tests;
pub mod shake_ui;
pub mod shape_ui;
pub mod share_ui;
pub mod shift_ui;
pub mod shortcuts;
pub mod shots_ui;
mod sketch_ui;
pub mod smear_ui;
pub mod sound_mixer_ui;
pub mod splash;
pub mod spotlight;
pub mod sprite_ui;
pub mod strips;
pub mod stroke_ui;
pub mod style_ui;
pub mod tabs_ui;
pub mod timesheet_ui;
pub mod titles_ui;
pub mod together_start;
pub mod together_ui;
pub mod tone_ui;
pub mod tools;
pub mod touch;
pub mod tour;
pub mod track_ui;
pub mod update_ui;
pub mod video_ref_ui;
pub mod view;
pub mod views_ui;
pub mod vkeys;
pub mod voice_ui;
pub mod walk_ui;
pub mod webtoon_ui;
#[cfg(test)]
mod wired_tests;
pub mod workspaces;
pub mod xp_ui;

use krayumi_gpu::{Canvas, Compositor, FrameImage, Gpu, Renderer2d};
use krayumi_ui::ui::{Frame, Rect, Ui};

use crate::shell::engine::files;
use crate::state::State;

/// The panel's and the timeline's edges (towards the canvas): a drag there resizes them (the
/// current app's), within [`crate::settings::DOCK_WIDTHS`] and `BOTTOM_HEIGHTS`.
fn edges(f: &mut Frame, r: &layout::Regions, s: &mut State) {
    use crate::settings::{BOTTOM_HEIGHTS, DOCK_WIDTHS};
    use krayumi_ui::ui::id;
    let t = f.theme();
    let p = f.pointer();
    let left = s.settings.left_handed;
    let mut zones = Vec::new();
    if r.panel.w > 0.0 {
        // (the gap between the canvas and the panel)
        let x = if left {
            r.panel.right()
        } else {
            r.panel.x - layout::GAP
        };
        zones.push((0u8, Rect::new(x, r.panel.y, layout::GAP, r.panel.h)));
    }
    if r.strip.h > 0.0 && s.workspace.has_timeline() {
        zones.push((
            1u8,
            Rect::new(r.strip.x, r.strip.y - layout::GAP, r.strip.w, layout::GAP),
        ));
    }
    for (what, z) in zones {
        let res = f.interact(id(&format!("shell/edge/{what}")), z);
        // (dragged with the pointer; the keyboard has Settings › Layout instead)
        f.describe(
            &format!("shell/edge/{what}"),
            krayumi_ui::a11y::Role::Generic,
            if what == 0 {
                "Panel width"
            } else {
                "Timeline height"
            },
        );
        if let Some(n) = f.node(id(&format!("shell/edge/{what}"))) {
            n.focusable = false;
        }
        let l = &mut s.settings.layout;
        if res.held && p.down {
            let (from, size) = *s.panel.edge.get_or_insert(if what == 0 {
                (p.x, l.dock_width as f32)
            } else {
                (
                    p.y,
                    if l.bottom_height > 0 {
                        l.bottom_height as f32
                    } else {
                        r.strip.h
                    },
                )
            });
            if what == 0 {
                let d = if left { p.x - from } else { from - p.x };
                l.dock_width = (size + d)
                    .round()
                    .clamp(DOCK_WIDTHS.0 as f32, DOCK_WIDTHS.1 as f32)
                    as u32;
            } else {
                l.bottom_height = (size + from - p.y)
                    .round()
                    .clamp(BOTTOM_HEIGHTS.0 as f32, BOTTOM_HEIGHTS.1 as f32)
                    as u32;
            }
        } else if res.hovered || res.held {
            s.panel.edge = None;
        }
        if res.hovered || res.held {
            // a grip in the gap
            let g = if what == 0 {
                Rect::new(z.x + z.w / 2.0 - 2.0, z.y + z.h / 2.0 - 24.0, 4.0, 48.0)
            } else {
                Rect::new(z.x + z.w / 2.0 - 24.0, z.y + z.h / 2.0 - 2.0, 48.0, 4.0)
            };
            f.put(
                krayumi_gpu::Quad::rect(g.x, g.y, g.w, g.h, krayumi_ui::theme::alpha(t.ink, 0.35))
                    .radius(2.0),
            );
            f.tooltip(
                id(&format!("shell/edge/{what}")),
                if what == 0 {
                    "Drag to make the panel wider or narrower"
                } else {
                    "Drag to make the timeline taller or shorter"
                },
                z,
            );
        }
    }
    if !p.down {
        s.panel.edge = None;
    }
}

/// One pass of the whole shell. Returns the quad index the canvas goes in front of, and the
/// canvas's rectangle (logical pixels) inside its card.
pub fn build(f: &mut Frame, s: &mut State, width: f32, height: f32) -> (usize, Rect) {
    s.keyboard_used |= f.keyboard_shown();
    // the colour before this one, for X (a drag settles when it's let go)
    colour_values::track_previous(s, f.pointer().down);
    let win = Rect::new(0.0, 0.0, width, height);
    // the project drawn with friends now: kept for Home's "Drawn with friends"
    note_drawn_together(s);
    // (no keyboard: help, tours and practice leave keys out, the start page's too, #1163)
    help::set_no_keys(s.settings.no_keyboard);
    // (community brushes: the account's network work finished here, S21-T12)
    account_ui::tick(f, s);
    cloud_ui::tick(f, s);
    // (XP: awards and drawing time into the ledger, sent to the account, S17-T22)
    xp_ui::tick(f, s);
    prompts_ui::tick(f, s);
    courses_ui::tick(f, s);
    reports_ui::tick(f, s);
    // (a project opened to be posted from the hub: its post window, once it's in)
    hub::post::after_open(s);
    s.canvas_ui.clear();
    // (each tool's own pointer over the canvas: its icon ready in the atlas)
    canvas::prepare_cursor(f, s);
    // (a window picked from the project menu: the open ones put away first)
    corners::later(f, s);
    if s.home.shown {
        // the start page instead of the studio (the project stays open behind it); the
        // tabs over it once two are open
        tabs_ui::keys(f, s);
        let page = tabs_ui::strip(f, win.inset(8.0), s);
        let page = if page == win.inset(8.0) {
            win
        } else {
            Rect::new(0.0, page.y - 8.0, width, height - page.y + 8.0)
        };
        hub::build(f, page, s);
        // (Drills and lessons opens over the start page too: Practice's Pick a drill)
        drills_ui::build(f, win, win, s);
        tabs_ui::confirm(f, win, s);
        dialogs::build(f, win, s);
        together_start::window(f, win, s);
        // (the first time: the tour offered over the start page)
        tour::build(f, win, s);
        crash_ui::window(f, win, s);
        bug_ui::window(f, win, s);
        post_ui::window(f, win, s);
        share_ui::window(f, win, s);
        cloud_ui::window(f, win, s);
        files::popup::build(f, Rect::new(0.0, 0.0, width, width * 0.6), s);
        xp_ui::party(f, win, s);
        update_ui::card(f, win, s);
        splash::build(f, win, s);
        a11y_names::apply(f);
        return (f.mark(), Rect::default());
    }
    // the workspace in use: its layout, tab and tools
    workspaces::sync(s);
    // (the canvas-first interface: the canvas is the whole window, the controls in its
    // corners, S18-T51; else the classic header, rail and panel)
    let corners_ui = s.settings.corners();
    // (a fitted page sits in the room the corners' controls and the strip leave)
    view::set_fit_inset(if corners_ui {
        games_ui::fit_inset(corners::fit_inset(win, s), s)
    } else {
        [0.0; 4]
    });
    corners::set_room(corners_ui.then(|| corners::room(win, s)));
    let r = if corners_ui {
        corners::regions(width, height, s.workspace, &s.settings.layout)
    } else {
        layout::regions_with(
            width,
            height,
            s.workspace,
            s.settings.left_handed,
            &s.settings.layout,
        )
    };
    guide::keys(f, s);
    // (the command palette's keys first: while it's open the arrows and Enter are its)
    palette::keys(f, s);
    if corners_ui {
        header::keys(f, s);
        tools::track(s);
        tools::keys(f, s);
    } else {
        header::build(f, r.header, s);
        if let Some(tr) = r.tools {
            tools::build(f, tr, s);
        }
    }
    // (where a pen on the reference draws: the viewer says, if it shows this pass)
    s.tooling.refs.pen_area = None;
    #[cfg(test)]
    s.panel.hits.retain(|(n, _)| !n.starts_with("refs/side/"));
    s.tooling.refs.showing = false;
    refs::alt_r(f, s);
    // the reference beside the canvas takes part of its area
    let whole_canvas = r.canvas;
    let (canvas_area, side) = refs::split_canvas(r.canvas, s);
    let r = layout::Regions {
        canvas: canvas_area,
        ..r
    };
    if let Some(sr) = side {
        // (the canvas-first interface: below the top right corner's controls, never under
        // them)
        let sr = if corners_ui {
            let k = corners::top_clear();
            Rect::new(sr.x, sr.y + k, sr.w, (sr.h - k).max(0.0))
        } else {
            sr
        };
        refs::side(f, sr, whole_canvas, s);
    }
    // the projects open in tabs: their strip over the canvas, once two are open
    tabs_ui::keys(f, s);
    // (the canvas-first interface: the tabs between its top clusters, the canvas whole;
    // drawn across the top they were under the top left corner's controls)
    let tabbed = if corners_ui {
        // (drawn with the corners, after the canvas card that fills the window)
        r.canvas
    } else {
        tabs_ui::strip(f, r.canvas, s)
    };
    let r = layout::Regions {
        canvas: tabbed,
        ..r
    };
    // View › New view: the view worked in is the canvas card from here on
    let whole_card = r.canvas;
    let (worked, second) = views_ui::cards(f, r.canvas, s);
    let r = layout::Regions {
        canvas: worked,
        ..r
    };
    if let Some(r2) = second {
        // (the canvas-first interface: below the top right corner's controls)
        let r2 = if corners_ui {
            let k = corners::top_clear();
            Rect::new(r2.x, r2.y + k, r2.w, (r2.h - k).max(0.0))
        } else {
            r2
        };
        views_ui::other(f, r2, s);
    }
    // the canvas's card; the drawing goes in front of it, the rest in front of the drawing
    let canvas = canvas::card(f, r.canvas, s);
    if std::mem::take(&mut s.home.fit_view) {
        // (back from the start page: the project fills its card)
        s.view.reset(canvas);
    }
    let mark = f.mark();
    // (where a swatch dragged from the panel lands)
    s.panel.canvas = r.canvas;
    // (the Adjust panel's keys before the canvas tools': Escape puts the adjustment back)
    adjust_ui::keys(f, s);
    canvas::overlays(f, r.canvas, s);
    // where the cards over the canvas go: the canvas card, or in the canvas-first interface
    // the room its corners leave (never under the corners' controls or over the timeline)
    let room = canvas::labels_room(r.canvas);
    // the side panel's tabs torn off: cards over the canvas (before the tool windows, so a
    // window opened over a card is drawn over it, not under it)
    panel::floating_cards(f, win, room, r.panel.w > 0.0, s);
    shift_ui::build(f, r.canvas, s);
    adjust_ui::build(f, r.canvas, s);
    actions_ui::build(f, room, s);
    motion_ui::build(f, room, s);
    comps_ui::build(f, room, s);
    artboards_ui::build(f, r.canvas, s);
    navigator_ui::build(f, r.canvas, s);
    mixer_ui::build(f, room, s);
    devices_ui::card(f, r.canvas, s);
    views_ui::window(f, whole_card, s);
    views_ui::settings(f, win, whole_card, s);
    // (the canvas-first interface: the board in the room the corners leave, its bar never
    // over their controls)
    moodboard_ui::build(f, if corners_ui { room } else { r.canvas }, s);
    notes_ui::window(f, r.canvas, s);
    paint3d_ui::build(f, room, s);
    mannequin_ui::build(f, r.canvas, s);
    check_ui::build(f, r.canvas, s);
    coach_ui::build(f, r.canvas, s);
    library_ui::build(f, room, s);
    bones_ui::build(f, r.canvas, s);
    line_weight_ui::build(f, room, s);
    paper_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    // (over the canvas, the panel and the timeline: room for six panels)
    board_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    batch_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    retime_ui::build(f, room, s);
    chart_ui::guide(f, r.canvas, s);
    chart_ui::build(f, room, s);
    sound_mixer_ui::build(f, room, s);
    video_ref_ui::build(f, room, s);
    clips_ui::build(f, room, s);
    walk_ui::build(f, room, s);
    boil_ui::build(f, room, s);
    fill_check_ui::build(f, room, s);
    light_ui::build(f, room, s);
    light_guide_ui::build(f, room, r.canvas, s);
    track_ui::build(f, r.canvas, s);
    shake_ui::build(f, room, s);
    camera_ui::build(f, room, s);
    inbetween_ui::build(f, room, s);
    smear_ui::build(f, room, s);
    finish_ui::build(f, room, s);
    record_ui::build(f, room, s);
    particles_ui::build(f, room, s);
    webtoon_ui::build(f, room, s);
    sprite_ui::build(f, r.canvas, s);
    print_ui::build(f, room, s);
    find_ui::build(f, room, s);
    scene3d_ui::build(f, room, s);
    live_ui::build(f, room, s);
    labels_ui::build(f, room, s);
    titles_ui::build(f, room, s);
    rate_ui::build(f, room, s);
    handoff_ui::build(f, room, s);
    shots_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    colour_script_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    phone_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    perform_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    pencil_ui::build(
        f,
        if corners_ui {
            room
        } else {
            r.canvas.union(&r.panel).union(&r.strip)
        },
        s,
    );
    timesheet_ui::build(f, room, s);
    panels_ui::build(f, room, s);
    scan_ui::build(f, room, s);
    replay_ui::build(f, win, r.canvas, s);
    drills_ui::build(f, win, r.canvas, s);
    guided_ui::build(f, win, r.canvas, s);
    sketch_ui::build(f, canvas, s);
    colorize_ui::build(f, room, s);
    together_ui::canvas(f, r.canvas, s);
    if r.panel.w > 0.0 {
        panel::build(f, r.panel, s);
    }
    if r.strip.h > 0.0 {
        strips::build(f, r.strip, s);
        // (the canvas-first interface: the strip is over the canvas, and a press, a drag or
        // the wheel there is the timeline's, never the drawing's or the view's)
        if corners_ui {
            s.canvas_ui.push(r.strip);
        }
    }
    // (the regions by name, for Help's Show me)
    f.name_rect("region/canvas", r.canvas);
    f.name_rect("region/panel", r.panel);
    f.name_rect("region/strip", r.strip);
    // (the pose room popped out fills the window: the corners would sit under it and take
    // its top right buttons' presses, Pop in among them)
    let pose_room = s.mannequin.open && s.mannequin.popped && !s.mannequin.in_window;
    if corners_ui {
        // (a game's word, players and talk go under the corners' cards: the layers and the
        // colours open over them)
        games_ui::beside(f, room, canvas, s);
        if !pose_room {
            // the projects' tabs (two or more open): between the top clusters, over the
            // canvas
            let tr = corners::tabs_room();
            if tr.w > 120.0 && s.tabs.names.len() > 1 {
                tabs_ui::strip(f, tr, s);
                // (a press there is the tabs', never a dot on the drawing)
                s.canvas_ui
                    .push(Rect::new(tr.x, tr.y, tr.w, tabs_ui::STRIP_H - 8.0));
            }
            corners::build(f, win, s);
            tools::without_rail(f, s);
        }
        // "Save first?" (New or Open with unsaved changes), over the window
        files::popup::build(f, Rect::new(0.0, 0.0, width, width * 0.6), s);
    } else {
        games_ui::beside(f, room, canvas, s);
        edges(f, &r, s);
    }
    // (a colour for something else: over the card it's for)
    corner_cards::pick_window(f, win, s);
    refs::float_window(f, win, r.panel.w > 0.0, s);
    // the break reminder (S15-T18), in the canvas's corner: over the corner cards and the
    // rail (it's taller than the rail's foot since the redesign)
    break_ui::build(f, r.canvas, s);
    export_ui::build(f, s);
    lipsync_ui::build(f, win, s);
    game_ui::build(f, win, s);
    screens_ui::build(f, win, s);
    pdf_ui::build(f, win, s);
    redraw_ui::build(f, win, s);
    beats_ui::build(f, win, s);
    film_ui::build(f, win, s);
    together_start::away(f, s);
    together_ui::build(f, s);
    games_ui::build(f, win, room, s);
    tabs_ui::confirm(f, win, s);
    dialogs::build(f, win, s);
    // (the pen's calibration over everything: its targets where the pen handler looks)
    pen_calibrate::build(f, canvas, s);
    crash_ui::window(f, win, s);
    bug_ui::window(f, win, s);
    post_ui::window(f, win, s);
    share_ui::window(f, win, s);
    cloud_ui::window(f, win, s);
    prompts_ui::card(f, win, s);
    xp_ui::popover(f, win, s);
    badges_ui::window(f, win, s);
    profile_ui::window(f, win, s);
    xp_ui::party(f, win, s);
    update_ui::card(f, win, s);
    palette::build(f, win, s);
    // guide mode, then Help's Show me: over everything
    guide::build(f, win, s);
    spotlight::build(f, win, s);
    tour::build(f, win, s);
    // the start-up screen, over it all while the app loads
    splash::build(f, win, s);
    // (local builds with devtools: the timings overlay, F12)
    #[cfg(feature = "devtools")]
    devtools_ui::build(f, canvas);
    // the icon-only widgets' names, for assistive technology
    a11y_names::apply(f);
    // (XP's drawing time: presses on the canvas are the engine's to count)
    s.xp.canvas = canvas;
    (mark, canvas)
}

/// The state for one of the app's own windows, by name (`--render home`, `new`,
/// `settings`, `about`, `licences`), as a screenshot shows it: the start page with what it
/// lists (the folders `KRAYUMI_HOME` names, for screenshots), or the studio on the
/// demo project with the window up. None for any other name.
/// A screenshot's layer named by its place on the timeline (its id is given on the
/// engine's first tick): `render_png` puts the id in.
const TRACK_REF: u32 = u32::MAX - 64;
fn track_ref(i: usize) -> u32 {
    u32::MAX - i as u32
}

/// The Live performance window's screen: two sliders, one on the voice, one on a stick.
#[inline(never)]
fn perform_screen(s: &mut State) {
    use crate::shell::engine::{bones, perform};
    s.workspace = crate::state::Workspace::Animate;
    let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') else {
        return;
    };
    let (layer, rest) = (t.layer, t.drawing_at(0).max(1));
    let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let slider = |name: &str| bones::PoseSlider {
        name: name.into(),
        ..Default::default()
    };
    let wire = |slider, input: &str| perform::LiveWire {
        slider,
        input: input.into(),
        amount: 1.0,
    };
    let rig = bones::Rig {
        bones: vec![bones::Bone {
            head: (w * 0.45, h * 0.8),
            tail: (w * 0.45, h * 0.35),
            parent: None,
        }],
        rest,
        step: 1,
        sliders: vec![slider("Mouth open"), slider("Head left")],
        live: vec![wire(0, "mic"), wire(1, "axis:0-")],
        ..Default::default()
    };
    s.rigs.insert(layer, rig);
    s.perform = Some(perform::PerformUi {
        layer,
        values: vec![0.6, 0.2],
        address: Some("http://127.0.0.1:47640/…".into()),
        ..Default::default()
    });
}

pub fn screen_state(name: &str) -> Option<State> {
    let settings = crate::settings::load();
    let mut s = match name {
        "home" | "splash" => {
            // (one frame: the page as it shows once it's in)
            let mut s = State::start(settings);
            s.hub.enter = hub::Ease::at_rest(1.0);
            s
        }
        // a start page section: hub-practice, hub-library, hub-progress…
        // (what krayumi.com would answer: a month's challenge, last time's featured)
        "hub-challenge" => {
            let mut s = screen_state("hub-community")?;
            s.account.linked = true;
            s.hub.community.tab = 3;
            s.hub.community.challenge = serde_json::from_value(serde_json::json!({
                "challenge": {"month": "2026-12", "title": "Rainy streets", "end": 1_798_761_600_000u64,
                    "brief": "Wet stone, neon, umbrellas. Draw a street you know, the way it looks after dark in the rain.",
                    "entries": 23},
                "last": {"month": "2026-11", "title": "Small kitchens",
                    "picks": [{"id": "a", "title": "Sunday", "by": "Mina"}, {"id": "b", "title": "Tea", "by": "Rin"},
                        {"id": "c", "title": "The stove", "by": "Sam"}]}
            }))
            .ok();
            s
        }
        // Live collaboration in a room, and before one (the account's rooms listed)
        "rooms" | "room-live" => {
            let mut s = State::demo();
            s.settings = settings;
            s.together.open = true;
            s.together.name = "Mina".into();
            s.together.rooms.list = Some(
                [
                    ("Our short film", vec!["Rin"]),
                    ("Sunday sketch club", vec![]),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (n, here))| crate::rooms::RoomItem {
                    id: i.to_string(),
                    name: n.into(),
                    code: format!("kr-{}", "abcdefghijklmnopqrstuvwxyz"),
                    here: here.into_iter().map(String::from).collect(),
                })
                .collect(),
            );
            if name == "room-live" {
                let key = |b: u8| krayumi_share::SecretKey::from_bytes(&[b; 32]).public();
                let member = |b: u8, n: &str| krayumi_share::Member {
                    id: key(b).to_string(),
                    name: n.into(),
                    addr: krayumi_share::EndpointAddr::new(key(b)),
                    badge: false,
                };
                let (room, me, rin) = (
                    member(1, "Our short film"),
                    member(2, "Mina"),
                    member(3, "Rin"),
                );
                s.together.room = Some("kr-abcdefghijklmnopqrstuvwxyz".into());
                s.together.keeper = Some(room.id.clone());
                s.together.synced = true;
                s.together.info = Some(engine::together::net::Info {
                    invite: "pp1-x".into(),
                    code: krayumi_share::Code::Long,
                    me: me.clone(),
                    members: vec![room, me, rin],
                    host: false,
                });
            }
            s
        }
        n if n.starts_with("hub-") => {
            let page = hub::Page::from_key(&n[4..])?;
            let mut s = State::start(settings);
            s.hub.page = page;
            s.hub.enter = hub::Ease::at_rest(1.0);
            s
        }
        // the timeline and the brush bar moved by hand (12-21): the timeline smaller, snapped
        // to the top right; the bar snapped against the right edge
        "animate-moved" => {
            let mut s = State::demo();
            s.settings = settings;
            s.settings.interface = crate::settings::CORNERS.into();
            s.workspace = crate::state::Workspace::Animate;
            let l = &mut s.settings.layout;
            l.strip_at = Some([700.0, 80.0, 700.0, 260.0]);
            l.strip_snap = [false, true, true, false];
            l.edge_at = Some([1370.0, 420.0]);
            l.edge_snap = [false, false, true, false];
            l.edge_slider = Some(90.0);
            // (each workspace keeps its own: Animate's too)
            let moved = s.settings.layout;
            for w in &mut s.settings.workspaces {
                w.layout = moved;
            }
            s
        }
        // a drill's round scored, with Show me where: drill-two-point-boxes…
        n if n.starts_with("drill-") => {
            let mut s = State::demo();
            s.settings = settings;
            s.sheet.demo = false;
            (s.frame, s.onion) = (0, false);
            (s.view.doc_w, s.view.doc_h) = (engine::drills::W, engine::drills::H);
            s.workspace = crate::state::Workspace::Draw;
            s.actions.push(crate::state::Action::Other(format!(
                "{}{}",
                engine::drills::SAMPLE,
                &n[6..]
            )));
            s
        }
        // a game's moments: game-lobby, game-battle-vote, game-spy-over…
        n if n.starts_with("game-") => {
            let mut s = State::demo();
            s.settings = settings;
            s.workspace = crate::state::Workspace::Draw;
            // (…+layers, +colour: with that card open over it)
            let (what, card) = n[5..].split_once('+').unwrap_or((&n[5..], ""));
            games_ui::pretend(&mut s, what);
            match card {
                "layers" => corner_cards::show(corner_cards::Card::Layers),
                "colour" => corner_cards::show(corner_cards::Card::Colour),
                _ => {}
            }
            s
        }
        // the light sources' card, and the colour page of its rainbow circle
        "light-sources" | "any-colour" => {
            let mut s = State::demo();
            s.settings = settings;
            engine::light_guide::open(&mut s);
            if name == "any-colour" {
                corner_cards::pick_for("lights/colour/any");
            }
            s
        }
        // the corner cards
        "card-tools" | "card-brushes" | "card-colour" | "card-layers" => {
            let mut s = State::demo();
            s.settings = settings;
            s.settings.interface = crate::settings::CORNERS.into();
            corner_cards::show(match name {
                "card-tools" => corner_cards::Card::Tools,
                "card-brushes" => corner_cards::Card::Brushes,
                "card-colour" => corner_cards::Card::Colour,
                _ => corner_cards::Card::Layers,
            });
            s
        }
        // a sketchbook with sketches far apart (made on the engine in `render_png`)
        "sketchbook" | "sketchbook-frame" => {
            let mut s = State::demo();
            s.settings = settings;
            s.workspace = crate::state::Workspace::Draw;
            s.sketch.on = true;
            s.sketch.framing = name == "sketchbook-frame";
            s
        }
        "new"
        | "settings"
        | "about"
        | "licences"
        | "settings-pen"
        | "settings-brushes"
        | "update"
        | "pdf"
        | "floating"
        | "adjust"
        | "adjust-balance"
        | "palettes"
        | "colour-flow"
        | "guides"
        | "guides-settings"
        | "text"
        | "film"
        | "lipsync"
        | "beats"
        | "coach"
        | "redraw"
        | "line-weight"
        | "library"
        | "replay"
        | "games"
        | "palette"
        | "motion"
        | "gradient"
        | "fill-gradient"
        | "adjust-map"
        | "springs"
        | "retime"
        | "sound-mixer"
        | "video-ref"
        | "video-ref-turned"
        | "clips"
        | "walk-cycle"
        | "boil"
        | "perform"
        | "fill-check"
        | "colour-script"
        | "light"
        | "track-point"
        | "pencil-test"
        | "record-sound"
        | "particles"
        | "webtoon"
        | "print"
        | "transitions"
        | "cut-settings"
        | "timesheets"
        | "storyboard"
        | "batch-export"
        | "greyscale"
        | "project-greyscale"
        | "normal-map"
        | "pose-sliders"
        | "reuse"
        | "breakdown"
        | "bend"
        | "parents"
        | "camera-shake"
        | "shot-board"
        | "pose-test"
        | "fast-playback"
        | "colour-labels"
        | "animate-title"
        | "frame-rate"
        | "burn-in"
        | "hand-off"
        | "confirm-close"
        | "delete-frame"
        | "delete-brush"
        | "break"
        | "stroke"
        | "refine"
        | "timelapse"
        | "pen-test"
        | "badges"
        | "profile"
        | "profile-signed"
        | "new-view"
        | "gamut-use"
        | "find-references"
        | "find-references-empty" => {
            let mut s = State::demo();
            s.settings = settings;
            s
        }
        n if n.starts_with("brushes") => {
            // the Draw workspace's Brushes tab: a category, a search, Favourites
            let mut s = State::demo();
            s.settings = settings;
            s.workspace = crate::state::Workspace::Draw;
            let p = &mut s.panel.picker;
            match n {
                "brushes-paint" => p.category = "paint".into(),
                "brushes-search" => p.query = "ink".into(),
                "brushes-favourites" => {
                    p.category = "favourites".into();
                    s.settings.favourite_brushes = [
                        "deevad-2b-pencil",
                        "pencilpilot-clean-up-pen",
                        "aotz-040-marker",
                        "deevad-airbrush",
                        "pencilpilot-hair-strands",
                        "aotz-011-oilbrush",
                    ]
                    .map(String::from)
                    .into();
                }
                "brushes" => {}
                _ => return None,
            }
            s
        }
        _ => return None,
    };
    s.home.wait();
    match name {
        "new" => {
            s.dialogs.new_project.show(&s.settings);
            s.dialogs.new_project.custom = true;
        }
        "settings" => s.dialogs.settings.open = true,
        "settings-pen" | "settings-brushes" => {
            s.dialogs.settings.open = true;
            s.dialogs.settings.section = if name == "settings-pen" { 1 } else { 2 };
        }
        "about" => s.dialogs.about.open = true,
        // the Normal map window over a normal-map layer made from the picture (S14-T13)
        "normal-map" => {
            use crate::shell::engine::normal_map as nm;
            for a in [nm::NEW, nm::FROM_SHAPE, nm::OPEN] {
                s.actions.push(crate::state::Action::Other(a.into()));
            }
            s.normals.light = [0.8, 0.2, 0.25];
        }
        // a greyscale project (S14-T19): the Colour tab's value strip and the badge; and its
        // Project settings
        "greyscale" | "project-greyscale" => {
            s.grey.on = true;
            s.colour = crate::shell::engine::greyscale::grey(s.colour);
            s.workspace = crate::state::Workspace::Draw;
            s.tool = crate::state::Tool::Brush;
            // (Draw's Colour tab, whatever the workspaces remember)
            s.panel_tab[crate::state::Workspace::Draw.index()] = 1;
            for w in s.settings.workspaces.iter_mut() {
                w.tab = 1;
            }
            if name == "project-greyscale" {
                crate::shell::dialogs::open_project_settings(&mut s);
            }
        }
        // two palettes, the second shown; the Colour workspace's fill settings
        "palettes" | "colour-flow" => {
            crate::shell::palettes::show(&mut s);
            crate::shell::palettes::apply(&mut s, "Palette: new Hero");
            for c in [
                [0.95, 0.8, 0.7, 1.0],
                [0.8, 0.6, 0.5, 1.0],
                [0.2, 0.15, 0.1, 1.0],
            ] {
                s.colour = c;
                crate::shell::palettes::apply(&mut s, "Palette: add");
            }
            if name == "colour-flow" {
                s.workspace = crate::state::Workspace::Colour;
                s.tool = crate::state::Tool::Fill;
                s.actions
                    .push(crate::state::Action::Other("Fill settings".into()));
            }
        }
        // the Film dialog; the Lip-sync dialog (on the demo's line of dialogue)
        "film" => {
            s.film = Some(crate::shell::engine::film::FilmUi {
                kind: 1,
                format: 0,
                seconds: 15.0,
                speed: 2.0,
                half: false,
                pictures: 128,
                strokes: 42,
                drawn_seconds: 95.0,
                progress: Some((40, 120)),
                note: String::new(),
            });
        }
        "redraw" => {
            use crate::shell::engine::redraw::{Fate, RedrawUi};
            let (w, h) = (s.view.doc_w, s.view.doc_h);
            s.redraw = Some(RedrawUi {
                factor: 2,
                sizes: [2u32, 3, 4]
                    .iter()
                    .map(|k| {
                        (*k, {
                            let most = engine::canvas_size::most();
                            (w * k <= most && h * k <= most).then_some((w * k, h * k))
                        })
                    })
                    .collect(),
                layers: vec![
                    ("Clean".into(), Fate::Redrawn),
                    ("Colour".into(), Fate::Partly(2)),
                    (
                        "Photo".into(),
                        Fate::Stretched(
                            "no strokes kept (imported, or painted before strokes were kept)",
                        ),
                    ),
                    ("Title".into(), Fate::Itself),
                ],
                preview: None,
            });
        }
        "beats" => {
            s.beats = Some(crate::shell::engine::beats::BeatsUi::demo());
        }
        "library" => {
            s.workspace = crate::state::Workspace::Animate;
            let li = s
                .sheet
                .tracks
                .iter()
                .position(|t| t.kind == 'C')
                .unwrap_or(0);
            let layer = s.sheet.tracks.get(li).map_or(0, |t| t.layer);
            let ds: Vec<u32> = s
                .sheet
                .tracks
                .iter()
                .flat_map(|t| t.cels.iter().map(|c| c.drawing))
                .filter(|d| *d != 0)
                .collect();
            s.library = vec![
                crate::shell::engine::library::LibSet {
                    name: "Hands".into(),
                    layer,
                    items: ds
                        .iter()
                        .take(4)
                        .enumerate()
                        .map(|(i, d)| ((i + 1).to_string(), *d))
                        .collect(),
                },
                crate::shell::engine::library::LibSet {
                    name: "Blink".into(),
                    layer,
                    items: ds
                        .iter()
                        .skip(4)
                        .take(3)
                        .enumerate()
                        .map(|(i, d)| ((i + 1).to_string(), *d))
                        .collect(),
                },
            ];
            s.library_ui.open = true;
            s.library_ui.set = Some(0);
        }
        "line-weight" => {
            s.workspace = crate::state::Workspace::Draw;
            s.line_weight = Some(crate::shell::engine::line_weight::WeightUi {
                layer: "Inks".into(),
                lines: 42,
                opts: crate::shell::engine::line_weight::Opts {
                    shadow: true,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        "replay" => {
            s.workspace = crate::state::Workspace::Draw;
            s.replay = Some(crate::shell::engine::replay::ReplayUi {
                title: "Fox in the snow".into(),
                creator: "Ana".into(),
                total: 342,
                at: 128,
                target: 128,
                layers: vec!["Sketch".into(), "Lines".into(), "Colour".into()],
                info: Some(crate::shell::engine::replay::StrokeInfo {
                    n: 128,
                    brush: "Inking pen".into(),
                    px: 6.5,
                    opacity: 1.0,
                    colour: "#24323f".into(),
                    layer: "Lines".into(),
                    speed: 412.0,
                    secs: 0.6,
                    eraser: false,
                }),
                ..Default::default()
            });
        }
        "games" => {
            s.game_export.open = true;
            s.game_export.scale = 2;
            s.game_export.target = 4;
        }
        // the motion keys card on a layer with an own curve and a bent path (S23-T01)
        "motion" => {
            s.workspace = crate::state::Workspace::Animate;
            let layer = s.sheet.tracks.first().map_or(1, |t| t.layer);
            let mut a = ppstudio::MotionKey::plain(0, 1.0, (0.0, 120.0), 1.0, 0.0, "curve");
            a.curve = Some([0.7, 0.0, 0.9, 0.6]);
            a.path_out = Some([120.0, -200.0]);
            let mut b = ppstudio::MotionKey::plain(16, 1.0, (500.0, 120.0), 1.0, 0.0, "inout");
            b.path_in = Some([-120.0, -200.0]);
            s.motion.insert(layer, vec![a, b]);
            s.motion_ui = Some(layer);
            s.frame = 6;
            // (KRAYUMI_SHOT_TAB=0: the keys tab)
            s.motion_tab = std::env::var("KRAYUMI_SHOT_TAB")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
        }
        // the Timesheets window over the demo cut (S23-T09)
        "timesheets" => {
            s.workspace = crate::state::Workspace::Animate;
            s.timesheet.open = true;
        }
        // the Sound mixer: music ducked under the demo's line, faded out (S23-T16)
        // colour labels on the demo's layers, the card up, the rows filtered (S23-T31)
        "colour-labels" => {
            s.workspace = crate::state::Workspace::Animate;
            for i in 0..s.sheet.tracks.len() {
                s.labels.insert(track_ref(i), [1, 6, 3, 1, 4][i % 5]);
            }
            s.label_names = vec!["Character".into(), String::new(), "Effects".into()];
            s.labels_ui = true;
            if std::env::var_os("KRAYUMI_SHOT_FILTER").is_some() {
                s.label_show = 1;
            }
        }
        // the Animate title card on a text layer (S23-T18)
        "animate-title" => {
            use crate::shell::engine::titles::{TitleAnim, TitleCard};
            s.workspace = crate::state::Workspace::Animate;
            let mut a = TitleAnim::new(track_ref(0), (1, 1));
            a.start = 4;
            s.title_card = Some(TitleCard {
                anim: a,
                had: false,
                text: "THE END".into(),
            });
        }
        // the small asks, as the design's windows (#1161)
        "confirm-close" => {
            s.tabs.names = vec![
                crate::shell::tabs_ui::TabName {
                    name: "Chapter 1".into(),
                    unsaved: true,
                },
                crate::shell::tabs_ui::TabName {
                    name: "Sketches".into(),
                    unsaved: false,
                },
            ];
            s.tabs.confirm = Some(0);
        }
        "delete-frame" => s.strips.delete_ask = Some(1),
        "stroke" => {
            s.actions
                .push(crate::state::Action::Other("Select all".into()));
            s.dialogs.stroke.show();
            s.dialogs.stroke.kind = 1;
        }
        "pen-test" => s.pen_test = Some(crate::shell::pentest_ui::PenTest::new()),
        "badges" => s.xp.badges_open = true,
        "profile" => s.profile.open = true,
        "gamut-use" => {
            crate::shell::gamut_ui::picked(&mut s, "Triad");
            s.dialogs.gamut.show(None);
            s.dialogs.gamut.tab = 0;
        }
        "new-view" => {
            crate::shell::header::view_item(&mut s, crate::shell::views_ui::ITEM);
        }
        "profile-signed" => {
            use crate::shell::profile_ui as pu;
            s.profile.open = true;
            s.profile.profile = Some(pu::Profile {
                name: "Ember".into(),
                url: "https://krayumi.com/u/ember".into(),
                privacy: Some(Default::default()),
                level: Some(pu::Level {
                    level: 3,
                    total: 1140,
                    ..Default::default()
                }),
                title: Some("Brush Maker".into()),
                stats: Some(pu::Stats {
                    minutes: 840,
                    week: 95,
                    streak: 4,
                    best_streak: 9,
                    drills: 31,
                    ..Default::default()
                }),
                badges_in_all: 40,
                badges: Some(Vec::new()),
                ..Default::default()
            });
        }
        "refine" => {
            s.actions
                .push(crate::state::Action::Other("Select all".into()));
            s.dialogs.refine.show();
        }
        "timelapse" => s.player = Some(crate::shell::player_ui::PlayerUi::new(240)),
        "delete-brush" => s.panel.picker.confirm_delete = Some("pencilpilot-clean-up-pen".into()),
        "break" => {
            s.breaks.drawn = 3600.0;
            s.breaks.showing = true;
        }
        // the report after 24 → 30 fps keeping the timing (S23-T24)
        "frame-rate" => {
            s.workspace = crate::state::Workspace::Animate;
            s.rate_report = Some(crate::shell::engine::frames::rate::RateReport {
                from: 24,
                to: 30,
                doubled: 14,
                dropped: 0,
                lines: vec![
                    "Scene 1 · Cut 1 · Ink: 6 held longer".into(),
                    "Scene 1 · Cut 2 · Ink: 5 held longer".into(),
                    "Scene 2 · Cut 1 · Colour: 3 held longer".into(),
                ],
            });
        }
        // the Export window with review burn-in on (S23-T29)
        "burn-in" => {
            s.workspace = crate::state::Workspace::Animate;
            s.export.open = true;
            s.export.videos = Some(vec![
                krayumi_export::Format::Mp4,
                krayumi_export::Format::Prores,
                krayumi_export::Format::Webm,
            ]);
            s.export.burn.on = true;
            s.export.burn.watermark = "REVIEW".into();
        }
        // Find references (#643): with results (made-up thumbnails), or before a search
        "find-references" | "find-references-empty" => {
            s.workspace = crate::state::Workspace::Draw;
            s.ref_find.open = true;
            if name == "find-references" {
                s.ref_find.query = "vintage car".into();
                s.ref_find.results = (0..14u8)
                    .map(|k| {
                        let (w, h) = (if k % 3 == 0 { 120 } else { 160 }, 110u32);
                        let px: Vec<u8> = (0..w * h)
                            .flat_map(|i| {
                                let v = (i % w * 255 / w) as u8;
                                [v / 2 + k * 9, 90 + v / 3, 200 - v / 2, 255]
                            })
                            .collect();
                        crate::shell::engine::ref_find::Found {
                            id: format!("demo-{k}"),
                            tier: 1 + k % 4,
                            thumb: Some((w, h, std::sync::Arc::new(px))),
                            ..Default::default()
                        }
                    })
                    .collect();
            }
        }
        // the Hand off to an editor window on a saved project (S23-T23)
        "hand-off" => {
            s.workspace = crate::state::Workspace::Animate;
            s.project.path = Some(std::path::PathBuf::from("/films/Morning.ppstudio"));
            s.project.unsaved = false;
            s.handoff.open = true;
        }
        // the Camera shake card with an impact laid on the open cut, a key picked (S23-T25)
        "camera-shake" => {
            use crate::shell::engine::shake::{self, ShakeUi};
            s.workspace = crate::state::Workspace::Animate;
            let mut ui = ShakeUi::new((s.cuts.scene, s.cuts.cut), 2);
            ui.len = 10;
            let keys = shake::laid(&s, &ui);
            let (si, ci) = ui.cut;
            s.cuts.edit()[si].cuts[ci].shake = keys;
            ui.key = Some(3);
            s.frame = 4;
            s.shake = Some(ui);
        }
        // the Shot board: three scenes of cuts at every status, one picked (S23-T20)
        "shot-board" => {
            use crate::shell::engine::frames::cuts::CutData;
            s.workspace = crate::state::Workspace::Animate;
            let names = [
                "Wake up", "Stretch", "Window", "Coffee", "Door", "Street", "Bus",
            ];
            let scenes = s.cuts.edit();
            for (si, sc) in scenes.iter_mut().enumerate() {
                while sc.cuts.len() < 7 {
                    let n = sc.cuts.len();
                    sc.cuts.push(CutData {
                        id: n as u32 + 1,
                        name: names[n].into(),
                        ..Default::default()
                    });
                }
                for (ci, c) in sc.cuts.iter_mut().enumerate() {
                    let st = (6 - (ci + si * 2).min(6)) % 6;
                    c.status = (st > 0).then(|| ppstudio::SHOT_STATUSES[st].to_string());
                }
                sc.cuts[1].shot_note = "Hold the stretch two frames longer".into();
                sc.cuts[2].assignee = "Sam".into();
            }
            s.shots.open = true;
            s.shots.picked = Some((0, 1));
        }
        // playing a keys-only pose test at half quality: the badges (S23-T26, S23-T27)
        "pose-test" | "fast-playback" => {
            s.workspace = crate::state::Workspace::Animate;
            s.playing = true;
            s.strips.play_poses = if name == "pose-test" { 2 } else { 0 };
            s.strips.play_quality = if name == "fast-playback" { 1 } else { 0 };
            if name == "fast-playback" {
                s.cuts.fast = Some(crate::shell::engine::frames::fast::FastShow {
                    pic: None,
                    quality: 1,
                    ready: 18,
                    total: 24,
                });
            }
        }
        // the Pencil test window: the sample camera, a drawing shot, the next one under the
        // onion skin (S23-T22)
        "pencil-test" => {
            use crate::shell::engine::{pencil_test, video_ref};
            s.workspace = crate::state::Workspace::Animate;
            let pic = |k| video_ref::decode(&pencil_test::sample_shot(k));
            if let (Some((w, h, now)), Some((lw, lh, last))) = (pic(3), pic(2)) {
                let last: Vec<u8> = last
                    .chunks(3)
                    .flat_map(|p| [p[0], p[1], p[2], 255])
                    .collect();
                let live =
                    pencil_test::live_view((w, h, &now), Some((lw, lh, &last)), pencil_test::ONION);
                s.pencil = Some(pencil_test::PencilUi {
                    source: "/dev/video0".into(),
                    devices: vec!["/dev/video0".into()],
                    shots: 3,
                    live: Some((w, h, std::sync::Arc::new(live))),
                    note: "Shot 3 (frame 5).".into(),
                    ..Default::default()
                });
            }
        }
        // the Record sound card, listening (S19-T10)
        "record-sound" => {
            s.workspace = crate::state::Workspace::Animate;
            s.actions.push(crate::state::Action::Other(
                crate::shell::engine::recording::OPEN.into(),
            ));
        }
        // the Particles window, snow playing in its preview (S19-T09)
        "particles" => {
            s.workspace = crate::state::Workspace::Animate;
            for a in [
                crate::shell::engine::particles::OPEN,
                "Particles: preset snow",
            ] {
                s.actions.push(crate::state::Action::Other(a.into()));
            }
        }
        // the Webtoon strips card on the sample project (S19-T17)
        "webtoon" => {
            s.workspace = crate::state::Workspace::Draw;
            s.actions.push(crate::state::Action::Other(
                crate::shell::engine::webtoon::OPEN.into(),
            ));
        }
        "print" => {
            s.workspace = crate::state::Workspace::Draw;
            s.actions.push(crate::state::Action::Other(
                crate::shell::engine::print::OPEN.into(),
            ));
        }
        // the Track a point card on the sample video (S23-T33)
        "track-point" => {
            use crate::shell::engine::{track, video_ref};
            s.workspace = crate::state::Workspace::Animate;
            s.video_ref = Some(video_ref::VideoRef::new(video_ref::SAMPLE));
            s.frame = 0;
            let target = s.sheet.tracks.first().map(|t| t.layer);
            // (the dancer's head, where the sample video sits on the canvas)
            let [x0, y0, fw, _] = video_ref::fitted(256, 144, s.view.doc_w, s.view.doc_h);
            let k = fw / 256.0;
            let head = |f: u32| {
                let t = f as f32 / 48.0 * std::f32::consts::TAU;
                (x0 + (128.0 + 40.0 * t.sin()) * k, y0 + 40.0 * k)
            };
            let path = (0..24u32).map(|f| (f, head(f))).collect();
            s.track = Some(track::TrackUi {
                from: 0,
                to: 23,
                point: Some(head(0)),
                target,
                path,
                note: "Followed over 24 frames.".into(),
                ..Default::default()
            });
        }
        // the Light and shadow card: the light keyed twice (S23-T32)
        "light" => {
            use crate::shell::engine::light::LightUi;
            s.workspace = crate::state::Workspace::Animate;
            let l = |i: usize| s.sheet.tracks.get(i).map_or(0, |t| t.layer);
            s.light = Some(LightUi {
                lines: l(0),
                colour: l(1),
                from: 0,
                to: 23,
                keys: vec![(0, 135.0), (23, 45.0)],
                ..Default::default()
            });
        }
        // the Colour script window: the demo's cuts (S23-T30)
        "colour-script" => {
            s.workspace = crate::state::Workspace::Animate;
            s.colour_script.open = true;
        }
        // the Check fills card: three mistakes found, one fixed (S23-T28)
        "fill-check" => {
            use crate::shell::engine::fill_check::{FillCheckUi, Found, Kind};
            use std::sync::Arc;
            s.workspace = crate::state::Workspace::Animate;
            let l = |i: usize| s.sheet.tracks.get(i).map_or(0, |t| t.layer);
            let (lines, colour) = (l(0), l(1));
            let found = |kind, frame, size, now, fix, fixed| Found {
                kind,
                frame,
                layer: colour,
                at: (120, 80),
                size,
                now,
                fix,
                pixels: Arc::new(Vec::new()),
                fixed,
            };
            s.fill_check = Some(FillCheckUi {
                lines,
                colour,
                from: 0,
                to: 23,
                found: vec![
                    found(Kind::Hole, 4, 412, None, Some([0xF2, 0xC9, 0xA0]), false),
                    found(Kind::Speck, 9, 3, None, None, true),
                    found(
                        Kind::WrongColour,
                        15,
                        2210,
                        Some([0xE0, 0x30, 0x30]),
                        Some([0x3D, 0x6B, 0xFF]),
                        false,
                    ),
                ],
                done: true,
                picked: Some(0),
                ..Default::default()
            });
        }
        // the Live performance window: a mouth on the voice, a head on the left stick
        "perform" => perform_screen(&mut s),
        // the Living lines card (Boil…)
        "boil" => {
            s.workspace = crate::state::Workspace::Animate;
            s.boil = Some(Default::default());
        }
        // the Walk cycle card: a measured stride and a slipping frame (S23-T19)
        "walk-cycle" => {
            use crate::shell::engine::walk::{self, FootCheck, WalkUi};
            s.workspace = crate::state::Workspace::Animate;
            let foot = |at: usize| -> Vec<f32> {
                (0..600)
                    .map(|x| if (at..at + 30).contains(&x) { 5.0 } else { 0.0 })
                    .collect()
            };
            let profiles: Vec<Vec<f32>> = (0..12).map(|k| foot(300 - 6 * (k % 6))).collect();
            s.walk = Some(WalkUi {
                layer: s.sheet.tracks.first().map_or(0, |t| t.layer),
                from: 0,
                to: 11,
                stride: -72.0,
                bg: s.sheet.tracks.get(3).map(|t| t.layer),
                len: 48,
                profiles,
                ground: 1000,
                peek: 1,
                check: Some(FootCheck {
                    slips: vec![(4, 3.0)],
                    planted: 10,
                }),
                ..Default::default()
            });
            let _ = walk::SLIP;
        }
        // the Animated clips card: a flame clip placed, out of step (S23-T17)
        "clips" => {
            use crate::shell::engine::clips::{AnimClip, ClipUse, ClipsCard, Mode};
            s.workspace = crate::state::Workspace::Animate;
            let (l0, l1) = (
                s.sheet.tracks.first().map_or(0, |t| t.layer),
                s.sheet.tracks.get(1).map_or(0, |t| t.layer),
            );
            s.anim_clips = vec![AnimClip {
                id: 1,
                name: "Fire".into(),
                layer: l0,
                from: 0,
                to: 5,
                cut: crate::shell::engine::clips::open_cut(&s),
            }];
            s.clip_uses = vec![ClipUse {
                clip: 1,
                layer: l1,
                start: 0,
                len: 24,
                offset: 2,
                speed: 1.0,
                mode: Mode::Loop,
                cut: crate::shell::engine::clips::open_cut(&s),
            }];
            s.clips_card = Some(ClipsCard {
                pick: Some(1),
                name: String::new(),
            });
        }
        "video-ref" | "video-ref-turned" => {
            use crate::shell::engine::video_ref::{self, Tint, VideoCard, VideoRef};
            s.workspace = crate::state::Workspace::Animate;
            let mut v = VideoRef::new(video_ref::SAMPLE);
            v.opacity = 0.6;
            v.tint = Tint::Blue;
            v.offset = 2;
            s.video_ref = Some(v);
            s.video_card = Some(VideoCard { offset: "3".into() });
            // (turned and flipped: the video turns and flips with the canvas)
            if name == "video-ref-turned" {
                s.video_card = None;
                s.view.angle = 0.35;
                s.view.flip = true;
            }
        }
        "sound-mixer" => {
            use crate::shell::engine::sound::mixer;
            s.workspace = crate::state::Workspace::Animate;
            mixer::add_sample(&mut s);
            for a in [
                "0 duck 1 0.3",
                "0 fade-out 12",
                "0 fade-in 6",
                "1 level 1.3",
            ] {
                mixer::change(&mut s, a);
            }
            s.frame = 14;
            s.sound_mixer = Some(mixer::MixerUi {
                meter: 0.42,
                hold: 0.6,
                ..mixer::MixerUi::new()
            });
        }
        // the Re-time card on frames 1–12 of the first layer, to 16 (S23-T14)
        "retime" => {
            s.workspace = crate::state::Workspace::Animate;
            s.active_layer = 0;
            s.strips.range = Some((
                0,
                crate::shell::engine::frames::FrameRange { from: 0, to: 11 },
            ));
            crate::shell::engine::frames::retime::open(&mut s);
            if let Some(r) = &mut s.retime {
                r.len = "16".into();
                r.keep_keys = true;
            }
        }
        // the Storyboard window over the demo scene, notes and a camera move (S23-T10)
        "storyboard" => {
            s.workspace = crate::state::Workspace::Animate;
            let sc = &mut s.cuts.edit()[0];
            sc.cuts[0]
                .action
                .insert(0, "She looks up at the sky".into());
            sc.cuts[0].camera_move = Some("pan-right".into());
            sc.cuts[1].action.insert(0, "A balloon drifts by".into());
            sc.cuts[1].dialogue.insert(0, "What's that?".into());
            sc.cuts[1].action.insert(20, "it pops".into());
            sc.cuts[1].camera_move = Some("zoom-in".into());
            s.storyboard.open = true;
        }
        // the Batch export window with a queue part done (S23-T11)
        "batch-export" => {
            use crate::shell::engine::batch::{Format, Item, ItemState};
            s.workspace = crate::state::Workspace::Animate;
            let mk = |name: &str, f: Format, st: ItemState| {
                let mut i = Item::new(
                    std::path::PathBuf::from(format!("/films/{name}.ppstudio")),
                    None,
                );
                i.format = f;
                i.state = st;
                i
            };
            s.batch.items = vec![
                mk(
                    "Ep1 shot 01",
                    Format::Mp4,
                    ItemState::Done("/films/Ep1 shot 01.mp4".into()),
                ),
                mk("Ep1 shot 02", Format::Mp4, ItemState::Running(31, 72)),
                mk("Ep1 shot 03", Format::Prores, ItemState::Waiting),
                mk(
                    "Ep1 shot 04",
                    Format::Gif,
                    ItemState::Failed("couldn't open it: damaged project".into()),
                ),
            ];
            s.batch.running = true;
            s.batch.open = true;
        }
        // the Bones card's Springs tab: a head and a springy ponytail (S23-T03)
        // the Cut window with a dissolve of 12 frames into the next cut (S23-T13)
        "cut-settings" => {
            s.workspace = crate::state::Workspace::Animate;
            let sc = &mut s.cuts.edit()[0];
            sc.cuts[1].transition = Some("fade-black".into());
            sc.cuts[1].transition_len = Some(12);
            sc.cuts.push(crate::shell::engine::frames::cuts::CutData {
                id: 3,
                name: "Cut 3".into(),
                ..Default::default()
            });
            crate::shell::scenes_ui::open_cut_settings(&mut s);
        }
        // a transition on each end of the open cut, on the ruler's foot (S23-T13)
        "transitions" => {
            s.workspace = crate::state::Workspace::Animate;
            let sc = &mut s.cuts.edit()[0];
            sc.cuts[0].transition = Some("iris".into());
            sc.cuts[1].transition = Some("dissolve".into());
            sc.cuts[1].transition_len = Some(12);
            sc.cuts.push(crate::shell::engine::frames::cuts::CutData {
                id: 3,
                name: "Cut 3".into(),
                ..Default::default()
            });
        }
        "springs" => {
            use crate::shell::engine::bones::{Bone, BonesUi, PoseKey, Rig, Spring};
            s.workspace = crate::state::Workspace::Animate;
            if let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') {
                let layer = t.layer;
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                let neck = (w * 0.45, h * 0.8);
                let top = (w * 0.45, h * 0.35);
                let rig = Rig {
                    bones: vec![
                        Bone {
                            head: neck,
                            tail: top,
                            parent: None,
                        },
                        Bone {
                            head: top,
                            tail: (w * 0.6, h * 0.6),
                            parent: Some(0),
                        },
                    ],
                    rest: t.drawing_at(0).max(1),
                    keys: vec![
                        PoseKey {
                            frame: 0,
                            turns: vec![0.0, 0.0],
                            ease: "inout".into(),
                        },
                        PoseKey {
                            frame: 12,
                            turns: vec![0.5, 0.0],
                            ease: "inout".into(),
                        },
                    ],
                    step: 1,
                    springs: [(1usize, Spring::default())].into(),
                    ..Rig::default()
                };
                s.rigs.insert(layer, rig);
                s.bones_ui = BonesUi {
                    open: true,
                    layer,
                    mode: 3,
                    bone: 1,
                    ..BonesUi::default()
                };
                s.frame = 14;
            }
        }
        // the Bones card's Sliders tab: a face, a smile slider and a head-turn pad (S23-T04)
        "pose-sliders" => {
            use crate::shell::engine::bones::{
                Bone, BonesUi, PoseKey, PoseSlider, Rig, SliderKey, SliderPose,
            };
            s.workspace = crate::state::Workspace::Animate;
            if let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') {
                let layer = t.layer;
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                let p = |x: f32, y: f32| (w * x, h * y);
                let bone = |a: (f32, f32), b: (f32, f32), parent: Option<usize>| Bone {
                    head: a,
                    tail: b,
                    parent,
                };
                let key = |frame, at: [f32; 2]| SliderKey {
                    frame,
                    at,
                    ease: "inout".into(),
                };
                let rig = Rig {
                    bones: vec![
                        bone(p(0.45, 0.85), p(0.45, 0.6), None),
                        bone(p(0.45, 0.6), p(0.45, 0.5), Some(0)),
                        bone(p(0.45, 0.5), p(0.4, 0.52), Some(1)),
                        bone(p(0.45, 0.5), p(0.5, 0.52), Some(1)),
                        bone(p(0.45, 0.5), p(0.45, 0.3), Some(1)),
                    ],
                    rest: t.drawing_at(0).max(1),
                    keys: vec![
                        PoseKey {
                            frame: 0,
                            turns: vec![0.0; 5],
                            ease: "inout".into(),
                        },
                        PoseKey {
                            frame: 23,
                            turns: vec![0.15, 0.0, 0.0, 0.0, 0.0],
                            ease: "inout".into(),
                        },
                    ],
                    step: 1,
                    sliders: vec![
                        PoseSlider {
                            name: "Smile".into(),
                            pad: false,
                            poses: vec![SliderPose {
                                at: [1.0, 0.0],
                                turns: vec![0.0, 0.0, 0.4, -0.4, 0.0],
                            }],
                            keys: vec![key(0, [0.0, 0.0]), key(12, [1.0, 0.0])],
                            ..PoseSlider::default()
                        },
                        PoseSlider {
                            name: "Head turn".into(),
                            pad: true,
                            poses: vec![
                                SliderPose {
                                    at: [-1.0, 0.0],
                                    turns: vec![0.0, -0.35, 0.0, 0.0, 0.0],
                                },
                                SliderPose {
                                    at: [1.0, 0.0],
                                    turns: vec![0.0, 0.35, 0.0, 0.0, 0.0],
                                },
                                SliderPose {
                                    at: [0.0, -1.0],
                                    turns: vec![0.0, -0.2, 0.0, 0.0, 0.2],
                                },
                            ],
                            keys: vec![key(0, [-1.0, 0.0]), key(23, [1.0, -1.0])],
                            ..PoseSlider::default()
                        },
                    ],
                    ..Rig::default()
                };
                s.rigs.insert(layer, rig);
                s.bones_ui = BonesUi {
                    open: true,
                    layer,
                    mode: 4,
                    slider: 1,
                    ..BonesUi::default()
                };
                s.frame = 16;
            }
        }
        // the Bones card's Pose tab: an animation saved, put on another character (S23-T05)
        "reuse" => {
            use crate::shell::engine::bones::{self, Bone, BonesUi, Rig};
            s.workspace = crate::state::Workspace::Animate;
            if let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') {
                let layer = t.layer;
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                let p = |x: f32, y: f32| (w * x, h * y);
                let bone = |a: (f32, f32), b: (f32, f32), parent: Option<usize>| Bone {
                    head: a,
                    tail: b,
                    parent,
                };
                let names: Vec<String> = ["pelvis", "thigh L", "shin L", "thigh R", "shin R"]
                    .map(String::from)
                    .to_vec();
                let mut rig = Rig {
                    bones: vec![
                        bone(p(0.45, 0.35), p(0.45, 0.55), None),
                        bone(p(0.45, 0.55), p(0.42, 0.72), Some(0)),
                        bone(p(0.42, 0.72), p(0.42, 0.9), Some(1)),
                        bone(p(0.45, 0.55), p(0.48, 0.72), Some(0)),
                        bone(p(0.48, 0.72), p(0.48, 0.9), Some(3)),
                    ],
                    names: names.clone(),
                    rest: t.drawing_at(0).max(1),
                    step: 2,
                    ..Rig::default()
                };
                let walk = ppstudio::RigCycle {
                    name: "Walk".into(),
                    bones: rig
                        .bones
                        .iter()
                        .zip(&names)
                        .map(|(b, n)| ppstudio::RigBone {
                            head: [b.head.0 * 1.4, b.head.1 * 1.4],
                            tail: [b.tail.0 * 1.4, b.tail.1 * 1.4],
                            parent: b.parent.map(|p| p as u32),
                            spring: None,
                            name: n.clone(),
                        })
                        .collect(),
                    frames: (0..=16)
                        .map(|f| {
                            let a = (f as f32 / 16.0 * std::f32::consts::TAU).sin();
                            ppstudio::CycleFrame {
                                turns: vec![
                                    0.0,
                                    0.4 * a,
                                    0.4 * (-a).max(0.0),
                                    -0.4 * a,
                                    0.4 * a.max(0.0),
                                ],
                                shift: [f as f32 * 4.0, 0.0],
                            }
                        })
                        .collect(),
                };
                let map = bones::auto_map(&walk, &rig);
                bones::use_cycle(&mut rig, &walk, 0, 2, &map, true);
                s.cycles = vec![walk];
                s.rigs.insert(layer, rig);
                s.bones_ui = BonesUi {
                    open: true,
                    layer,
                    mode: 1,
                    cycle_times: 2,
                    ..BonesUi::default()
                };
                s.frame = 6;
            }
        }
        // the Bones card's Pose tab: a breakdown proposed between two keys (S23-T06)
        "breakdown" => {
            use crate::shell::engine::bones::{Bone, BonesUi, PoseKey, Rig, RootKey};
            s.workspace = crate::state::Workspace::Animate;
            if let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') {
                let layer = t.layer;
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                let p = |x: f32, y: f32| (w * x, h * y);
                let key = |frame, turns: Vec<f32>| PoseKey {
                    frame,
                    turns,
                    ease: "inout".into(),
                };
                let rig = Rig {
                    bones: vec![
                        Bone {
                            head: p(0.25, 0.75),
                            tail: p(0.25, 0.55),
                            parent: None,
                        },
                        Bone {
                            head: p(0.25, 0.55),
                            tail: p(0.25, 0.3),
                            parent: Some(0),
                        },
                    ],
                    rest: t.drawing_at(0).max(1),
                    keys: vec![key(0, vec![0.0, 0.0]), key(16, vec![0.0, 0.3])],
                    root: vec![
                        RootKey {
                            frame: 0,
                            at: (0.0, 0.0),
                        },
                        RootKey {
                            frame: 16,
                            at: (w * 0.45, 0.0),
                        },
                    ],
                    step: 2,
                    ..Rig::default()
                };
                s.rigs.insert(layer, rig);
                s.bones_ui = BonesUi {
                    open: true,
                    layer,
                    mode: 1,
                    bd_favour: Some(0.5),
                    bd_arc: 0.5,
                    bd_show: true,
                    bd_frame: 8,
                    ..BonesUi::default()
                };
                s.frame = 8;
            }
        }
        // the Bones card's Bend tab: a curve bending a rubber-hose arm (S23-T07)
        "bend" => {
            use crate::shell::engine::bones::{BonesUi, Rig};
            use crate::shell::engine::deform::{DeformKey, Deformer};
            s.workspace = crate::state::Workspace::Animate;
            if let Some(t) = s.sheet.tracks.iter().find(|t| t.kind == 'C') {
                let layer = t.layer;
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                let p = |x: f32, y: f32| [w * x, h * y];
                let rest = vec![p(0.2, 0.4), p(0.35, 0.4), p(0.5, 0.4)];
                let rig = Rig {
                    rest: t.drawing_at(0).max(1),
                    step: 1,
                    deformers: vec![Deformer {
                        kind: "curve".into(),
                        rest: rest.clone(),
                        cols: 0,
                        reach: 24.0,
                        keys: vec![
                            DeformKey {
                                frame: 0,
                                pts: rest,
                                ease: "inout".into(),
                            },
                            DeformKey {
                                frame: 12,
                                pts: vec![p(0.2, 0.4), p(0.36, 0.5), p(0.32, 0.75)],
                                ease: "inout".into(),
                            },
                        ],
                        ..Deformer::default()
                    }],
                    ..Rig::default()
                };
                s.rigs.insert(layer, rig);
                s.bones_ui = BonesUi {
                    open: true,
                    layer,
                    mode: 5,
                    ..BonesUi::default()
                };
                s.frame = 12;
            }
        }
        // the Motion card's Parent tab: a wheel carried by a car body (S23-T08)
        "parents" => {
            s.workspace = crate::state::Workspace::Animate;
            if s.sheet.tracks.len() >= 2 {
                let (wheel, body) = (track_ref(0), track_ref(1));
                let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
                s.motion.insert(
                    body,
                    vec![
                        ppstudio::MotionKey::plain(0, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"),
                        ppstudio::MotionKey::plain(23, 1.0, (w * 0.3, 0.0), 1.0, 0.0, "linear"),
                    ],
                );
                s.motion.insert(
                    wheel,
                    vec![
                        ppstudio::MotionKey::plain(0, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"),
                        ppstudio::MotionKey::plain(23, 1.0, (0.0, 0.0), 1.0, -720.0, "linear"),
                    ],
                );
                s.parents.insert(wheel, body);
                s.pivots.insert(wheel, (w * 0.3, h * 0.6));
                s.motion_ui = Some(wheel);
                s.motion_tab = 2;
                s.frame = 10;
            }
        }
        "coach" => {
            s.workspace = crate::state::Workspace::Animate;
            s.coach = crate::shell::engine::coach::CoachUi::demo(
                s.view.doc_w as f32,
                s.view.doc_h as f32,
            );
        }
        "lipsync" => {
            let layer = s.sheet.tracks.first().map_or(1, |t| t.layer);
            s.lipsync = Some(crate::shell::engine::lipsync::LipSyncUi {
                clip: 0,
                layer,
                dialog: "Where did you put the fox?".into(),
                english: true,
                step: 2,
                lead: 0,
                to_end: false,
                progress: None,
                error: String::new(),
                rhubarb: true,
            });
        }
        // the Text settings
        "text" => {
            s.workspace = crate::state::Workspace::Draw;
            // (the tool the Draw workspace comes back to)
            s.tools
                .remember(crate::state::Workspace::Draw, crate::state::Tool::Text);
            s.actions
                .push(crate::state::Action::Other("Text settings".into()));
        }
        // radial symmetry of 8 about a moved centre, a 2-point perspective, thirds
        "guides" | "guides-settings" => {
            let g = &mut s.tooling.guides;
            g.symmetry.mode = "radial".into();
            g.symmetry.n = 8.0;
            g.symmetry.c = [700.0, 400.0];
            g.symmetry.mirror = true;
            g.symmetry.angle = 15.0;
            g.composition.preset = "thirds".into();
            g.grid.on = true;
            g.grid.unit = "mm".into();
            g.grid.size = 118.11;
            g.grid.colour = Some("#e8492f".into());
            g.grid.opacity = 0.5;
            s.tooling.guides_for = (1920, 1080);
            // (`guides-settings`: their settings open over it)
            if name == "guides-settings" {
                s.actions
                    .push(crate::state::Action::Other("Guides settings".into()));
            }
        }
        // the Adjust panel, on Curves
        "palette" => {
            // (one frame: Quick find as it shows once it's down, its list grown)
            s.settings.reduce_motion = true;
            crate::shell::palette::toggle(&mut s);
            s.command_palette.query = "blur".into();
            s.settings.palette_used.insert(
                "filter:gaussian".into(),
                crate::shell::palette::now() - 300_000,
            );
        }
        "gradient" => {
            s.tool = crate::state::Tool::Gradient;
            crate::shell::gradient_ui::open_tool(&mut s);
            s.tooling.gradient_ramp = Some(crate::shell::engine::gradients::preset(
                crate::shell::engine::gradients::PRESETS[1].1,
            ));
            s.dialogs.gradient.edit.sel = crate::shell::gradient_ui::Sel::Colour(1);
        }
        "fill-gradient" => {
            s.dialogs.fill.show_new([1.0, 0.0, 0.0]);
            s.dialogs.fill.set.kind = 1;
            s.dialogs.fill.set.shape = brush::gradient::Shape::Diamond;
            s.dialogs.fill.set.ramp = Some(crate::shell::engine::gradients::preset(
                crate::shell::engine::gradients::PRESETS[4].1,
            ));
        }
        "adjust-map" => {
            s.adjust = Some(crate::shell::engine::adjust::AdjustUi {
                kind: 3,
                map: Some(2),
                ..Default::default()
            });
        }
        "adjust" => {
            s.adjust = Some(crate::shell::engine::adjust::AdjustUi {
                kind: 1,
                curves: [
                    vec![(0.0, 0.0), (0.3, 0.2), (0.7, 0.85), (1.0, 1.0)],
                    vec![(0.0, 0.0), (1.0, 1.0)],
                    vec![(0.0, 0.0), (1.0, 1.0)],
                    vec![(0.0, 0.0), (1.0, 1.0)],
                ],
                ..Default::default()
            });
        }
        // Colour balance: the shadows warmed
        "adjust-balance" => {
            let mut a = crate::shell::engine::adjust::AdjustUi {
                kind: crate::shell::engine::adjust::BALANCE,
                balance_range: 0,
                ..Default::default()
            };
            a.balance[0] = [0.35, 0.0, -0.25];
            a.balance[2] = [-0.2, 0.0, 0.3];
            s.adjust = Some(a);
        }
        // a PDF's page picker: a 12-page A4 document, page 4
        "pdf" => {
            s.pdf = Some(crate::shell::engine::pdf_in::PdfUi {
                path: "zine.pdf".into(),
                name: "Zine".into(),
                sizes: vec![(595.0, 842.0); 12],
                page: 3,
                dpi: 2,
                busy: false,
            });
        }
        // the Layer and Colour tabs torn off: two cards over the canvas, Colour folded
        "floating" => {
            for (tab, x, y, folded) in [
                ("Layer", 380.0, 110.0, false),
                ("Colour", 720.0, 110.0, true),
            ] {
                s.settings
                    .floating_panels
                    .entry(format!("{:?}", s.workspace))
                    .or_default()
                    .push(crate::settings::FloatCard {
                        tab: tab.into(),
                        x,
                        y,
                        folded,
                    });
            }
        }
        // the start-up screen, its animation done
        "splash" => {
            s.splash = splash::Splash::shown_for(1.4);
            s.splash.check = splash::Check::Checking;
        }
        // the update's window, a new version offered (this release's own notes)
        "update" => {
            s.update.can_install = true;
            s.update.notes = true;
            s.update.now = crate::update::Stage::Offered(crate::update::Offer {
                version: "0.1.0-beta.6".into(),
                notes: include_str!("../../../../docs/releases/native-0.1.0-beta.6.md").into(),
                package: Some(crate::update::Package {
                    signature: String::new(),
                    url: String::new(),
                }),
            });
        }
        "licences" => {
            s.dialogs.about.open = true;
            s.dialogs.about.licences = true;
        }
        _ => {}
    }
    Some(s)
}

/// The shell drawn off-screen at `width` × `height` (logical) and `scale`, as PNG: for
/// screenshots and checks, with no window anywhere.
/// The pen's end near the tablet (S18-T14): its eraser end makes the tool the Eraser, the
/// tool it was kept in `flipped`; the drawing end puts that back (unless another tool was
/// picked meanwhile). Whether the tool changed.
pub fn pen_end(
    tool: &mut crate::state::Tool,
    flipped: &mut Option<crate::state::Tool>,
    eraser_end: bool,
) -> bool {
    use crate::state::Tool;
    match (eraser_end, *flipped) {
        (true, None) if *tool != Tool::Eraser => {
            *flipped = Some(*tool);
            *tool = Tool::Eraser;
            true
        }
        (false, Some(t)) => {
            *flipped = None;
            if *tool == Tool::Eraser {
                *tool = t;
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod pen_end_tests {
    use super::pen_end;
    use crate::state::Tool;

    #[test]
    fn turning_the_pen_over_erases_and_turning_it_back_draws() {
        let (mut tool, mut was) = (Tool::Brush, None);
        assert!(pen_end(&mut tool, &mut was, true));
        assert_eq!(tool, Tool::Eraser);
        // (the eraser end stays near: nothing more)
        assert!(!pen_end(&mut tool, &mut was, true));
        assert!(pen_end(&mut tool, &mut was, false));
        assert_eq!(tool, Tool::Brush);
        // the Eraser picked already: turning over changes nothing, and turning back neither
        let (mut tool, mut was) = (Tool::Eraser, None);
        assert!(!pen_end(&mut tool, &mut was, true));
        assert!(!pen_end(&mut tool, &mut was, false));
        assert_eq!(tool, Tool::Eraser);
        // another tool picked while turned over: kept
        let (mut tool, mut was) = (Tool::Smudge, None);
        pen_end(&mut tool, &mut was, true);
        tool = Tool::Fill;
        pen_end(&mut tool, &mut was, false);
        assert_eq!(tool, Tool::Fill);
    }
}

pub fn render_png(
    s: &mut State,
    width: u32,
    height: u32,
    scale: f32,
    out: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let gpu = Gpu::new()?;
    let mut r = Renderer2d::new(&gpu)?;
    let mut ui = Ui::new(scale);
    // (glass, as in the window)
    ui.frosted = !s.settings.reduce_transparency && !s.settings.high_contrast;
    let dark = dark_theme(&s.settings, None);
    krayumi_ui::theme::set_dark(dark);
    krayumi_ui::theme::set_high_contrast(s.settings.high_contrast);
    krayumi_ui::theme::set_scheme(crate::looks::scheme(&s.settings));
    ui.theme = krayumi_ui::theme::Theme::of(dark);
    ui.text.wait_for_fonts();
    let (w, h) = (width as f32, height as f32);
    let mut mark = 0;
    let mut canvas_rect = Rect::default();
    let mut e = engine::Engine::new(s.view.doc_w, s.view.doc_h);
    // (a sketchbook asked for: made new on the engine, its sketches drawn once the card's
    // size is known)
    let sketch = std::mem::take(&mut s.sketch);
    // the engine sets up the layers, drawings and thumbnails on its first tick
    e.tick(s, std::time::Instant::now());
    // (a normal map asked for: made on the engine, its window's pictures with it)
    let normals: Vec<crate::state::Action> = s
        .actions
        .iter()
        .filter(|a| {
            matches!(a, crate::state::Action::Other(n)
                if n.starts_with("Normal map") || n.starts_with("Record")
                    || n.starts_with("Particles")
                    || n.starts_with("Webtoon")
                    || n.starts_with("Print")
                    || n.starts_with(engine::drills::SAMPLE))
        })
        .cloned()
        .collect();
    if !normals.is_empty() {
        // (a shot never opens the microphone: a made-up voice)
        e.recorder = Some(krayumi_sound::record::Recorder::sample_voice());
        crate::shell::engine::perform::pretend(&mut e);
        s.actions.retain(|a| !normals.contains(a));
        for a in &normals {
            e.apply(s, a);
        }
        e.tick(s, std::time::Instant::now());
    }
    // (layers named by their place before they had ids, [`track_ref`]: S23-T08)
    if s.parents
        .keys()
        .chain(s.parents.values())
        .chain(s.labels.keys())
        .chain(s.title_card.iter().map(|c| &c.anim.layer))
        .any(|l| *l >= TRACK_REF)
    {
        let after: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
        let to = |l: u32| match (u32::MAX - l) as usize {
            i if l >= TRACK_REF && i < after.len() => after[i],
            _ => l,
        };
        s.parents = s.parents.iter().map(|(c, p)| (to(*c), to(*p))).collect();
        s.pivots = s.pivots.iter().map(|(l, p)| (to(*l), *p)).collect();
        s.motion = std::mem::take(&mut s.motion)
            .into_iter()
            .map(|(l, k)| (to(l), k))
            .collect();
        s.motion_ui = s.motion_ui.map(to);
        s.labels = s.labels.iter().map(|(l, n)| (to(*l), *n)).collect();
        if let Some(c) = s.title_card.as_mut() {
            c.anim.layer = to(c.anim.layer);
        }
        e.tick(s, std::time::Instant::now());
    }
    // (the motion card's screenshot: its keys moved to the first layer once the layers have
    // their ids, and the path's anchor worked out)
    if let Some(l) = s.motion_ui
        && let Some(first) = s.sheet.tracks.first().map(|t| t.layer)
        && first != l
    {
        if let Some(keys) = s.motion.remove(&l) {
            s.motion.insert(first, keys);
        }
        s.motion_ui = Some(first);
        e.tick(s, std::time::Instant::now());
    }
    if sketch.on {
        engine::sketch::start_new(&mut e, s);
        e.tick(s, std::time::Instant::now());
    }
    // (a picture of a screen asks nothing: no recovery offered over it)
    if !s.home.shown {
        s.project.asking = None;
    }
    ui.pass(&mut r, w, h, |f| {
        (mark, canvas_rect) = build(f, s, w, h);
    });
    // (the gallery's folder read: a screenshot shows it)
    gallery::wait(s);
    // (a screenshot further down a scrolling window: `KRAYUMI_SHOT_SCROLL`, px)
    if let Some(dy) = std::env::var("KRAYUMI_SHOT_SCROLL")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        ui.pointer_moved(w / 2.0, h / 2.0);
        ui.scrolled(dy);
        for _ in 0..30 {
            ui.pass(&mut r, w, h, |f| {
                (mark, canvas_rect) = build(f, s, w, h);
            });
        }
    }
    // settled: what every piece shows after the first pass's changes (and the brushes'
    // pictures, drawn off the thread, once they're in)
    let t0 = std::time::Instant::now();
    loop {
        ui.pass(&mut r, w, h, |f| {
            (mark, canvas_rect) = build(f, s, w, h);
        });
        if !engine::brushes::preview::pending() || t0.elapsed().as_secs() > 60 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    ui.pass(&mut r, w, h, |f| {
        (mark, canvas_rect) = build(f, s, w, h);
    });
    let sketch_px = if sketch.on {
        let (cw, ch) = (
            canvas_rect.w.round().max(1.0) as u32,
            canvas_rect.h.round().max(1.0) as u32,
        );
        engine::sketch::demo_page(&mut e, s, cw, ch, sketch.framing);
        engine::sketch::redraw_next(&mut e);
        let px = engine::sketch::picture(&mut e, s, cw, ch).map(<[u8]>::to_vec);
        // (the bar and the frame as they are now)
        for _ in 0..2 {
            ui.pass(&mut r, w, h, |f| {
                (mark, canvas_rect) = build(f, s, w, h);
            });
        }
        px.map(|p| (cw, ch, p))
    } else {
        None
    };
    let quads = ui.shown().to_vec();
    let (fw, fh) = ((w * scale).round() as u32, (h * scale).round() as u32);
    let frame = FrameImage::offscreen(&gpu, fw, fh)?;
    // the document, as the engine shows it
    let mut canvas = match &sketch_px {
        Some((cw, ch, _)) => Canvas::new(&gpu, *cw, *ch)?,
        None => Canvas::new(&gpu, s.view.doc_w, s.view.doc_h)?,
    };
    canvas.set_p3(!e.space().is_srgb());
    match (&sketch_px, e.picture(s)) {
        (Some((_, _, px)), _) => canvas.upload_all(px),
        (None, Some((rgba, _))) => canvas.upload_all(rgba),
        (None, None) => canvas.upload_all(e.painter.rgba()),
    }
    let _ = (mark, canvas_rect);
    r.draw_layered(&gpu, &frame, ui.theme.paper, &quads, Some(&mut canvas))?;
    let px = gpu.read_back(&frame)?;
    let rgba: Vec<u8> = px
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    save_png(out, &rgba, fw, fh)
}

/// Straight RGBA8 as a PNG file.
/// Straight RGBA8 as PNG bytes (for the system's clipboard).
pub fn png_bytes(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // (quick: the clipboard's copy, not a file to keep)
        enc.set_compression(png::Compression::Fast);
        enc.write_header().ok()?.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn save_png(path: &str, rgba: &[u8], w: u32, h: u32) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// The shell in a window. With `quit_after`, it closes after that many seconds; with
/// `stats`, it saves how it ran there as JSON (startup to the first frame shown, frames
/// presented): for checks on a headless display.
///
/// Pen and mouse strokes that start on the canvas card paint (with a painting tool, and no
/// menu open); everything else works the interface. A frame is drawn only when the
/// interface or the drawing changed.
/// The pixels being moved, from the engine: where they are (`s.moving`), and their picture on
/// the GPU (made once a lift). Returns whether where they are changed.
fn sync_moving(
    gpu: &Gpu,
    e: &engine::Engine,
    s: &mut State,
    tex: &mut Option<(Canvas, u64)>,
) -> Result<bool, Box<dyn std::error::Error>> {
    let now = e.float.as_ref().map(|f| crate::shell::view::Moving {
        at: f.at,
        w: f.w,
        h: f.h,
        m: f.m,
        shape: f.shape,
    });
    let moved = now != s.moving;
    s.moving = now;
    match (&e.float, &*tex) {
        (Some(f), Some((_, lift))) if *lift == f.lift => {}
        (Some(f), _) => {
            let mut c = Canvas::new(gpu, f.w.max(1), f.h.max(1))?;
            c.set_p3(!e.space().is_srgb());
            c.upload_all(&f.rgba);
            *tex = Some((c, f.lift));
        }
        (None, Some(_)) => *tex = None,
        (None, None) => {}
    }
    Ok(moved)
}

/// The picture a dissolve holds while the whole scene plays, on the GPU (made again when
/// another is held; let go when none is).
fn sync_held(
    gpu: &Gpu,
    s: &State,
    p3: bool,
    tex: &mut Option<(Canvas, u64)>,
) -> Result<(), Box<dyn std::error::Error>> {
    // (a dissolve's held frame; else the second view's own frame)
    let own = views_ui::own_picture(s);
    let held = s
        .cuts
        .fx
        .as_ref()
        .and_then(|fx| fx.held.as_ref().map(|(h, _)| h))
        // (playing fast: the frame's picture, S23-T27)
        .or(s
            .cuts
            .fast
            .as_ref()
            .filter(|_| s.playing)
            .and_then(|x| x.pic.as_ref()))
        .or(own.as_ref());
    match held {
        Some(h) if tex.as_ref().is_some_and(|(_, k)| *k == h.key) => {}
        // (the same size: sent up into the one there, as playing fast does a frame)
        Some(h)
            if tex
                .as_ref()
                .is_some_and(|(c, _)| c.width == h.w && c.height == h.h) =>
        {
            if let Some((c, k)) = tex.as_mut() {
                c.upload_all(&h.rgba);
                *k = h.key;
            }
        }
        Some(h) => {
            let mut c = Canvas::new(gpu, h.w.max(1), h.h.max(1))?;
            c.set_p3(p3);
            c.upload_all(&h.rgba);
            *tex = Some((c, h.key));
        }
        None if !s.playing => *tex = None,
        None => {}
    }
    Ok(())
}

/// What the update's card (or About) asked, carried out.
fn carry_out_update(s: &mut State, u: &mut crate::update::Updater, ask: update_ui::UpdateAsk) {
    use crate::update::Stage;
    use update_ui::UpdateAsk::*;
    match ask {
        Check => {
            s.update.checked = Some("Looking…".into());
            u.early_on = s.settings.early_betas;
            u.check(&s.settings.skip_version, true);
        }
        Install => {
            let offer = match &s.update.now {
                Stage::Offered(o) => Some(o.clone()),
                Stage::Failed { offer, .. } => offer.clone(),
                _ => None,
            };
            if let Some(o) = offer {
                s.update.now = Stage::Downloading {
                    offer: o.clone(),
                    got: 0,
                    total: None,
                };
                u.install(o);
            }
        }
        Download => {
            // the website's page, in the browser (never in a check)
            if std::env::var_os("KRAYUMI_NO_SYSTEM_WINDOWS").is_none() {
                crate::shell::account_ui::open_in_browser(crate::update::DOWNLOAD_PAGE);
            }
            s.update.hidden = true;
        }
        Later => s.update.hidden = true,
        Skip => {
            if let Stage::Offered(o) = &s.update.now {
                s.settings.skip_version = o.version.clone();
            }
            s.update.now = Stage::None;
        }
        Restart => {
            s.update.restarting = true;
            // "Save first?" as quitting asks; the app closes (and the new one starts) once
            // it's answered
            s.actions
                .push(crate::state::Action::File(engine::files::RESTART.into()));
        }
    }
}

/// Carries out what the tabs asked for: a new tab (on the start page, with an engine
/// `fresh` makes), another tab shown, or one closed. The project leaving is kept in
/// A press on the canvas with a menu or pop-up open: it closes, and the press draws
/// (#1111). Liquify's options stay while you push the paint about.
fn menus_give_way(ui: &mut Ui, s: &State) {
    if !ui.overlay_open() {
        return;
    }
    let liquify = s.tool == crate::state::Tool::Liquify
        && ui.open_is(crate::shell::engine::tools::overlay::SETTINGS);
    if !liquify {
        ui.close_menu();
    }
}

/// `others` at its place; the one showing comes out of it. Returns the engine to use.
fn switch_tab(
    ask: tabs_ui::TabAsk,
    s: &mut State,
    e: engine::Engine,
    others: &mut Vec<Option<(State, engine::Engine)>>,
    serial: &mut u32,
    fresh: impl FnOnce() -> engine::Engine,
) -> engine::Engine {
    use tabs_ui::TabAsk;
    let at = s.tabs.at.min(others.len().saturating_sub(1));
    let shown = |i: usize, others: &Vec<Option<(State, engine::Engine)>>| {
        others.get(i).is_some_and(Option::is_some)
    };
    // (what's copied goes with you)
    let clip = e.tools.clip_copy();
    let (mut ne, place) = match ask {
        TabAsk::New if others.len() < tabs_ui::MAX_TABS => {
            *serial += 1;
            let mut ns = State::start(s.settings.clone());
            // (a range of its own: recovery files and history never mix two tabs')
            ns.doc_id = *serial << 16;
            tabs_ui::carry(s, &mut ns);
            let mut old = std::mem::replace(s, ns);
            // (the file to open is the new tab's, not this one's)
            old.tabs.open_after = None;
            old.tabs.drill_after = None;
            old.prompts.asked = None;
            old.prompts.asked_course = None;
            others[at] = Some((old, e));
            others.insert(at + 1, None);
            (fresh(), at + 1)
        }
        TabAsk::Show(i) if i != at && shown(i, others) => {
            let Some((mut ts, te)) = others[i].take() else {
                return e;
            };
            tabs_ui::carry(s, &mut ts);
            let old = std::mem::replace(s, ts);
            others[at] = Some((old, e));
            (te, i)
        }
        TabAsk::Close(i) if others.len() > 1 && i != at && shown(i, others) => {
            // another tab closed: this one stays
            others.remove(i);
            s.tabs.at = if i < at { at - 1 } else { at };
            return e;
        }
        TabAsk::Close(i) if others.len() > 1 && i == at => {
            // this one closed: the one before it (or the first) shows
            others.remove(at);
            let next = at.saturating_sub(1).min(others.len() - 1);
            // (a tab always holds its project while another shows)
            let Some((mut ts, te)) = others[next].take() else {
                return e;
            };
            tabs_ui::carry(s, &mut ts);
            *s = ts;
            drop(e);
            (te, next)
        }
        _ => return e,
    };
    s.tabs.at = place;
    s.tabs.note = None;
    ne.tools.set_clip(clip);
    ne
}

/// A copy of layer `lid` (what it shows now) goes to the project in tab `t`, as a new layer
/// there (made that canvas's size: kept where it is, the rest cut off or clear).
/// This project (a sketchbook's frame) put back into the sketchbook it came from, open in
/// another tab: its layers laid over the same place there, one undo step; that tab shown.
fn put_back_frame(
    e: &mut engine::Engine,
    s: &mut State,
    others: &mut [Option<(State, engine::Engine)>],
) -> bool {
    let Some(from) = s.sketch.from.clone() else {
        return false;
    };
    let target = others.iter().position(|o| {
        o.as_ref()
            .is_some_and(|(ts, te)| te.sketch.is_some() && ts.sketch.uid == from.uid)
    });
    let Some(t) = target else {
        s.project.note = format!("Open {} in a tab to put the frame back into it.", from.name);
        return false;
    };
    let (w, h) = (e.painter.width(), e.painter.height());
    // (each layer with the sketchbook layer it came from: its place in the frame's file)
    let layers: Vec<(String, Vec<u8>, Option<u32>)> = e
        .painter
        .layers()
        .iter()
        .map(|l| {
            let came_from = e
                .files
                .doc
                .layer_ids
                .get(&l.id)
                .and_then(|f| from.layers.get((*f as usize).checked_sub(1)?).copied());
            (l.props.name.clone(), e.painter.layer_rgba(l.id), came_from)
        })
        .collect();
    let Some(Some((ts, te))) = others.get_mut(t) else {
        return false;
    };
    let n = engine::sketch::put_back(te, ts, from.x0, from.y0, w, h, &layers);
    s.tabs.note = Some(if n > 0 {
        format!("Put back into {} ({n} layer(s))", from.name)
    } else {
        "Nothing changed: the sketchbook already shows it".into()
    });
    if n > 0 {
        s.tabs.ask = Some(tabs_ui::TabAsk::Show(t));
    }
    n > 0
}

fn send_layer(
    e: &mut engine::Engine,
    s: &mut State,
    others: &mut [Option<(State, engine::Engine)>],
    lid: u32,
    t: usize,
) -> bool {
    let Some(Some((ts, te))) = others.get_mut(t) else {
        return false;
    };
    let (w, h) = (e.painter.width(), e.painter.height());
    let rgba = e.painter.layer_rgba(lid);
    let name = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == lid)
        .map(|l| l.props.name.clone())
        .unwrap_or_default();
    let (tw, th) = (te.painter.width(), te.painter.height());
    let to = tab_title(ts);
    let ok = rgba.len() == (w * h * 4) as usize
        && engine::frames::take_layer(te, ts, &name, &tabs_ui::fit_to(&rgba, w, h, tw, th)) != 0;
    s.tabs.note = Some(if ok {
        format!("A copy of \u{201c}{name}\u{201d} went to {to}")
    } else {
        format!("Couldn’t copy that layer to {to}")
    });
    ok
}

/// The tabs' names for the strip: each project's name and whether it's saved.
fn tab_names(s: &mut State, others: &[Option<(State, engine::Engine)>]) {
    let names: Vec<tabs_ui::TabName> = others
        .iter()
        .enumerate()
        .map(|(i, o)| match o {
            Some((t, _)) => tabs_ui::TabName {
                name: tab_title(t),
                unsaved: t.project.unsaved,
            },
            None if i == s.tabs.at || others.len() == 1 => tabs_ui::TabName {
                name: tab_title(s),
                unsaved: s.project.unsaved,
            },
            None => tabs_ui::TabName::default(),
        })
        .collect();
    if s.tabs.names != names {
        s.tabs.names = names;
    }
}

fn tab_title(s: &State) -> String {
    if s.home.shown && s.project.path.is_none() && !s.project.unsaved {
        "Start page".into()
    } else {
        s.project.name.clone()
    }
}

/// Where a run that ran short of GPU memory leaves the layers' cap for later runs (MiB).
fn layers_cap_file() -> std::path::PathBuf {
    crate::paths::state_dir().join("gpu-layers-cap-mb")
}

/// The layers' GPU memory cap an earlier run left (MiB), if any (see [`lower_layers_cap`]).
fn layers_cap() -> Option<u64> {
    std::fs::read_to_string(layers_cap_file())
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The layers kept to at most `bytes` of GPU memory from the next compositor (and run) on:
/// the GPU ran out of memory, or was lost (#964). Never under 256 MiB.
fn lower_layers_cap(bytes: u64) {
    let mb = (bytes >> 20).max(256);
    if layers_cap().is_some_and(|c| c <= mb) {
        return;
    }
    let f = layers_cap_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(f, mb.to_string());
    crate::applog::warn(format!(
        "GPU memory: the layers kept to {mb} MiB from now on"
    ));
}

/// A run that ended cleanly: the cap a short run left raised a quarter (gone once it's past
/// what any GPU would want), so a one-off shortage doesn't hold the layers back for good.
fn raise_layers_cap() {
    let Some(c) = layers_cap() else {
        return;
    };
    let up = c + c / 4;
    if up >= 64 << 10 {
        let _ = std::fs::remove_file(layers_cap_file());
    } else {
        let _ = std::fs::write(layers_cap_file(), up.to_string());
    }
}

/// The memory the layers' tiles took at the last frame (for a lost device's cap).
static LAYERS_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The layers' compositor on the GPU for a `w` × `h` document (none if the GPU can't make
/// one: the CPU composites then). It may take up to `KRAYUMI_GPU_LAYERS_MB` of GPU memory,
/// its tiles and buffers together; if not set, the cap an earlier run that ran short left
/// ([`layers_cap`]); else as much as the GPU has room for (the compositor sizes it from what
/// the driver says is left: [`krayumi_gpu::Gpu::memory_budget`]).
fn compositor(gpu: &Gpu, w: u32, h: u32) -> Option<Compositor> {
    let budget = std::env::var("KRAYUMI_GPU_LAYERS_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .or_else(layers_cap)
        .map_or(u64::MAX, |mb| mb << 20);
    match Compositor::new(gpu, w, h, brush::srgb_table(), budget) {
        Ok(c) => Some(c),
        Err(err) => {
            eprintln!("krayumi: layers composited on the CPU ({err})");
            crate::applog::warn(format!("layers composited on the CPU ({err})"));
            None
        }
    }
}

/// The engine's picture to the GPU: composited there (`comp`) where it can be, otherwise what
/// changed in the painter's picture goes up; or all of it in a new GPU picture when the
/// document's size changed (a project opened, a new one; the view is fitted again). Returns
/// (something went up or is to be composited, the picture was remade).
fn upload_picture(
    gpu: &Gpu,
    e: &mut engine::Engine,
    s: &mut State,
    canvas: &mut Option<Canvas>,
    comp: &mut Option<Compositor>,
    card: Rect,
) -> Result<(bool, bool), Box<dyn std::error::Error>> {
    let _probe = krayumi_probe::span("frame.upload");
    // a sketchbook: its own picture, the card's size, shown 1:1
    if e.sketch.is_some() {
        let (w, h) = (
            card.w.round().max(1.0) as u32,
            card.h.round().max(1.0) as u32,
        );
        let remade = canvas
            .as_ref()
            .is_none_or(|c| (c.width, c.height) != (w, h));
        if remade {
            *canvas = Some(Canvas::new(gpu, w, h)?);
            *comp = None;
        }
        let pic = engine::sketch::picture(e, s, w, h);
        let up = match (pic, canvas.as_mut()) {
            (Some(px), Some(c)) if px.len() == (w * h * 4) as usize => {
                c.upload_all(px);
                true
            }
            _ => false,
        };
        return Ok((up || remade, remade));
    }
    let Some(c) = canvas else {
        return Ok((false, false));
    };
    // a Display P3 project is shown converted to sRGB (the screen's space)
    let p3 = !e.space().is_srgb();
    let (pw, ph) = (e.painter.width(), e.painter.height());
    if (c.width, c.height) != (pw, ph) {
        (s.view.doc_w, s.view.doc_h) = (pw, ph);
        s.view.reset(card);
        let mut c = Canvas::new(gpu, pw, ph)?;
        c.set_p3(p3);
        *comp = compositor(gpu, pw, ph);
        if let Some(k) = comp.as_mut() {
            k.set_p3_display(p3);
        }
        let on_gpu = matches!(
            comp.as_mut().map(|k| e.picture_gpu(s, gpu, k)),
            Some(engine::frames::gpu::Pic::Gpu(_))
        );
        if !on_gpu {
            e.painter.flush();
            match e.picture(s) {
                // (a whole picture of the new size, or the painter's when nothing's new)
                Some((rgba, _)) if rgba.len() == (pw * ph * 4) as usize => c.upload_all(rgba),
                _ => c.upload_all(e.painter.rgba()),
            }
        }
        *canvas = Some(c);
        s.tooling.refs.picture_changes += 1;
        return Ok((true, true));
    }
    // (the same size, another space: everything shown again)
    if let Some(k) = comp.as_mut() {
        k.set_p3_display(p3);
    }
    // (also with a compositor: it may be composited on the CPU just now)
    if c.set_p3(p3) {
        e.painter.flush();
        c.upload_all(e.painter.rgba());
    }
    let pic = match comp.as_mut() {
        Some(k) => e.picture_gpu(s, gpu, k),
        None => engine::frames::gpu::Pic::Cpu(e.picture(s)),
    };
    let up = match pic {
        engine::frames::gpu::Pic::Gpu(changed) => changed,
        engine::frames::gpu::Pic::Cpu(Some((rgba, [x, y, w, h]))) => {
            c.upload(rgba, x, y, w, h);
            true
        }
        engine::frames::gpu::Pic::Cpu(None) => false,
    };
    // (the reference's "Show drawing" is made again when the picture changed)
    if up {
        s.tooling.refs.picture_changes += 1;
    }
    Ok((up, false))
}

/// For checks: the frame `KRAYUMI_SHOT_FRAME` (90 by default; 0: every frame, the file
/// always the latest) drawn into `img`, saved as the PNG `KRAYUMI_SHOT` names (BGRA read
/// back, made RGBA).
fn shot_frame(gpu: &Gpu, img: &krayumi_gpu::FrameImage, n: &mut u32) {
    let Some(path) = std::env::var_os("KRAYUMI_SHOT") else {
        return;
    };
    *n += 1;
    let want = std::env::var("KRAYUMI_SHOT_FRAME")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90u32);
    // (0: every frame, the file always the latest)
    if want != 0 && *n != want {
        return;
    }
    let Ok(mut px) = gpu.read_back(img) else {
        eprintln!("KRAYUMI_SHOT: the frame couldn't be read back");
        return;
    };
    for p in px.chunks_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    let file = match std::fs::File::create(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("KRAYUMI_SHOT: {e}");
            return;
        }
    };
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    match enc.write_header().and_then(|mut w| w.write_image_data(&px)) {
        Ok(()) if want != 0 => eprintln!("KRAYUMI_SHOT: frame {want} saved"),
        Ok(()) => {}
        Err(e) => eprintln!("KRAYUMI_SHOT: {e}"),
    }
}

/// Whether the interface is dark: Settings' theme, or as the system is (`system`: what it
/// says, when known).
pub fn dark_theme(s: &crate::settings::Settings, system: Option<bool>) -> bool {
    // (a subscriber's colour scheme is light or dark itself)
    if let Some(dark) = crate::looks::scheme_dark(s) {
        return dark;
    }
    match s.theme {
        crate::settings::Theme::Light => false,
        crate::settings::Theme::Dark => true,
        crate::settings::Theme::System => system.unwrap_or(false),
    }
}

/// Settings the interface keeps in its own places: the name others see (the Live collaboration
/// dialog's field), both ways. (`kept`: the settings as last kept, to tell which side
/// changed.)
pub fn sync_settings(s: &mut State, kept: &crate::settings::Settings) {
    // the file dialogs start in Settings' projects folder
    let dir = s.settings.project_folder.trim();
    dialog::set_folder((!dir.is_empty()).then(|| std::path::PathBuf::from(dir)));
    // the onion skin on or off (O) is kept as the current app keeps it
    s.settings.onion.on = s.onion;
    if s.settings.share_name != kept.share_name {
        s.together.name = s.settings.share_name.clone();
    } else {
        let name = s.together.name.trim();
        if !name.is_empty() && name != s.settings.share_name {
            s.settings.share_name = name.chars().take(40).collect();
        }
    }
}

/// The interface's quads with the brush's outline over them (none: as they are).
fn with_cursor(
    shown: &[krayumi_gpu::Quad],
    cursor: Vec<krayumi_gpu::Quad>,
) -> std::borrow::Cow<'_, [krayumi_gpu::Quad]> {
    if cursor.is_empty() {
        std::borrow::Cow::Borrowed(shown)
    } else {
        let mut v = Vec::with_capacity(shown.len() + cursor.len());
        v.extend_from_slice(shown);
        v.extend(cursor);
        std::borrow::Cow::Owned(v)
    }
}

/// What a held mouse button or pen is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    None,
    /// the engine's tool (painting, selecting…)
    Engine,
    /// moving the view: where the pointer was
    Pan(f32, f32),
    /// turning the view: the pointer's angle about the card's centre when the drag began,
    /// and the view's angle then (the turn follows the pointer, snapping near upright)
    Rotate(f32, f32),
    /// sizing the brush (Ctrl+Alt+drag, Alt+right-drag): where the pointer was pressed
    /// (screen, logical) and the size then
    Size(f32, f32, f32),
    /// drag to zoom (Z held, #1112): where it was pressed (screen, logical), what zoom
    /// then; the zoom is about that point
    Zoom(f32, f32, f32),
}

/// Within this of upright, sideways or upside down (radians), a turn by hand snaps to it.
const TURN_SNAP: f32 = 2.5 * std::f32::consts::PI / 180.0;

/// A drag turning the view begins at screen point `at` (the card `cr`).
fn rotate_start(s: &State, cr: Rect, at: (f32, f32)) -> Drag {
    let c = (cr.x + cr.w / 2.0, cr.y + cr.h / 2.0);
    Drag::Rotate((at.1 - c.1).atan2(at.0 - c.0), s.view.angle)
}

/// The view's angle for a turn by hand: as far round as the pointer has gone since the drag
/// began (`a`, the view at `from`), snapping to upright, sideways and upside down when
/// near; with `steps` (Shift), 15° at a time.
pub fn turned_angle(a: f32, now: f32, from: f32, steps: bool) -> f32 {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let want = (from + now - a).rem_euclid(TAU);
    let step = if steps { 15f32.to_radians() } else { FRAC_PI_2 };
    let near = (want / step).round() * step;
    if steps || (want - near).abs() < TURN_SNAP {
        near.rem_euclid(TAU)
    } else {
        want
    }
}

/// The view turned by hand to follow the pointer at `at` (see [`turned_angle`]), about the
/// card's centre.
fn turn_view(s: &mut State, cr: Rect, at: (f32, f32), a: f32, from: f32, steps: bool) {
    let c = (cr.x + cr.w / 2.0, cr.y + cr.h / 2.0);
    let now = (at.1 - c.1).atan2(at.0 - c.0);
    let to = turned_angle(a, now, from, steps);
    let by = to - s.view.angle;
    if by.abs() > 1e-6 {
        s.view.rotate_about(cr, c, by);
    }
}

/// Ctrl+Z held: how long before it keeps undoing (so a key held a little long undoes once),
/// then how often.
const UNDO_HOLD_DELAY: std::time::Duration = std::time::Duration::from_millis(300);
/// Ctrl+Z's own wait before it keeps undoing: longer (it's pressed often, and held a little
/// long it mustn't undo twice)
const CTRL_Z_HOLD_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
const UNDO_HOLD_EVERY: std::time::Duration = std::time::Duration::from_millis(80);

/// Shift, Alt and Ctrl held (in that order) after a key: a modifier's own key says it's down
/// or up; any other key pressed says which are held (one let go while the window didn't have
/// the keyboard, or whose release something else took, comes right again).
fn held_after_key(
    held: (bool, bool, bool),
    name: &str,
    pressed: bool,
    mods: krayumi_window::Mods,
) -> (bool, bool, bool) {
    let (shift, alt, ctrl) = held;
    if name.starts_with("Shift") {
        (pressed, alt, ctrl)
    } else if name.starts_with("Alt") {
        (shift, pressed, ctrl)
    } else if name.starts_with("Control") {
        (shift, alt, pressed)
    } else if pressed {
        (mods.shift, mods.alt, mods.ctrl)
    } else {
        held
    }
}

/// A stroke or shape ended: the on-screen Shift, unless locked on, lets go (#1163).
fn touch_shift_done(s: &mut State) {
    if s.tooling.touch_shift && !s.tooling.touch_shift_locked {
        s.tooling.touch_shift = false;
    }
}

/// In a Live collaboration session with a saved project: it's kept as drawn with the others
/// (once each time who's there changes, not every pass).
fn note_drawn_together(s: &State) {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(std::path::PathBuf, Vec<String>)>> =
            const { std::cell::RefCell::new(None) };
    }
    let (Some(info), Some(path)) = (&s.together.info, &s.project.path) else {
        return;
    };
    let with: Vec<String> = info
        .members
        .iter()
        .filter(|m| m.id != info.me.id)
        .map(|m| m.name.clone())
        .filter(|n| !n.trim().is_empty())
        .collect();
    let now = Some((path.clone(), with.clone()));
    if LAST.with(|l| *l.borrow() == now) {
        return;
    }
    LAST.with(|l| *l.borrow_mut() = now);
    if !with.is_empty() {
        crate::drawn_together::note(path, &s.project.name, &with);
    }
}

/// Whether a press on the canvas moves the view rather than using the tool.
fn moves_view(s: &State, space: bool) -> bool {
    // (Review's comment mode: a click leaves a note, the interface takes it)
    space || (!engine::Engine::takes_canvas_input(s) && !s.panel.commenting)
}

/// How to run the window (for checks: see `main.rs`).
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// close after this many seconds
    pub quit_after: Option<f64>,
    /// save how it ran here, as JSON
    pub stats: Option<String>,
    /// save the document here, as PNG, on closing
    pub save_doc: Option<String>,
    /// start in this workspace
    pub workspace: Option<crate::state::Workspace>,
    /// open this project once started
    pub open: Option<String>,
    /// host (printing the invite to stdout) or join a session once started (checks)
    pub together: Option<engine::together::net::Start>,
    /// the name others see in a session
    pub name: Option<String>,
    /// a check that starts on the start page (checks otherwise start on the demo project)
    pub start_page: bool,
    /// open this recovery copy once started, as the project it's a copy of (the window
    /// opened again after the graphics device was lost)
    pub recover: Option<std::path::PathBuf>,
    /// the window was opened again after the graphics device was lost (it says so)
    pub lost_device: bool,
}

/// What the window reopens if its graphics device is lost: the open project's latest
/// recovery copy, or its file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reopen {
    pub recovery: Option<std::path::PathBuf>,
    pub path: Option<std::path::PathBuf>,
}

/// A pointer event moved from the window's logical pixels into the interface's (Settings'
/// size of everything: the interface is laid out `k` times as big).
fn to_shell(ev: krayumi_window::InputEvent, k: f64) -> krayumi_window::InputEvent {
    use krayumi_window::{InputEvent, PointerEvent};
    if k == 1.0 {
        return ev;
    }
    match ev {
        InputEvent::Pointer(PointerEvent::Move { x, y, time_ms }) => {
            InputEvent::Pointer(PointerEvent::Move {
                x: x / k,
                y: y / k,
                time_ms,
            })
        }
        InputEvent::Pointer(PointerEvent::Enter { x, y }) => {
            InputEvent::Pointer(PointerEvent::Enter { x: x / k, y: y / k })
        }
        InputEvent::Pointer(PointerEvent::Button {
            button,
            pressed,
            x,
            y,
            time_ms,
        }) => InputEvent::Pointer(PointerEvent::Button {
            button,
            pressed,
            x: x / k,
            y: y / k,
            time_ms,
        }),
        InputEvent::Pointer(PointerEvent::Scroll {
            dx,
            dy,
            wheel,
            x,
            y,
            time_ms,
        }) => InputEvent::Pointer(PointerEvent::Scroll {
            dx,
            dy,
            wheel,
            x: x / k,
            y: y / k,
            time_ms,
        }),
        InputEvent::Pointer(PointerEvent::Pinch {
            phase,
            dx,
            dy,
            scale,
            rotation,
            x,
            y,
        }) => InputEvent::Pointer(PointerEvent::Pinch {
            phase,
            dx: dx / k,
            dy: dy / k,
            scale,
            rotation,
            x: x / k,
            y: y / k,
        }),
        InputEvent::Pen(mut p) => {
            p.sample.x /= k;
            p.sample.y /= k;
            InputEvent::Pen(p)
        }
        InputEvent::Touch(mut t) => {
            t.x /= k;
            t.y /= k;
            InputEvent::Touch(t)
        }
        other => other,
    }
}

/// The state a run starts with: the start page (or the last project, if Settings says so),
/// a project named on the command line, or for checks the demo project as before.
pub fn first_state(opts: &RunOptions, check: bool) -> State {
    let settings = if check {
        // (checks run on the defaults: what's measured doesn't follow someone's settings)
        crate::settings::Settings::default()
    } else {
        crate::settings::load()
    };
    let mut s = if let Some(rec) = &opts.recover {
        let mut s = State::blank(settings);
        s.project.recover_on_start = Some(rec.clone());
        s
    } else if let Some(p) = &opts.open {
        let mut s = State::blank(settings);
        s.project.startup = Some(std::path::PathBuf::from(p));
        s
    } else if check && !opts.start_page {
        let mut s = State::demo();
        s.settings = settings;
        s
    } else if settings.reopen_last
        && !check
        && let Some(last) = files::recent::load().into_iter().next()
    {
        let mut s = State::blank(settings);
        s.project.startup = Some(last);
        s
    } else {
        State::start(settings)
    };
    // (the workspace left in use last time; checks start where they always have)
    if !check && let Some(w) = workspaces::saved(&s.settings) {
        s.workspace = w;
    }
    if let Some(w) = opts.workspace {
        s.workspace = w;
    }
    if check {
        engine::brushes::check_override(&mut s);
    } else {
        // the last run crashed: said once, at this start
        s.crash.found = crate::crash::pending();
        s.crash.open = s.crash.found.is_some();
        // it closed while a plugin ran: safe mode, every plugin off until switched back on
        if let Some(name) = crate::plugins::safe_mode_at_start(&mut s.settings) {
            s.project.note = format!(
                "Krayumi closed while the plugin {name} was running, so every plugin is off \
                 (safe mode). Switch them back on in Settings › Plugins."
            );
        }
    }
    if opts.lost_device {
        s.crash.lost_device = true;
        s.crash.open = true;
    }
    s
}

/// A frame drawn, for `--stats`.
struct FrameRec {
    /// `present`'s number
    frame: u64,
    /// the oldest input it shows: the event's own time (compositor ms) and when it came (ns)
    input: Option<(u32, u64)>,
    /// how many input events since the frame before
    events: u32,
    /// when it was handed over, ns
    drawn_ns: u64,
    /// the timeline frame it showed
    sheet_frame: u32,
    /// how long it took to make, from when it was meant to start to handing it over, ns;
    /// of that, the GPU's part (a buffer to draw in, drawing), ns
    work_ns: u64,
    gpu_ns: u64,
    /// of the rest: waking after its time, and the interface's pass, ns
    wake_ns: u64,
    pass_ns: u64,
    /// when the compositor asked for it, from when it was meant to start, ns (negative:
    /// before)
    asked_ns: i64,
    /// the document it showed: its size, and which one (`State::doc_id`)
    doc: (u32, u32),
    doc_gen: u32,
    /// an export running then: frames done, of how many
    export: Option<(u32, u32)>,
    /// when it reached the screen, ns
    shown_ns: Option<u64>,
    /// drawn as soon as it could be (not late, for the pen): how long such frames take to
    /// reach the screen once handed over is what playback leads by
    at_once: bool,
    /// playback: when this frame was due on screen (its place on the cut's clock), ns
    due_ns: Option<u64>,
    /// playback: how long it was held back once made, until due (not in work or GPU), ns
    held_ns: u64,
}

/// Runs the window until it's closed. A lost graphics device (the driver reset, the card
/// went away) doesn't end the app: the window opens again on a new device and reopens the
/// project from its latest recovery copy (a few times; a card that keeps failing ends it).
/// Frames a window is given to start showing Display P3 (the system's answer can take a
/// few) before it's left in sRGB.
const WIDE_TRIES: u32 = 120;

pub fn run_window(opts: RunOptions) -> Result<(), Box<dyn std::error::Error>> {
    let mut opts = opts;
    let mut lost_at = Vec::new();
    loop {
        let mut reopen = Reopen::default();
        match run_window_once(opts.clone(), &mut reopen) {
            Err(e)
                if crate::crash::is_device_lost(e.as_ref())
                    && crate::crash::may_restart(&mut lost_at, std::time::Instant::now()) =>
            {
                eprintln!("krayumi: {e}: the graphics device was lost; opening the window again");
                crate::applog::error(format!(
                    "the graphics device was lost ({e}): the window opens again"
                ));
                // (in case it was the memory: the layers kept to less from now on)
                let had = LAYERS_BYTES.load(std::sync::atomic::Ordering::Relaxed);
                if had > 0 {
                    lower_layers_cap(had / 4 * 3);
                }
                crate::crash::note("the graphics device was lost: the window opens again");
                opts = reopened(opts, reopen);
            }
            r => {
                if r.is_ok() {
                    raise_layers_cap();
                }
                return r;
            }
        }
    }
}

/// The options to open the window again with after the device was lost: the project's
/// recovery copy if there is one, else its file, else as it started.
pub fn reopened(mut opts: RunOptions, reopen: Reopen) -> RunOptions {
    opts.lost_device = true;
    opts.together = None;
    match (reopen.recovery.filter(|p| p.is_file()), reopen.path) {
        (Some(rec), _) => {
            opts.recover = Some(rec);
            opts.open = None;
        }
        (None, Some(p)) => {
            opts.recover = None;
            opts.open = Some(p.to_string_lossy().into_owned());
        }
        (None, None) => {
            opts.recover = None;
            opts.open = None;
        }
    }
    opts
}

/// Seconds from the environment variable `name` (checks of the crash handling).
fn env_secs(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok())
}

/// When a check loses the device on purpose (`KRAYUMI_LOSE_DEVICE_AFTER`, seconds: once a
/// run).
fn lose_device_now(after: Option<f64>, started: std::time::Instant) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    after.is_some_and(|a| started.elapsed().as_secs_f64() >= a)
        && !DONE.swap(true, Ordering::AcqRel)
}

fn run_window_once(
    opts: RunOptions,
    reopen: &mut Reopen,
) -> Result<(), Box<dyn std::error::Error>> {
    let (quit_after, stats) = (opts.quit_after, opts.stats.as_deref());
    use krayumi_window::{InputEvent, PenPhase, PointerEvent, Window};

    use crate::state::Action;
    let started = std::time::Instant::now();
    let (lose_after, panic_after) = (
        env_secs("KRAYUMI_LOSE_DEVICE_AFTER"),
        env_secs("KRAYUMI_PANIC_AFTER"),
    );
    let mut first_shown: Option<f64> = None;
    let (mut presented, mut drawn) = (0u64, 0u64);
    let check = quit_after.is_some() || stats.is_some();
    let mut s = first_state(&opts, check);
    // (the start page's lists are read meanwhile, off this thread)
    // (shared with the engine, which paints strokes on it)
    let gpu = {
        let mut g = Gpu::new()?;
        // (the shaders as the driver made them last run: a quicker start, and no hitch the
        // first time a blend mode or filter is used; not for checks)
        if !check {
            g.load_pipeline_cache(&crate::paths::cache_dir());
        }
        std::rc::Rc::new(g)
    };
    // (saved once the common ones are made, a while after start; again as the app closes)
    let mut cache_saved = false;
    crate::applog::info(format!(
        "GPU: {} ({}, Vulkan {}.{}.{})",
        gpu.info.name,
        if gpu.info.discrete {
            "discrete"
        } else {
            "integrated or other"
        },
        gpu.info.api_version.0,
        gpu.info.api_version.1,
        gpu.info.api_version.2
    ));
    // (slow frames, and messages saying something failed, go in the log)
    let mut slow = crate::applog::SlowFrames::default();
    let mut memory_short_noted = false;
    // (a stroke's lag, said as it ends; the engine's brush and hand-off times when the
    // last frame was made)
    let mut stroke_lag = crate::applog::StrokeLag::default();
    let (mut stroking_was, mut brush_was, mut flush_was) = (false, 0u64, 0u64);
    let mut said_note = String::new();
    // (canvases as big as this card's pictures go: 16K where it takes them)
    engine::canvas_size::set_device_most(gpu.max_image_side());
    // the window's size as it last closed (checks: the default, as before)
    let place = (!check)
        .then(crate::settings::WindowPlace::load)
        .flatten()
        .unwrap_or_default();
    // (frames drawn, for KRAYUMI_SHOT)
    let mut shots = 0u32;
    // assistive technology (made before the window: on Windows it attaches as it opens)
    let mut a11y = crate::a11y::A11y::new();
    let mut win = Window::open(
        &gpu,
        krayumi_window::Options {
            title: "Krayumi".into(),
            app_id: crate::paths::APP_ID.into(),
            size: (place.width, place.height),
            maximized: place.maximized,
        },
    )?;
    // a Display P3 project on a wide screen (#398): asked for, shown, tries while the
    // system makes up its mind
    let (mut wide_asked, mut wide_on, mut wide_tries) = (false, false, 0u32);
    // the close button asks (unsaved changes): the app closes when it's ready
    win.ask_before_closing();
    a11y.set_waker(win.waker());
    // updates from the website (not a development build, not a check; KRAYUMI_UPDATES_URL
    // points it at another site)
    let mut updater = {
        let url = std::env::var("KRAYUMI_UPDATES_URL").ok();
        (!check && (crate::update::Updater::wanted() || url.is_some())).then(|| {
            crate::update::Updater::start(url.unwrap_or(crate::update::CHANNEL_URL.into()))
        })
    };
    s.update.can_install = crate::update::updatable().is_some();
    // the start-up screen while the app loads (the update check above has started already);
    // none on the first start after an update, which goes straight in
    s.splash = splash::Splash::begin(
        started,
        s.settings.reduce_motion,
        check,
        &s.settings.last_version,
    );
    if s.splash.on && updater.is_some() {
        s.splash.check = splash::Check::Checking;
    }
    if !check && s.settings.last_version != crate::update::VERSION {
        s.settings.last_version = crate::update::VERSION.into();
        crate::settings::save(&s.settings);
    }
    // bug reports that couldn't go last time: sent again in a little while
    if !check {
        crate::bug_report::send_kept_later();
    }
    let mut r = Renderer2d::new(&gpu)?;
    let mut ui = Ui::new(win.scale() as f32 * s.settings.ui_scale);
    // cards, pop-ups and menus slide in and out (Reduce motion: at once)
    ui.motion = true;
    // the pose room's own window, while it's open
    let mut pose_win: Option<pose_window::PoseWindow> = None;
    // (checks: `KRAYUMI_POSE_WINDOW` opens the pose room in its own window at start)
    if std::env::var_os("KRAYUMI_POSE_WINDOW").is_some() {
        s.mannequin.open = true;
        s.mannequin.wants_window = true;
    }
    // the theme: as Settings says, or as the system is (asked off this thread; light
    // until it answers)
    let system_dark = engine::files::listing::Pending::start(dialog::prefers_dark);
    let mut system: Option<bool> = None;
    let mut dark = dark_theme(&s.settings, system);
    krayumi_ui::theme::set_dark(dark);
    ui.theme = krayumi_ui::theme::Theme::of(dark);
    // the settings as last kept (a change is kept, and applied, at once)
    let mut kept = s.settings.clone();
    let mut full_screen = false;
    let mut canvas: Option<Canvas> = None;
    // how long the last frames playback moved on took to make, ns
    let mut play_work: std::collections::VecDeque<u64> = std::collections::VecDeque::new();
    // how long the last frames drawn at once took from being handed over to being shown, ns
    let mut shown_delay: std::collections::VecDeque<u64> = std::collections::VecDeque::new();
    // the timeline frame last handed over; when input last came
    let mut last_sheet_frame = u32::MAX;
    let mut last_input = std::time::Instant::now();
    // the layers composited on the GPU (made with the canvas; the engine paints strokes into
    // them, so it's shared: each use borrows it for that use only)
    let comp_cell: std::rc::Rc<std::cell::RefCell<Option<Compositor>>> = Default::default();
    let mut recs: Vec<FrameRec> = Vec::new();
    // the document's GPU picture was remade (another size) since the last frame
    let mut resized_now = false;
    // what the input since the last frame did: moved the view / reached the engine
    let (mut view_moved, mut drew) = (false, false);
    let mut pacer = krayumi_window::pace::Pacer::new(std::env::var_os("PP_DRAW_AT_ONCE").is_some());
    let mut plan: Option<krayumi_window::pace::Plan> = None;
    // the moving pixels' picture, and which lift it holds
    let mut float_tex: Option<(Canvas, u64)> = None;
    // the picture a dissolve holds while the whole scene plays (the second picture then)
    let mut held_tex: Option<(Canvas, u64)> = None;
    let (mut oldest_input, mut events): (Option<(u32, u64)>, u32) = (None, 0);
    let mut eng: Option<engine::Engine> = None;
    // the projects open in other tabs (this one's place left empty: `s.tabs.at`)
    let mut others: Vec<Option<(State, engine::Engine)>> = vec![None];
    let mut tab_serial: u32 = 0;
    let mut mark = 0;
    let mut canvas_rect = Rect::default();
    // the interface may look different (input came) / the drawing changed
    let (mut dirty, mut canvas_dirty) = (true, false);
    // what a held button or pen is doing; Space and Shift held
    let mut drag = Drag::None;
    // the pen's side buttons as last read (a press while hovering opens the quick ring; let
    // go away from its middle, it picks what's there)
    let mut pen_buttons = 0u32;
    // a pen button given "eraser while held": the tool before, back when it's let go
    let mut held_tool: Option<crate::state::Tool> = None;
    // the pen turned over, its eraser end near: the tool it had, back when it's turned again
    let mut flipped_from: Option<crate::state::Tool> = None;
    let mut ring_by_button: Option<(f32, f32)> = None;
    // the touch screen's fingers
    let mut touches = touch::Touches::default();
    let (mut space, mut shift, mut alt, mut ctrl) = (false, false, false, false);
    // (the on-screen Shift's hold put on the keys' Shift, #1163)
    let mut touch_shift_applied = false;
    // (Shift as the keys have it, apart from the on-screen one)
    let mut key_shift = false;
    // the turn key held (D, Settings › Keyboard shortcuts can change it): a drag turns the view
    let mut turn_key = false;
    // Z held: a drag zooms the view (#1112)
    let mut zoom_key = false;
    // a touchpad pinch: its scale at the last update (#1107)
    let mut pinch_scale = 1.0f64;
    // the pen's readings this stroke, for the log (#1105: a tablet whose pressure is lost
    // shows it there): the most pressure, and how many samples; said once a run each
    let mut pen_stroke = (0.0f32, 0u32);
    let mut pen_logged = (false, false);
    let mut pad_logged = false;
    // the pen near the screen, and when it last went (palm rejection, #1132)
    let mut pen_near = false;
    let mut pen_left_ms = 0u32;
    // Wintab as last asked of the window, and when the tablets were last looked at
    let mut wintab_asked = false;
    // (the tablet's mapping as last given to the window, #1130)
    let mut mapping_given: Option<krayumi_window::TabletMapping> = None;
    let mut tablets_at = std::time::Instant::now() - std::time::Duration::from_secs(10);
    // Ctrl+Z held: when it went down and the last undo (after a moment it keeps undoing)
    let mut undo_hold: Option<(std::time::Instant, std::time::Instant)> = None;
    // game controllers (their own thread, waking the window) and what their controls do
    let devices = {
        let w = win.waker();
        crate::devices::start(move || w.wake())
    };
    // the phone helper's taps wake the window too (S15-T16)
    {
        let w = std::sync::Mutex::new(win.waker());
        crate::shell::phone_ui::set_waker(std::sync::Arc::new(move || {
            if let Ok(w) = w.lock() {
                w.wake();
            }
        }));
    }
    // and what voice commands hear (S15-T18)
    {
        let w = std::sync::Mutex::new(win.waker());
        crate::shell::voice_ui::set_waker(std::sync::Arc::new(move || {
            if let Ok(w) = w.lock() {
                w.wake();
            }
        }));
    }
    let mut mapper = crate::devices::map::Mapper::default();
    let mut has_focus = true;
    // the brush's outline was in the last frame (the pointer leaving the canvas clears it)
    let mut outline_shown = false;
    // ] or [ held: bigger or smaller, when it went down and the last step (as Ctrl+Z)
    let mut size_hold: Option<(bool, std::time::Instant, std::time::Instant)> = None;
    // R held: flipping (let go: back)
    let mut flip_held = false;
    // where the pointer (or the pen) is over the window, for the brush's outline: drawn in
    // the frame with the newest input; moved since the last frame
    let mut cursor_at: Option<(f32, f32)> = None;
    let mut cursor_moved = false;
    let deadline = quit_after.map(|s| started + std::time::Duration::from_secs_f64(s));
    // when the last frame was handed over, and the planned start last slept until
    let mut handed_at = 0u64;
    // (local builds with devtools: a frame in hand when this loop is left isn't a freeze)
    let _frames = krayumi_probe::LoopGuard;
    let mut slept_for: Option<u64> = None;
    while win.is_open() && deadline.is_none_or(|d| std::time::Instant::now() < d) {
        // (a frame that went round without presenting: its time noted all the same, before
        // any wait for input, which isn't work)
        krayumi_probe::frame_end();
        // (checks of the crash handling: a lost device, a crash, on purpose)
        if lose_device_now(lose_after, started) {
            return Err(Box::new(krayumi_gpu::Error::simulated_device_lost()));
        }
        // (a check of the crash handling asked for this crash)
        #[allow(clippy::panic)]
        if panic_after.is_some_and(|a| started.elapsed().as_secs_f64() >= a) {
            panic!("a crash on purpose (KRAYUMI_PANIC_AFTER)");
        }
        // playback goes by when frames are shown: a frame started now shows after about
        // `show_delay`; half a refresh more picks the refresh nearest each frame's time.
        // While playing, frames are made a little ahead (as long as the slowest recent one
        // took) and handed over when due (`hold`), so how long one takes doesn't move it.
        // (playing, frames are drawn at once and handed over when due: a frame handed over
        // at a moment shows at the first refresh after the compositor's own delay, on
        // average that delay and half a refresh later, which is what's measured; handed
        // over that long before its time it shows on the refresh nearest its time)
        // (the lead for playing or not: worked out again in the pass Play starts in, so the
        // play's clock and its first frame go by the lead its frames are made with)
        let leads = |playing: bool| {
            let lead_ns = match (playing, shown_delay.len()) {
                (true, n) if n > 0 => shown_delay.iter().sum::<u64>() / n as u64,
                // (nothing measured yet: half a refresh, the delay with no compositor latency)
                (true, _) => pacer.refresh_ns() / 2,
                (false, _) => {
                    pacer.show_delay_ns(krayumi_window::clock::now_ns()) + pacer.refresh_ns() / 2
                }
            };
            let lead_shown = std::time::Duration::from_nanos(lead_ns);
            let ahead = if playing {
                // (the slowest recent one and half again: a busy GPU makes some slower; at
                // most 20 ms, half a frame of a 24 fps cut)
                // (the 90th percentile of the recent ones: one hitch mustn't hold every frame
                // after it back by 20 ms)
                let mut w: Vec<u64> = play_work.iter().copied().collect();
                w.sort_unstable();
                let most = w.get(w.len() * 9 / 10).copied().unwrap_or(2_000_000);
                std::time::Duration::from_nanos((most * 3 / 2 + 500_000).min(20_000_000))
            } else {
                std::time::Duration::ZERO
            };
            (lead_shown, lead_shown + ahead)
        };
        let was_playing = s.playing;
        let (mut lead_shown, mut lead) = leads(s.playing);
        if !win.wants_frame() || !(dirty || canvas_dirty) {
            // nothing to draw: the drawings of the frames around go up to the GPU meanwhile
            // (not while input comes in: scrubbing, drawing; playing, until the next frame)
            if let (Some(e), Some(k)) = (&mut eng, comp_cell.borrow_mut().as_mut())
                && last_input.elapsed() > std::time::Duration::from_millis(100)
                // (not while the session's thread waits on the canvas: joining asks hundreds)
                && !e.together.busy()
            {
                let room = match e.next_tick_at(&s) {
                    Some(t) if s.playing => t
                        .checked_sub(lead)
                        .unwrap_or(t)
                        .saturating_duration_since(std::time::Instant::now())
                        .saturating_sub(std::time::Duration::from_millis(3)),
                    _ => std::time::Duration::from_millis(3),
                };
                if !room.is_zero() {
                    e.gpu_ahead(&s, &gpu, k, room.min(std::time::Duration::from_millis(8)));
                }
            }
            // (playing, early by the frames' lead; otherwise when due: with the lead, work
            // due within it, a store's poll or a live stroke's next datagram, would wake the
            // loop at once again and again, a spin taking the processor from the pen)
            let tick = eng.as_ref().and_then(|e| e.next_tick_at(&s)).map(|t| {
                if s.playing {
                    t.checked_sub(lead).unwrap_or(t)
                } else {
                    t
                }
            });
            // (the updater's look or download under way: its answer read soon)
            let updates = updater.as_ref().and_then(|u| {
                if u.waiting() {
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(250))
                } else {
                    u.next_at()
                }
            });
            // (Ctrl+Z held: the next undo)
            let undo_next = undo_hold
                .map(|(since, last)| (since + CTRL_Z_HOLD_DELAY).max(last + UNDO_HOLD_EVERY));
            let size_next = size_hold
                .map(|(_, since, last)| (since + UNDO_HOLD_DELAY).max(last + UNDO_HOLD_EVERY));
            // (a finger held still, two fingers undoing: when that's due)
            let touch_next = touches.next_at().map(|due| {
                let now_ms = (krayumi_window::clock::now_ns() / 1_000_000) as u32;
                std::time::Instant::now()
                    + std::time::Duration::from_millis(due.wrapping_sub(now_ms).min(5_000) as u64)
            });
            let next = [
                ui.next_pass_at(),
                deadline,
                tick,
                updates,
                undo_next,
                size_next,
                touch_next,
                // (a controller's stick held over: its next press)
                mapper.next_at(),
            ]
            .into_iter()
            .flatten()
            .min();
            match next {
                Some(at) => {
                    let ns = at
                        .saturating_duration_since(std::time::Instant::now())
                        .as_nanos() as u64;
                    win.wait_until(krayumi_window::clock::now_ns() + ns)?;
                    dirty = true;
                }
                None => win.wait()?,
            }
        }
        // (local builds with devtools: the frame's work is timed from here to presenting)
        krayumi_probe::frame_begin();
        // the pose room in its own window: opened when asked, its pose and its actions taken
        // in, closed when it ends (or brought back from here)
        if std::mem::take(&mut s.mannequin.wants_window)
            && pose_win.is_none()
            && (!check || std::env::var_os("KRAYUMI_POSE_WINDOW").is_some())
        {
            pose_win = Some(pose_window::PoseWindow::open(&s, win.waker()));
            s.mannequin.in_window = true;
            s.mannequin.popped = false;
            s.mannequin.windowed += 1;
            dirty = true;
        }
        if let Some(pw) = pose_win.as_mut() {
            if pw.sync(&mut s) {
                dirty = true;
            }
            if std::mem::take(&mut s.mannequin.bring_back) {
                pw.close();
            }
            if let Some(end) = pw.ended() {
                pose_win = None;
                s.mannequin.in_window = false;
                if end == pose_window::Closed::Done {
                    s.mannequin.open = false;
                }
                dirty = true;
            }
        } else {
            s.mannequin.in_window = false;
            s.mannequin.bring_back = false;
        }
        let cr = canvas_rect;
        // the input since the last read: to the engine (strokes), the view or the interface
        // (a macro: it's read again just before drawing, below)
        macro_rules! read_input {
            () => {
                // (a touch screen's fingers: one is the pointer, two the view, taps undo)
                let mut items: Vec<Result<InputEvent, touch::Out>> = Vec::new();
                // (the gestures that are on; a held finger counts on the canvas only)
                touches.gestures = gestures::set_of(&s.settings);
                // (the canvas-first interface: the part clear of the corners and the strip)
                let held_on = corners::clear_of(cr);
                touches.canvas = Some((held_on.x, held_on.y, held_on.w, held_on.h));
                for ev in win.take_input() {
                    match to_shell(ev, s.settings.ui_scale as f64) {
                        InputEvent::Touch(t) => {
                            // (palm rejection, and touch Off: #1132)
                            let now_ms = (krayumi_window::clock::now_ns() / 1_000_000) as u32;
                            let since = now_ms.wrapping_sub(pen_left_ms);
                            if !touch::takes(&t, &s.settings.fingers, pen_near, since) {
                                continue;
                            }
                            let fingers = touch::Fingers::of(&s.settings.fingers);
                            for o in touches.feed(t, fingers, s.settings.tap_gestures) {
                                items.push(match o {
                                    touch::Out::Pointer(p) => Ok(InputEvent::Pointer(p)),
                                    other => Err(other),
                                });
                            }
                        }
                        ev => {
                            if let InputEvent::Pen(p) = &ev {
                                touches.pen_seen = true;
                                // (the pen near the screen: palms rejected)
                                if p.phase == krayumi_window::PenPhase::Leave {
                                    pen_near = false;
                                    pen_left_ms =
                                        (krayumi_window::clock::now_ns() / 1_000_000) as u32;
                                } else {
                                    pen_near = true;
                                }
                            }
                            items.push(Ok(ev));
                        }
                    }
                }
                // what the fingers held still have come to (a hold, two fingers undoing)
                for o in touches.tick((krayumi_window::clock::now_ns() / 1_000_000) as u32) {
                    items.push(match o {
                        touch::Out::Pointer(p) => Ok(InputEvent::Pointer(p)),
                        other => Err(other),
                    });
                }
                // the start-up screen: a click, a key or the pen skips it, and goes no further
                if s.splash.on {
                    let now = std::time::Instant::now();
                    items.retain(|it| {
                        let press = matches!(
                            it,
                            Ok(InputEvent::Pointer(PointerEvent::Button { pressed: true, .. })
                                | InputEvent::Key(krayumi_window::KeyEvent {
                                    pressed: true,
                                    ..
                                }))
                        ) || matches!(it, Ok(InputEvent::Pen(p)) if p.phase == PenPhase::Down)
                            || it.is_err();
                        if press {
                            s.splash.skip(now);
                        }
                        !press
                    });
                }
                // game controllers and tablet pads: their controls pressed as the keys of
                // what they're given (`devices::map`), only while the window has the
                // keyboard; Settings waiting for a control takes it instead
                {
                    let now = std::time::Instant::now();
                    // what the phone helper did (S15-T16)
                    if crate::shell::phone_ui::drain(&mut s) {
                        dirty = true;
                        ui.active();
                    }
                    // voice commands: listening as Settings says, what's heard done
                    if crate::shell::voice_ui::tick(&mut s) {
                        dirty = true;
                        ui.active();
                    }
                    let mut devs: Vec<crate::devices::DeviceEvent> =
                        devices.rx.try_iter().collect();
                    items.retain(|it| match it {
                        Ok(InputEvent::Pad(p)) => {
                            // (the tablet's own buttons reached the app: said once a run,
                            // #1105)
                            if !pad_logged {
                                pad_logged = true;
                                crate::applog::info(format!("tablet pad: first use {p:?}"));
                            }
                            // (named after the tablet when there's one, unless its pad
                            // was set up under the old name)
                            let mut d = crate::devices::from_pad(*p);
                            if let [one] = s.devices.tablets.as_slice()
                                && !one.name.is_empty()
                                && !s.settings.device_maps.contains_key(crate::devices::TABLET_PAD)
                            {
                                d.device = format!("{} pad", one.name);
                            }
                            devs.push(d);
                            false
                        }
                        _ => true,
                    });
                    // (a character live: the controller's its, whichever window's in front)
                    let before = devs.len();
                    devs.retain(|d| !engine::perform::feed(&mut s, d));
                    if devs.len() != before {
                        dirty = true;
                    }
                    let mut outs = Vec::new();
                    if has_focus {
                        for d in &devs {
                            s.devices
                                .used(&d.device, d.gamepad, s.settings.device_card, now);
                            outs.extend(mapper.feed(d, &s.settings.device_maps, now));
                        }
                        outs.extend(mapper.tick(now));
                    }
                    if !devs.is_empty() || !outs.is_empty() {
                        dirty = true;
                        ui.active();
                    }
                    let waiting = s.devices.waiting;
                    let held_now = (shift, alt, ctrl);
                    let key = |items: &mut Vec<Result<InputEvent, touch::Out>>,
                               s: &mut State,
                               action: &str,
                               pressed: bool| {
                        if action == crate::devices::map::SHOW_MAP {
                            if pressed {
                                s.devices.card_pinned = !s.devices.card_pinned;
                            }
                            return;
                        }
                        let Some((name, c, sh, al)) =
                            crate::devices::map::key_for(&s.settings.keys, action)
                        else {
                            return;
                        };
                        let mods = krayumi_window::Mods {
                            shift: sh,
                            ctrl: c,
                            alt: al,
                            logo: false,
                            caps_lock: false,
                        };
                        items.push(Ok(InputEvent::Key(krayumi_window::KeyEvent {
                            keysym: 0,
                            name,
                            text: None,
                            pressed,
                            mods,
                            code: 0,
                            time_ms: (krayumi_window::clock::now_ns() / 1_000_000) as u32,
                        })));
                        // (let go: the modifiers as they really are again)
                        if !pressed {
                            items.push(Ok(InputEvent::Mods(krayumi_window::Mods {
                                shift: held_now.0,
                                alt: held_now.1,
                                ctrl: held_now.2,
                                logo: false,
                                caps_lock: false,
                            })));
                        }
                    };
                    for o in outs {
                        use crate::devices::map::Out;
                        match o {
                            Out::Seen {
                                device,
                                gamepad,
                                control,
                            } => {
                                crate::shell::devices_ui::seen(&mut s, &device, gamepad, &control);
                            }
                            _ if waiting => {}
                            Out::Key { action, pressed } => {
                                key(&mut items, &mut s, &action, pressed)
                            }
                            Out::Tap { action } => {
                                key(&mut items, &mut s, &action, true);
                                key(&mut items, &mut s, &action, false);
                            }
                            // a remote's dial turned to another mode: said on its card
                            Out::Mode { device, mode } => {
                                s.devices.dial_mode = Some((device, mode.to_string()));
                                s.devices.card_until =
                                    Some(now + std::time::Duration::from_secs(2));
                            }
                        }
                    }
                    // the gallery's files dragged out of the window: the system's drag
                    if let Some(paths) = s.gallery.drag_out.take() {
                        win.start_file_drag(&paths);
                    }
                    // the quick ring's actions: pressed as their keys
                    for action in std::mem::take(&mut s.key_taps) {
                        key(&mut items, &mut s, action, true);
                        key(&mut items, &mut s, action, false);
                    }
                }
                for item in items {
                    // the on-screen Shift (#1163): as if the key were held while it's on
                    if s.tooling.touch_shift != touch_shift_applied {
                        shift = key_shift || s.tooling.touch_shift;
                        touch_shift_applied = s.tooling.touch_shift;
                        s.tooling.shift = shift;
                    }
                    let ev = match item {
                        Ok(ev) => ev,
                        Err(g) => {
                            dirty = true;
                            last_input = std::time::Instant::now();
                            ui.active();
                            match g {
                                touch::Out::View {
                                    at,
                                    pan,
                                    zoom,
                                    turn,
                                } => {
                                    s.view.pan_by(pan.0, pan.1);
                                    s.view.zoom_at(cr, at, zoom);
                                    s.view.rotate_about(cr, at, turn);
                                    view_moved = true;
                                }
                                touch::Out::Drop => {
                                    if matches!(drag, Drag::Engine) {
                                        if let Some(e) = &mut eng {
                                            e.abandon_stroke();
                                        }
                                        drag = Drag::None;
                                    } else {
                                        ui.pointer_left();
                                    }
                                }
                                touch::Out::Undo => s.actions.push(Action::Undo),
                                touch::Out::Redo => s.actions.push(Action::Redo),
                                touch::Out::Gesture(g, at) => {
                                    if let Some(act) = gestures::action_of(&s.settings, g) {
                                        tour::did(&mut s, format!("gesture:{}", g.key()));
                                        match gestures::run(&act) {
                                            gestures::Run::Ring => {
                                                ui.pointer_moved(at.0, at.1);
                                                ui.pointer_context();
                                            }
                                            gestures::Run::Pick => {
                                                if let Some(e) = &mut eng {
                                                    let d = s.view.to_doc(cr, at.0, at.1);
                                                    engine::tools::pick_at(e, &mut s, d);
                                                }
                                            }
                                            gestures::Run::ClearLayer => {
                                                s.actions.push(Action::Other("Clear".into()))
                                            }
                                            gestures::Run::Key(k) => s.key_taps.push(k),
                                            gestures::Run::EraserHeld
                                            | gestures::Run::PanHeld
                                            | gestures::Run::Nothing => {}
                                        }
                                    }
                                }
                                touch::Out::Pointer(_) => {}
                            }
                            continue;
                        }
                    };
                    dirty = true;
                    let t = match &ev {
                        InputEvent::Pointer(
                            PointerEvent::Move { time_ms, .. }
                            | PointerEvent::Button { time_ms, .. }
                            | PointerEvent::Scroll { time_ms, .. },
                        ) => Some(*time_ms),
                        InputEvent::Pen(p) => Some(p.time_ms),
                        InputEvent::Key(k) => Some(k.time_ms),
                        _ => None,
                    };
                    if let Some(t) = t {
                        last_input = std::time::Instant::now();
                        ui.active();
                        events += 1;
                        oldest_input.get_or_insert((t, krayumi_window::clock::now_ns()));
                    }
                    // a press here goes to the engine (its tool), not the interface
                    // (or on the reference with "Draw on it": the canvas at that place of it)
                    let ref_here = |x: f64, y: f64, s: &State, ui: &Ui| {
                        refs::press_on(s, ui, x as f32, y as f32).is_some()
                    };
                    let ref_area = |x: f64, y: f64, s: &State, ui: &Ui| {
                        refs::press_on(s, ui, x as f32, y as f32)
                    };
                    // a press on the 3D view's model paints through it
                    let model_here = |x: f64, y: f64, s: &State, ui: &Ui| {
                        if ui.overlay_open() {
                            return None;
                        }
                        engine::paint3d::press_on(s, x as f32, y as f32)
                    };
                    // a light source's handle: it's dragged whatever the tool (the Hand and
                    // Review too, whose presses move the view elsewhere, #1175)
                    let lamp_here = |x: f64, y: f64, s: &State, ui: &Ui| {
                        !s.home.shown
                            && !s.panel.commenting
                            && !ui.over_overlay(x as f32, y as f32)
                            && !s.canvas_ui.iter().any(|r| r.contains(x as f32, y as f32))
                            && cr.contains(x as f32, y as f32)
                            && engine::tools::over_lamp(
                                s,
                                s.view.doc_w as f32,
                                s.view.doc_h as f32,
                                s.view.to_doc(cr, x as f32, y as f32),
                            )
                    };
                    let engine_here = |x: f64, y: f64, s: &State, ui: &Ui| {
                        model_here(x, y, s, ui).is_some()
                            || lamp_here(x, y, s, ui)
                            || (engine::Engine::takes_canvas_input(s)
                                // (the start page over it: its clicks are its own)
                                && !s.home.shown
                                // (a menu open: a press off it, on the canvas, closes it and
                                // draws, #1111; on it, it's the menu's)
                                && !ui.over_overlay(x as f32, y as f32)
                                && !s.canvas_ui.iter().any(|r| r.contains(x as f32, y as f32))
                                && cr.contains(x as f32, y as f32))
                            || ref_here(x, y, s, ui)
                    };
                    // the buttons and pins on the canvas card (Review's Comment, note pins):
                    // a press there is theirs, not the view's
                    let on_canvas_ui = |s: &State, x: f64, y: f64| {
                        s.canvas_ui.iter().any(|r| r.contains(x as f32, y as f32))
                    };
                    // a press here moves the view (the Hand, Space held, the middle button, Review)
                    let view_here = |x: f64, y: f64, s: &State, ui: &Ui| {
                        !s.home.shown
                            && !ui.overlay_open()
                            && !ui.over_overlay(x as f32, y as f32)
                            && cr.contains(x as f32, y as f32)
                    };
                    // drawing together: where the pointer is over the document, for the
                    // others' cursors
                    let pointer_at = |s: &mut State, x: f64, y: f64| {
                        if s.together.live() {
                            s.together.pointer = cr
                                .contains(x as f32, y as f32)
                                .then(|| s.view.to_doc(cr, x as f32, y as f32));
                        }
                    };
                    let sample =
                        |s: &State, x: f64, y: f64, pressure: f32, tilt: (f32, f32), ms: u32| {
                            let (dx, dy) = refs::doc_point(s, cr, x as f32, y as f32);
                            engine::Sample {
                                x: dx,
                                y: dy,
                                pressure,
                                tilt,
                                ms,
                            }
                        };
                    match ev {
                        InputEvent::Pointer(PointerEvent::Move { x, y, time_ms }) => {
                            pointer_at(&mut s, x, y);
                            s.tooling.hovering = false;
                            cursor_at = Some((x as f32, y as f32));
                            cursor_moved = true;
                            match drag {
                                Drag::Zoom(x0, y0, from) => {
                                    let z = view::View::zoom_dragged(
                                        from,
                                        x as f32 - x0,
                                        y as f32 - y0,
                                    );
                                    s.view.zoom_at(cr, (x0, y0), z / s.view.zoom.max(1e-6));
                                    view_moved = true;
                                }
                                Drag::Size(x0, _, from) => {
                                    s.brush_scale = engine::brushes::size_dragged(
                                        from,
                                        x as f32 - x0,
                                        s.settings.max_brush_size,
                                    );
                                }
                                Drag::Engine => {
                                    if let Some(e) = &mut eng {
                                        let p = sample(&s, x, y, 0.5, (0.0, 0.0), time_ms);
                                        // (Shift pressed during a stroke straightens it too)
                                        s.tooling.shift = shift;
                                        // (through the 3D view: off the model it waits; over
                                        // a seam the stroke starts again across it)
                                        engine::paint3d::pointer(
                                            e,
                                            &mut s,
                                            engine::Phase::Move,
                                            p,
                                            (x as f32, y as f32),
                                        );
                                        drew = true;
                                    }
                                }
                                Drag::Pan(lx, ly) => {
                                    s.view.pan_by(x as f32 - lx, y as f32 - ly);
                                    view_moved = true;
                                    drag = Drag::Pan(x as f32, y as f32);
                                }
                                Drag::Rotate(a, from) => {
                                    turn_view(&mut s, cr, (x as f32, y as f32), a, from, shift);
                                    view_moved = true;
                                }
                                Drag::None => ui.pointer_moved(x as f32, y as f32),
                            }
                        }
                        InputEvent::Pointer(PointerEvent::Enter { x, y }) => {
                            cursor_at = Some((x as f32, y as f32));
                            cursor_moved = true;
                            ui.pointer_moved(x as f32, y as f32)
                        }
                        InputEvent::Pointer(PointerEvent::Leave) => {
                            s.together.pointer = None;
                            cursor_at = None;
                            cursor_moved = true;
                            ui.pointer_left()
                        }
                        InputEvent::Pointer(PointerEvent::Button {
                            button: button @ (0x110 | 0x112),
                            pressed,
                            x,
                            y,
                            time_ms,
                        }) => {
                            let middle = button == 0x112;
                            if !middle && guide::catches(&mut s, &ui, x as f32, y as f32, pressed) {
                                // (guide mode: the press shows the control's card instead)
                                dirty = true;
                            } else if pressed
                                && !middle
                                && ctrl
                                && alt
                                && engine::Engine::paints(&s)
                                && engine_here(x, y, &s, &ui)
                            {
                                // Ctrl+Alt+drag: the brush's size, watching its outline
                                drag = Drag::Size(x as f32, y as f32, s.brush_scale);
                            } else if pressed
                                && !middle
                                && zoom_key
                                && view_here(x, y, &s, &ui)
                                && !on_canvas_ui(&s, x, y)
                            {
                                drag = Drag::Zoom(x as f32, y as f32, s.view.zoom);
                            } else if pressed
                                && view_here(x, y, &s, &ui)
                                && !on_canvas_ui(&s, x, y)
                                && (middle
                                    || turn_key
                                    || (moves_view(&s, space)
                                        && (space || !lamp_here(x, y, &s, &ui))))
                            {
                                drag = if (shift && !middle) || (turn_key && !middle) {
                                    rotate_start(&s, cr, (x as f32, y as f32))
                                } else {
                                    Drag::Pan(x as f32, y as f32)
                                };
                            } else if pressed && !middle && engine_here(x, y, &s, &ui) {
                                menus_give_way(&mut ui, &s);
                                s.paint3d.pen_on = model_here(x, y, &s, &ui);
                                s.paint3d.last = s.paint3d.pen_on.and_then(|a| {
                                    engine::paint3d::canvas_point(&s, a, x as f32, y as f32)
                                });
                                s.tooling.refs.pen_on = if s.paint3d.pen_on.is_some() {
                                    None
                                } else {
                                    ref_area(x, y, &s, &ui)
                                };
                                if let Some(e) = &mut eng {
                                    let p = sample(&s, x, y, 0.5, (0.0, 0.0), time_ms);
                                    (s.tooling.shift, s.tooling.alt, s.tooling.ctrl) =
                                        (shift, alt, ctrl);
                                    s.tooling.pen_input = false;
                                    s.tooling.twist = 0.0;
                                    // (a card open over the canvas goes away as the stroke
                                    // starts: the same tap draws)
                                    corner_cards::close();
                                    e.pointer(&mut s, engine::Phase::Down, p);
                                    drew = true;
                                    drag = Drag::Engine;
                                }
                            } else if !pressed && drag != Drag::None {
                                if drag == Drag::Engine
                                    && let Some(e) = &mut eng
                                {
                                    let p = sample(&s, x, y, 0.5, (0.0, 0.0), time_ms);
                                    e.pointer(&mut s, engine::Phase::Up, p);
                                    touch_shift_done(&mut s);
                                }
                                drag = Drag::None;
                            } else if !middle {
                                ui.pointer_moved(x as f32, y as f32);
                                ui.pointer_button(pressed);
                            }
                        }
                        InputEvent::Pointer(PointerEvent::Button {
                            button: 0x111,
                            pressed,
                            x,
                            y,
                            ..
                        }) => {
                            if pressed
                                && alt
                                && engine::Engine::paints(&s)
                                && engine_here(x, y, &s, &ui)
                            {
                                // Alt + right-drag: the brush's size, as Ctrl+Alt + drag
                                drag = Drag::Size(x as f32, y as f32, s.brush_scale);
                            } else if !pressed && matches!(drag, Drag::Size(..)) {
                                drag = Drag::None;
                            } else if pressed {
                                ui.pointer_moved(x as f32, y as f32);
                                ui.pointer_context();
                            }
                        }
                        // a touchpad pinch (#1107): zooms by its fingers, turns as they turn
                        // and moves as they move, about the pointer, over the drawing
                        InputEvent::Pointer(PointerEvent::Pinch {
                            phase,
                            dx,
                            dy,
                            scale,
                            rotation,
                            x,
                            y,
                        }) => {
                            use krayumi_window::PinchPhase;
                            match phase {
                                PinchPhase::Begin => pinch_scale = 1.0,
                                PinchPhase::End => pinch_scale = 1.0,
                                PinchPhase::Update
                                    if view_here(x, y, &s, &ui) && !on_canvas_ui(&s, x, y) =>
                                {
                                    let at = (x as f32, y as f32);
                                    let factor = (scale / pinch_scale.max(1e-3)) as f32;
                                    pinch_scale = scale;
                                    s.view.glide = None;
                                    if (factor - 1.0).abs() > 1e-4 {
                                        s.view.zoom_at(cr, at, factor);
                                    }
                                    if rotation.abs() > 1e-4 {
                                        s.view.rotate_about(cr, at, (rotation as f32).to_radians());
                                    }
                                    s.view.pan_by(dx as f32, dy as f32);
                                    view_moved = true;
                                    tour::did(&mut s, "gesture:touchpad-pinch");
                                }
                                PinchPhase::Update => pinch_scale = scale,
                            }
                        }
                        InputEvent::Pointer(PointerEvent::Scroll {
                            dx,
                            dy,
                            x,
                            y,
                            wheel,
                            ..
                        }) => {
                            // over the drawing the wheel moves the view, or zooms (Settings;
                            // Ctrl zooms either way: a touchpad's pinch too); the interface's
                            // scroll areas take it everywhere else
                            if view_here(x, y, &s, &ui) && !on_canvas_ui(&s, x, y) {
                                let set = &s.settings;
                                if set.wheel == crate::settings::Wheel::Zoom || ctrl {
                                    let steps = if wheel { dy / 10.0 } else { dy / 40.0 };
                                    let factor = 1.2f32.powf(-steps as f32 * set.zoom_speed);
                                    let at = if set.zoom_to_pointer {
                                        (x as f32, y as f32)
                                    } else {
                                        (cr.x + cr.w / 2.0, cr.y + cr.h / 2.0)
                                    };
                                    // (a mouse wheel's steps glide with smooth zoom; a
                                    // touchpad's pinch follows the fingers)
                                    if set.smooth_zoom && wheel {
                                        s.view.zoom_glide(cr, at, factor);
                                    } else {
                                        s.view.glide = None;
                                        s.view.zoom_at(cr, at, factor);
                                    }
                                } else {
                                    s.view.pan_by(-dx as f32, -dy as f32);
                                }
                                view_moved = true;
                            } else {
                                ui.pointer_moved(x as f32, y as f32);
                                // (a wheel's notch is 15 px: lists move four times that,
                                // gliding; a touchpad's own distance as it is)
                                ui.scrolled(dy as f32 * if wheel { 4.0 } else { 1.0 });
                            }
                        }
                        InputEvent::Pen(p) => {
                            // the eraser end as Settings says: an XP-Pen's second side
                            // button often comes as an eraser (Auto: a side button there)
                            let mut p = p;
                            let as_button = devices_ui::eraser_is_button(
                                &s.settings.pen_eraser_end,
                                &s.devices.tablets,
                            );
                            if as_button && p.tool == krayumi_window::PenTool::Eraser {
                                p.tool = krayumi_window::PenTool::Pen;
                                p.buttons |= 2;
                            }
                            // (the Pen test, while it's up, reads every reading)
                            if let Some(t) = &mut s.pen_test {
                                let now = (krayumi_window::clock::now_ns() / 1_000_000) as u32;
                                t.record(&p, now);
                                dirty = true;
                            }
                            // calibrating the pen (#1131): a press is a tap on a target
                            if s.pen_calibrate.is_some() {
                                if p.phase == PenPhase::Down {
                                    // (the targets are over the canvas's whole area, as drawn)
                                    pen_calibrate::tap(
                                        &mut s,
                                        cr,
                                        p.sample.x as f32,
                                        p.sample.y as f32,
                                    );
                                }
                                dirty = true;
                                continue;
                            }
                            // (the calibration's offset: where the pen's tip really is)
                            let off = s.settings.pen_offset;
                            let (x, y) = (p.sample.x + off[0] as f64, p.sample.y + off[1] as f64);
                            // (what the pen sends, for the log: a stroke with no pressure,
                            // and the first stroke's range, once a run)
                            match p.phase {
                                PenPhase::Down => pen_stroke = (p.sample.pressure, 1),
                                PenPhase::Move => {
                                    pen_stroke.0 = pen_stroke.0.max(p.sample.pressure);
                                    pen_stroke.1 += 1;
                                }
                                PenPhase::Up if pen_stroke.1 > 8 => {
                                    let (most, n) = pen_stroke;
                                    if most <= 0.001 && !pen_logged.0 {
                                        pen_logged.0 = true;
                                        crate::applog::warn(format!(
                                            "pen: a stroke of {n} samples came with no pressure \
                                             ({:?}, pressure in Settings {})",
                                            p.tool, s.settings.pen_pressure
                                        ));
                                    } else if !pen_logged.1 {
                                        pen_logged.1 = true;
                                        crate::applog::info(format!(
                                            "pen: first stroke, {n} samples, pressure up to {most:.3} \
                                             ({:?})",
                                            p.tool
                                        ));
                                    }
                                }
                                _ => {}
                            }
                            // the pen's twist (pens that read it turn a flat tip with it)
                            s.tooling.twist = if s.settings.pen_pressure {
                                p.sample.rotation
                            } else {
                                0.0
                            };
                            // the pen's eraser end: the Eraser (its own brush and size) while
                            // it's the end near the tablet, the tool before when turned back
                            // (not in the middle of a stroke)
                            if drag == Drag::None {
                                let eraser_end = p.tool == krayumi_window::PenTool::Eraser;
                                dirty |= pen_end(&mut s.tool, &mut flipped_from, eraser_end);
                            }
                            pointer_at(&mut s, x, y);
                            cursor_at =
                                (p.phase != PenPhase::Leave).then_some((x as f32, y as f32));
                            cursor_moved = true;
                            // (Settings: the pen's pressure and tilt can be left out)
                            // (through Pen feel's curve, as the current app's `pressureOf`)
                            let (tilt, pressure) = if s.settings.pen_pressure {
                                (
                                    (p.sample.tilt_x / 90.0, p.sample.tilt_y / 90.0),
                                    {
                                        engine::brushes::LAST_PEN_PRESSURE.store(
                                            p.sample.pressure.to_bits(),
                                            std::sync::atomic::Ordering::Relaxed,
                                        );
                                        engine::brushes::pressure_of(p.sample.pressure, &s.settings)
                                    },
                                )
                            } else {
                                ((0.0, 0.0), 0.5)
                            };
                            // hovering: the outline shows the next dab, at the pressure the pen's
                            // been drawing with lately
                            s.tooling.hovering = matches!(p.phase, PenPhase::Hover | PenPhase::Enter);
                            if p.phase == PenPhase::Move && pressure > 0.02 {
                                let u = &mut s.tooling.usual_pressure;
                                *u += (pressure - *u) * 0.02;
                            }
                            // the side buttons while hovering: a press opens the quick ring at
                            // the pen (over the canvas); let go after moving out to a button
                            // or a brush, that's picked (a flick), else the ring stays to tap
                            let newly = p.buttons & !pen_buttons;
                            let let_go = pen_buttons & !p.buttons;
                            pen_buttons = p.buttons;
                            // (Settings' live test of the pen's buttons, #1162)
                            gestures::pen_seen(p.buttons, newly);
                            // each button's action (Settings): the ring's buttons open it
                            // while hovering; the eraser and eyedropper are held; any other
                            // runs once when pressed
                            let runs = [
                                gestures::run(&gestures::pen_action(&s.settings, 0)),
                                gestures::run(&gestures::pen_action(&s.settings, 1)),
                            ];
                            let mask_of = |want: &dyn Fn(&gestures::Run) -> bool| {
                                (0..2).filter(|k| want(&runs[*k])).fold(0u32, |m, k| m | (1 << k))
                            };
                            let ring_bits = mask_of(&|r| matches!(r, gestures::Run::Ring));
                            let held_bits =
                                mask_of(&|r| matches!(r, gestures::Run::EraserHeld | gestures::Run::Pick));
                            // (held: the pen moves the canvas, as Space held, #1162)
                            let pan_bits = mask_of(&|r| matches!(r, gestures::Run::PanHeld));
                            let pen_pans = p.buttons & pan_bits != 0;
                            // held: the eraser or the eyedropper while it's down
                            if newly & held_bits != 0 && held_tool.is_none() {
                                let k = (newly & held_bits).trailing_zeros() as usize;
                                held_tool = Some(s.tool);
                                s.tool = if runs[k] == gestures::Run::EraserHeld {
                                    crate::state::Tool::Eraser
                                } else {
                                    crate::state::Tool::Eyedropper
                                };
                                let what = format!("pen:{}", gestures::pen_action(&s.settings, k));
                                tour::did(&mut s, what);
                                dirty = true;
                            }
                            if let_go & held_bits != 0
                                && p.buttons & held_bits == 0
                                && let Some(t) = held_tool.take()
                            {
                                s.tool = t;
                                dirty = true;
                            }
                            if matches!(p.phase, PenPhase::Hover | PenPhase::Enter) {
                                let (fx, fy) = (x as f32, y as f32);
                                // any other action: once, when pressed
                                for k in 0..2 {
                                    if newly & (1 << k) != 0
                                        && let gestures::Run::Key(id) = runs[k]
                                    {
                                        s.key_taps.push(id);
                                        tour::did(&mut s, format!("pen:{id}"));
                                    } else if newly & (1 << k) != 0
                                        && runs[k] == gestures::Run::ClearLayer
                                    {
                                        s.actions.push(Action::Other("Clear".into()));
                                    }
                                }
                                if newly & ring_bits != 0 && cr.contains(fx, fy) && !ui.overlay_open() {
                                    ui.pointer_moved(fx, fy);
                                    ui.pointer_context();
                                    ring_by_button = Some((fx, fy));
                                    dirty = true;
                                } else if let_go & ring_bits != 0
                                    && let Some(o) = ring_by_button.take()
                                    && (fx - o.0).hypot(fy - o.1) > 40.0
                                {
                                    s.ring_flick = Some((fx, fy));
                                    dirty = true;
                                }
                            }
                            if p.phase == PenPhase::Leave {
                                ring_by_button = None;
                            }
                            // (a button held for the eraser or eyedropper still draws)
                            let down = p.phase == PenPhase::Down
                                && p.buttons & !(held_bits | pan_bits) == 0;
                            let up = matches!(p.phase, PenPhase::Up | PenPhase::Leave);
                            if (down || up)
                                && drag == Drag::None
                                && guide::catches(&mut s, &ui, x as f32, y as f32, down)
                            {
                                // (guide mode: the pen's press shows the control's card)
                                dirty = true;
                                continue;
                            }
                            if down
                                && ctrl
                                && alt
                                && engine::Engine::paints(&s)
                                && engine_here(x, y, &s, &ui)
                            {
                                drag = Drag::Size(x as f32, y as f32, s.brush_scale);
                            } else if down
                                && zoom_key
                                && view_here(x, y, &s, &ui)
                                && !on_canvas_ui(&s, x, y)
                            {
                                drag = Drag::Zoom(x as f32, y as f32, s.view.zoom);
                            } else if down
                                && view_here(x, y, &s, &ui)
                                && (turn_key
                                    || pen_pans
                                    || (moves_view(&s, space)
                                        && (space || !lamp_here(x, y, &s, &ui))))
                                && !on_canvas_ui(&s, x, y)
                            {
                                // (the turn key held, or Space and Shift: the view turns)
                                drag = if turn_key || (space && shift) {
                                    rotate_start(&s, cr, (x as f32, y as f32))
                                } else {
                                    Drag::Pan(x as f32, y as f32)
                                };
                            } else if down && engine_here(x, y, &s, &ui) {
                                menus_give_way(&mut ui, &s);
                                s.paint3d.pen_on = model_here(x, y, &s, &ui);
                                s.paint3d.last = s.paint3d.pen_on.and_then(|a| {
                                    engine::paint3d::canvas_point(&s, a, x as f32, y as f32)
                                });
                                s.tooling.refs.pen_on = if s.paint3d.pen_on.is_some() {
                                    None
                                } else {
                                    ref_area(x, y, &s, &ui)
                                };
                                drag = Drag::Engine;
                            }
                            match (drag, p.phase) {
                                (
                                    Drag::Engine,
                                    PenPhase::Down
                                    | PenPhase::Move
                                    | PenPhase::Up
                                    | PenPhase::Leave,
                                ) => {
                                    if let Some(e) = &mut eng {
                                        let phase = match p.phase {
                                            PenPhase::Down => engine::Phase::Down,
                                            PenPhase::Move => engine::Phase::Move,
                                            _ => engine::Phase::Up,
                                        };
                                        let smp = sample(&s, x, y, pressure, tilt, p.time_ms);
                                        if phase == engine::Phase::Down {
                                            // (the pen on the canvas: a card open goes away
                                            // and the stroke starts, as a click's does)
                                            corner_cards::close();
                                            (s.tooling.shift, s.tooling.alt, s.tooling.ctrl) =
                                                (shift, alt, ctrl);
                                            s.tooling.pen_input = true;
                                        } else {
                                            // (Shift pressed during a stroke straightens it)
                                            s.tooling.shift = shift;
                                        }
                                        engine::paint3d::pointer(
                                            e,
                                            &mut s,
                                            phase,
                                            smp,
                                            (x as f32, y as f32),
                                        );
                                        drew = true;
                                    }
                                    if matches!(p.phase, PenPhase::Up | PenPhase::Leave) {
                                        drag = Drag::None;
                                        touch_shift_done(&mut s);
                                    }
                                }
                                (Drag::Pan(lx, ly), PenPhase::Move) => {
                                    s.view.pan_by(x as f32 - lx, y as f32 - ly);
                                    view_moved = true;
                                    drag = Drag::Pan(x as f32, y as f32);
                                }
                                (Drag::Pan(..), PenPhase::Up | PenPhase::Leave) => {
                                    drag = Drag::None
                                }
                                (Drag::Pan(..), PenPhase::Down) => {}
                                (Drag::Rotate(a, from), PenPhase::Move) => {
                                    turn_view(&mut s, cr, (x as f32, y as f32), a, from, shift);
                                    view_moved = true;
                                }
                                (Drag::Rotate(..), PenPhase::Up | PenPhase::Leave) => {
                                    drag = Drag::None
                                }
                                (Drag::Rotate(..), PenPhase::Down) => {}
                                (Drag::Size(x0, _, from), PenPhase::Move) => {
                                    s.brush_scale = engine::brushes::size_dragged(
                                        from,
                                        x as f32 - x0,
                                        s.settings.max_brush_size,
                                    );
                                }
                                (Drag::Size(..), PenPhase::Up | PenPhase::Leave) => {
                                    drag = Drag::None
                                }
                                (Drag::Size(..), PenPhase::Down) => {}
                                (Drag::Zoom(x0, y0, from), PenPhase::Move) => {
                                    let z = view::View::zoom_dragged(
                                        from,
                                        x as f32 - x0,
                                        y as f32 - y0,
                                    );
                                    s.view.zoom_at(cr, (x0, y0), z / s.view.zoom.max(1e-6));
                                    view_moved = true;
                                }
                                (Drag::Zoom(..), PenPhase::Up | PenPhase::Leave) => {
                                    drag = Drag::None
                                }
                                (Drag::Zoom(..), PenPhase::Down) => {}
                                _ => {
                                    // the interface: the pen's side button right-clicks
                                    ui.pointer_moved(x as f32, y as f32);
                                    match p.phase {
                                        PenPhase::Down if p.buttons & 1 != 0 => {
                                            ui.pointer_context()
                                        }
                                        PenPhase::Down => ui.pointer_button(true),
                                        PenPhase::Up => ui.pointer_button(false),
                                        PenPhase::Leave => ui.pointer_left(),
                                        _ => {}
                                    }
                                }
                            }
                        }
                        InputEvent::Key(mut k) => {
                            // (local builds with devtools: F12 shows the timings overlay)
                            #[cfg(feature = "devtools")]
                            if k.name == "F12" {
                                // (once a press: a held key's repeats don't flicker it)
                                if crate::devtools::f12(k.pressed) {
                                    dirty = true;
                                }
                                continue;
                            }
                            // the modifiers held, before anything can take the key (Settings
                            // waiting for a shortcut took Shift's release, and Shift stayed
                            // held: every stroke a straight line from the last one)
                            (shift, alt, ctrl) =
                                held_after_key((shift, alt, ctrl), &k.name, k.pressed, k.mods);
                            key_shift = shift;
                            shift = shift || s.tooling.touch_shift;
                            // (a selection tool's +/− badge follows the keys: a frame for it)
                            if canvas::selecting(&s) {
                                cursor_moved = true;
                            }
                            if !ctrl {
                                undo_hold = None;
                            }
                            // (Shift pressed or let go with the pen held still: the stroke
                            // knows now, not at its next move; a snapped shape goes perfect)
                            if s.tooling.shift != shift {
                                s.tooling.shift = shift;
                                if let Some(e) = &mut eng
                                    && e.shift_changed(&mut s)
                                {
                                    dirty = true;
                                }
                            }
                            // Settings' shortcut being changed, and the keymap
                            match shortcuts::route(
                                &mut s,
                                ui.typing(),
                                &k.name,
                                k.pressed,
                                (k.mods.ctrl, k.mods.shift, k.mods.alt),
                            ) {
                                shortcuts::Routed::Gone => continue,
                                shortcuts::Routed::As(e) => {
                                    k.name = e.name.into();
                                    k.mods.ctrl = e.ctrl;
                                    k.mods.shift = e.shift;
                                    k.mods.alt = e.alt;
                                    k.text = None;
                                }
                                shortcuts::Routed::Same => {}
                            }
                            if k.name == "space"
                                && !ui.typing()
                                && !(k.pressed && (k.mods.shift || k.mods.ctrl))
                            {
                                space = k.pressed;
                            }
                            // the turn key: held, a drag with the mouse or the pen turns the
                            // view (its usual key, after the keymap's routing)
                            if k.name.eq_ignore_ascii_case(shortcuts::TURN_KEY)
                                && !ui.typing()
                                && !k.mods.ctrl
                                && !k.mods.alt
                            {
                                turn_key = k.pressed;
                                cursor_moved = true;
                            }
                            // Z held: a drag with the mouse or the pen zooms (not while
                            // typing, not with Ctrl or Alt: Ctrl+Z is Undo)
                            // (let go of, it's off whatever else is held)
                            if k.name.eq_ignore_ascii_case("z")
                                && (!k.pressed || (!ui.typing() && !k.mods.ctrl && !k.mods.alt))
                            {
                                zoom_key = k.pressed;
                                cursor_moved = true;
                            }
                            // flipping, as animators flip paper: R held (Shift+R: the keys and
                            // breakdowns); let go, back (not while typing, not with Ctrl or Alt)
                            if k.name.eq_ignore_ascii_case("r")
                                && !ui.typing()
                                && !k.mods.ctrl
                                && !k.mods.alt
                            {
                                if k.pressed && !flip_held {
                                    flip_held = true;
                                    s.actions.push(Action::Other(
                                        if k.mods.shift {
                                            engine::frames::ops::FLIP_KEYS
                                        } else {
                                            engine::frames::ops::FLIP
                                        }
                                        .into(),
                                    ));
                                } else if !k.pressed && flip_held {
                                    flip_held = false;
                                    s.actions
                                        .push(Action::Other(engine::frames::ops::FLIP_END.into()));
                                }
                                continue;
                            }
                            // the pose mannequin popped out or clicked last: Ctrl+Z, Ctrl+Shift+Z
                            // and Ctrl+Y undo and redo its pose, not the drawing
                            if k.pressed
                                && !ui.typing()
                                && k.mods.ctrl
                                && !k.mods.alt
                                && (k.name.eq_ignore_ascii_case("z")
                                    || k.name.eq_ignore_ascii_case("y"))
                                && engine::mannequin::has_keys(&s)
                            {
                                let redo = k.mods.shift || k.name.eq_ignore_ascii_case("y");
                                s.actions.push(Action::Other(
                                    if redo {
                                        engine::mannequin::REDO_OP
                                    } else {
                                        engine::mannequin::UNDO_OP
                                    }
                                    .into(),
                                ));
                                dirty = true;
                                continue;
                            }
                            // Ctrl+Z: undo; held, after a moment it keeps undoing (let go: it
                            // stops; Ctrl+Shift+Z is Redo)
                            if k.name.eq_ignore_ascii_case("z")
                                && !ui.typing()
                                && k.mods.ctrl
                                && !k.mods.shift
                                && !k.mods.alt
                            {
                                if k.pressed {
                                    if undo_hold.is_none() {
                                        s.actions.push(Action::Undo);
                                        let now = std::time::Instant::now();
                                        undo_hold = Some((now, now));
                                    }
                                    continue;
                                }
                                undo_hold = None;
                                continue;
                            }
                            if k.name.eq_ignore_ascii_case("z") && !k.pressed {
                                undo_hold = None;
                            }
                            // ] and [: the brush (or eraser) bigger or smaller; held, after a
                            // moment it keeps going (let go: it stops)
                            if (k.name == "bracketright" || k.name == "bracketleft")
                                && !ui.typing()
                                && !k.mods.ctrl
                                && !k.mods.alt
                            {
                                let bigger = k.name == "bracketright";
                                if k.pressed {
                                    if size_hold.is_none_or(|h| h.0 != bigger) {
                                        s.brush_scale = engine::brushes::size_step(
                                            s.brush_scale,
                                            bigger,
                                            s.settings.max_brush_size,
                                        );
                                        let now = std::time::Instant::now();
                                        size_hold = Some((bigger, now, now));
                                        dirty = true;
                                    }
                                } else if size_hold.is_some_and(|h| h.0 == bigger) {
                                    size_hold = None;
                                }
                                continue;
                            }
                            if !k.pressed {
                                continue;
                            }
                            // pasting into a text field: the system's clipboard (it comes as
                            // a paste a moment later)
                            if k.mods.ctrl && k.name.eq_ignore_ascii_case("v") && ui.typing() {
                                win.request_paste();
                                continue;
                            }
                            // Ctrl+V with another app's picture on the clipboard: it's pasted
                            // as a new layer (as the current app's paste)
                            if k.mods.ctrl
                                && !k.mods.shift
                                && k.name.eq_ignore_ascii_case("v")
                                && win.clipboard_has_picture()
                                && win.request_picture()
                            {
                                continue;
                            }
                            if k.mods.ctrl && k.name.eq_ignore_ascii_case("z") {
                                s.actions.push(if k.mods.shift {
                                    Action::Redo
                                } else {
                                    Action::Undo
                                });
                            }
                            ui.key(krayumi_ui::ui::Key {
                                name: k.name.clone(),
                                text: k.text.clone(),
                                ctrl: k.mods.ctrl,
                                shift: k.mods.shift,
                                alt: k.mods.alt,
                            });
                        }
                        InputEvent::PastePicture(bytes) if s.board.open => {
                            if let Err(why) =
                                moodboard_ui::take_picture(&mut s, "Pasted picture.png", bytes)
                            {
                                s.project.note = why;
                            }
                        }
                        InputEvent::PastePicture(bytes) => {
                            if let Some(e) = &mut eng {
                                engine::files::import_bytes(e, bytes);
                            }
                        }
                        InputEvent::Dropped { paths, .. }
                            if moodboard_ui::dropped(&mut s, &paths) => {}
                        InputEvent::Dropped { paths, .. } => {
                            if let Some(e) = &mut eng
                                && !engine::files::dropped(e, &mut s, paths)
                            {
                                s.project.note =
                                    "Drop a picture, a PDF, a GIF, a project or brush files here.".into();
                            }
                        }
                        // the modifiers as the compositor has them (after a modifier key,
                        // and on getting the keyboard back): the word that counts
                        InputEvent::Mods(m) => {
                            (shift, alt, ctrl) = (m.shift, m.alt, m.ctrl);
                            key_shift = shift;
                            shift = shift || s.tooling.touch_shift;
                            if !ctrl {
                                undo_hold = None;
                            }
                            if s.tooling.shift != shift {
                                s.tooling.shift = shift;
                                if let Some(e) = &mut eng
                                    && e.shift_changed(&mut s)
                                {
                                    dirty = true;
                                }
                            }
                        }
                        // the window lost the keyboard: keys let go elsewhere (Alt+Tab) never
                        // come here, so none counts as held any more (a stuck Alt made every
                        // eraser press pick the paper's white instead of erasing)
                        InputEvent::Focus(false) => {
                            has_focus = false;
                            s.xp.clock
                                .focus(crate::shell::engine::drawtime::clock(), false);
                            a11y.focused(false);
                            mapper.release();
                            (shift, alt, ctrl, space) = (false, false, false, false);
                            key_shift = shift;
                            shift = shift || s.tooling.touch_shift;
                            turn_key = false;
                            zoom_key = false;
                            undo_hold = None;
                            size_hold = None;
                            (s.tooling.shift, s.tooling.alt, s.tooling.ctrl) =
                                (false, false, false);
                        }
                        InputEvent::Focus(true) => {
                            has_focus = true;
                            s.xp.clock
                                .focus(crate::shell::engine::drawtime::clock(), true);
                            a11y.focused(true);
                        }
                        InputEvent::Paste(text) => {
                            // (one line: a code or a name)
                            let line = text.lines().map(str::trim).find(|l| !l.is_empty());
                            if let Some(line) = line {
                                ui.key(krayumi_ui::ui::Key {
                                    name: "paste".into(),
                                    text: Some(line.to_string()),
                                    ctrl: false,
                                    shift: false,
                                    alt: false,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            };
        }
        read_input!();
        // pixels being moved: the GPU shows them where they are now
        if let Some(e) = &eng {
            dirty |= sync_moving(&gpu, e, &mut s, &mut float_tex)?;
        }
        // time: playback
        if s.playing != was_playing {
            (lead_shown, lead) = leads(s.playing);
        }
        if let Some(e) = &mut eng
            && e.tick(&mut s, std::time::Instant::now() + lead)
        {
            dirty = true;
        }
        // the picture's changes go up to the GPU
        if let Some(e) = &mut eng {
            // (the pen's samples since the last frame, to the GPU together)
            e.pen_flush();
            let (up, re) = upload_picture(
                &gpu,
                e,
                &mut s,
                &mut canvas,
                &mut comp_cell.borrow_mut(),
                canvas_rect,
            )?;
            canvas_dirty |= up;
            resized_now |= re;
        }
        for p in win.take_presented() {
            pacer.shown(&p);
            if let Some(r) = recs.iter_mut().rev().find(|r| r.frame == p.frame) {
                r.shown_ns = Some(p.at_ns);
                // (the sound follows the frames as they reach the screen)
                if let Some(e) = &mut eng {
                    e.sound.shown(r.sheet_frame, p.at_ns);
                }
                let delay = p.at_ns.saturating_sub(r.drawn_ns);
                // (one that missed a refresh or two says nothing about the compositor's delay)
                if r.at_once && delay < 2 * pacer.refresh_ns().max(1) {
                    shown_delay.push_back(delay);
                    if shown_delay.len() > 64 {
                        shown_delay.pop_front();
                    }
                }
            }
            presented += 1;
            first_shown.get_or_insert(started.elapsed().as_secs_f64() * 1e3);
        }
        if !cache_saved && started.elapsed() > std::time::Duration::from_secs(30) {
            cache_saved = true;
            gpu.save_pipeline_cache();
        }
        // the brush passes made once a frame is up, between strokes (their shaders take a few
        // hundred milliseconds to build the first time a driver sees them: not on the first
        // press); a new compositor (another document's size) gets them again
        if presented > 0
            && !eng.as_ref().is_some_and(|e| e.is_stroking())
            && let Some(k) = comp_cell.borrow_mut().as_mut()
            && !k.painting_ready()
        {
            let _ = k.prepare_painting(&gpu);
        }
        // Ctrl+Z held: past the first moment, an undo every so often
        if let Some((since, last)) = undo_hold {
            let now = std::time::Instant::now();
            if now >= since + CTRL_Z_HOLD_DELAY && now >= last + UNDO_HOLD_EVERY {
                s.actions.push(Action::Undo);
                undo_hold = Some((since, now));
                dirty = true;
            }
        }
        // ] or [ held: past the first moment, a step every so often
        if let Some((bigger, since, last)) = size_hold {
            let now = std::time::Instant::now();
            if now >= since + UNDO_HOLD_DELAY && now >= last + UNDO_HOLD_EVERY {
                s.brush_scale =
                    engine::brushes::size_step(s.brush_scale, bigger, s.settings.max_brush_size);
                size_hold = Some((bigger, since, now));
                dirty = true;
            }
        }
        // Snap to ink and Shift+click: their marks where the pointer is (only worked out
        // with one of them in use; a change shows)
        if let Some(e) = &mut eng
            && (s.settings.ink_snap
                || s.tooling.shift
                || s.tooling.ink_mark.is_some()
                || s.tooling.line_hover.is_some())
        {
            let before = (s.tooling.ink_mark, s.tooling.line_hover);
            let at = cursor_at
                .filter(|&(x, y)| canvas_rect.contains(x, y))
                .map(|(x, y)| s.view.to_doc(canvas_rect, x, y));
            e.ink_hover(&mut s, at);
            if (s.tooling.ink_mark, s.tooling.line_hover) != before {
                dirty = true;
            }
        }
        if !win.wants_frame() || !(dirty || canvas_dirty) {
            continue;
        }
        // drawn late: just before the refresh it's for, with the newest input
        let now = krayumi_window::clock::now_ns();
        if (view_moved && !drew) || s.playing {
            // only the view moved: drawn at once (drawing late is for the pen's newest
            // sample; for zooming it only risks a missed refresh); playing, the same (frames
            // are made ahead and handed over when due)
            plan = None;
        } else if plan.is_none_or(|p| now > p.target) {
            plan = pacer.plan(now);
        }
        if let Some(p) = plan
            && now < p.draw_at
        {
            krayumi_probe::waiting(|| win.wait_until(p.draw_at))?;
            slept_for = Some(p.draw_at);
            continue;
        }
        // (from when it was meant to start, if it slept till then: waking late under load counts
        // too; a frame drawn because input came after its planned start counts from now: from
        // the planned start, scrubbing at 60 Hz (keys at any moment) had counted most of a
        // refresh, the margin had grown to it, and the pen's first strokes after were drawn a
        // refresh early)
        let woke = krayumi_window::clock::now_ns();
        let asked = win.frame_asked_at();
        let work_from = match plan {
            // (slept until it was due: waking late counts)
            Some(p) if slept_for == Some(p.draw_at) => p.draw_at.max(handed_at).min(woke),
            // (drawn now because input came after the planned start: from now)
            _ => woke,
        };
        slept_for = None;
        // the pen tablets the system knows, looked at every couple of seconds, and Wintab as
        // Settings asks (Windows; #1105, #1130)
        if s.settings.pen_wintab != wintab_asked {
            wintab_asked = s.settings.pen_wintab;
            s.devices.wintab_on = win.set_wintab(wintab_asked);
        }
        // what a screenless tablet covers (Wintab's; on Wayland the compositor's)
        let mapping = crate::shell::devices_ui::tablet_mapping(&s.settings);
        if s.devices.wintab_on && mapping_given != Some(mapping) && win.set_tablet_mapping(mapping)
        {
            mapping_given = Some(mapping);
        } else if !s.devices.wintab_on {
            mapping_given = None;
        }
        if tablets_at.elapsed() >= std::time::Duration::from_secs(2) {
            tablets_at = std::time::Instant::now();
            let now = win.tablets();
            if now != s.devices.tablets {
                for t in now.iter().filter(|t| !s.devices.tablets.contains(t)) {
                    crate::applog::info(format!(
                        "tablet: {} ({:04x}:{:04x}, {})",
                        t.name,
                        t.vid,
                        t.pid,
                        t.brand().unwrap_or("maker not known")
                    ));
                }
                s.devices.tablets = now;
            }
        }
        let (lw, lh) = win.logical_size();
        // (Settings' size of everything: laid out smaller, drawn bigger)
        let k = s.settings.ui_scale;
        ui.scale = win.scale() as f32 * k;
        ui.tooltips = s.settings.tooltips;
        ui.no_keys = s.settings.no_keyboard;
        ui.frosted = !s.settings.reduce_transparency && !s.settings.high_contrast;
        if let Some(d) = system_dark.take() {
            system = d;
        }
        // Settings' accent and surround, over the theme
        let own = |c: &str| (!c.is_empty()).then(|| crate::settings::Onion::rgb(c, 0));
        let mut recoloured =
            krayumi_ui::theme::set_colours(own(&s.settings.accent), own(&s.settings.surround));
        if ui.theme.high_contrast != s.settings.high_contrast {
            krayumi_ui::theme::set_high_contrast(s.settings.high_contrast);
            recoloured = true;
        }
        // a subscriber's colour scheme (S17-T20; the free theme when it ends)
        recoloured |= krayumi_ui::theme::set_scheme(crate::looks::scheme(&s.settings));
        // reduce motion: nothing slides or eases
        ui.reduce_motion = s.settings.reduce_motion;
        ui.smooth_scroll = !s.settings.reduce_motion;
        if dark_theme(&s.settings, system) != dark || recoloured {
            dark = dark_theme(&s.settings, system);
            krayumi_ui::theme::set_dark(dark);
            ui.theme = krayumi_ui::theme::Theme::of(dark);
        }
        let (w, h) = (lw as f32 / k, lh as f32 / k);
        // playing counts as busy: the system's fonts joining (every text laid out and drawn
        // again, ~70 ms at 4K × 20 layers) waits until it stops
        if s.playing {
            ui.active();
        }
        // (the modifier keys held, for clicks: Shift+click picks a range of frames…)
        ui.set_mods(krayumi_ui::ui::Held { shift, ctrl, alt });
        // what assistive technology asked (press, focus, a slider's value); the names it
        // reads are worked out only while it listens (they cost a little each pass)
        ui.a11y_wanted = a11y.listening();
        for (node, q) in a11y.requests() {
            ui.request(node, q);
        }
        let pass_from = krayumi_window::clock::now_ns();
        let first = ui.pass(&mut r, w, h, |f| {
            (mark, canvas_rect) = krayumi_probe::measure("frame.ui", || build(f, &mut s, w, h));
        });
        let mut changed = first;
        let pass_ns = krayumi_window::clock::now_ns().saturating_sub(pass_from);
        dirty = false;
        // what the interface asked for
        if win.take_close_request() {
            s.actions.push(Action::File("Quit".into()));
        }
        // Quit with another tab's project unsaved: that tab first (each asks in turn)
        if s.actions.iter().any(|a| *a == Action::File("Quit".into()))
            && let Some(i) = others
                .iter()
                .position(|o| o.as_ref().is_some_and(|(t, _)| t.project.unsaved))
        {
            s.actions.retain(|a| *a != Action::File("Quit".into()));
            s.tabs.ask = Some(tabs_ui::TabAsk::Show(i));
            s.tabs.note = Some("This project has unsaved changes: save or close it first".into());
        }
        let acted = !s.actions.is_empty();
        let actions_probe = krayumi_probe::span("frame.actions");
        for a in std::mem::take(&mut s.actions) {
            if a == Action::Other(header::FULL_SCREEN.into()) {
                tour::did(&mut s, "act:Full screen");
                full_screen = !(full_screen || win.fullscreen());
                win.set_fullscreen(full_screen.then_some(None));
                continue;
            }
            let quit = a == Action::File("Quit".into());
            let handled = match &mut eng {
                Some(e) => e.apply(&mut s, &a),
                None => false,
            };
            if handled {
                canvas_dirty = true;
                dirty = true;
            } else if quit {
                // (nothing asks first: close)
                s.quit_now = true;
            }
        }
        drop(actions_probe);
        // a frame from a sketchbook put back into it (its tab, then shown)
        if std::mem::take(&mut s.tabs.put_back)
            && let Some(e) = &mut eng
        {
            put_back_frame(e, &mut s, &mut others);
            dirty = true;
        }
        // a layer let go on another tab: a copy of what it shows goes to that project
        if let Some((lid, t)) = s.tabs.send.take()
            && let Some(e) = &mut eng
        {
            send_layer(e, &mut s, &mut others, lid, t);
            dirty = true;
        }
        // a tab asked for (between strokes and moves only)
        if let Some(ask) = s.tabs.ask.take()
            && let Some(e) = eng.take()
        {
            let busy = drag != Drag::None || s.moving.is_some() || s.together.info.is_some();
            let e = if busy {
                if s.together.info.is_some() {
                    s.tabs.note = Some("Tabs wait while drawing together".into());
                }
                e
            } else {
                let made = switch_tab(ask, &mut s, e, &mut others, &mut tab_serial, || {
                    let mut n = engine::Engine::new(view::DOC_W, view::DOC_H);
                    n.together.waker = Some(win.waker());
                    n.together.offline = quit_after.is_some() || stats.is_some();
                    n.together.stats_on = stats.is_some();
                    n.gpu_link = Some(engine::GpuLink {
                        gpu: gpu.clone(),
                        comp: comp_cell.clone(),
                    });
                    n
                });
                if let Some(k) = comp_cell.borrow_mut().as_mut() {
                    k.forget_all();
                }
                s.tabs.kept_copies = others
                    .iter()
                    .flatten()
                    .filter_map(|(o, _)| o.project.recovery.clone())
                    .collect();
                let mut e = made;
                engine::frames::shown_again(&mut e);
                e.tick(&mut s, std::time::Instant::now());
                if let Some(c) = canvas.as_mut()
                    && (c.width, c.height) == (e.painter.width(), e.painter.height())
                {
                    c.upload_all(e.painter.rgba());
                }
                (s.view.doc_w, s.view.doc_h) = (e.painter.width(), e.painter.height());
                canvas_dirty = true;
                dirty = true;
                e
            };
            eng = Some(e);
        }
        tab_names(&mut s, &others);
        if let Some(text) = s.together.copy_out.take() {
            win.set_clipboard(&text);
        }
        if let Some(text) = s.copy_text.take() {
            win.set_clipboard(&text);
        }
        // a picture copied: on the system's clipboard too, as a PNG (other apps paste it)
        if let Some((rgba, w, h)) = s.copy_picture.take()
            && let Some(png) = png_bytes(&rgba, w, h)
        {
            win.set_clipboard_picture(&rgba, w, h, png);
        }
        // the start-up screen: loaded once the engine is made (a project to reopen opened)
        // and the start page's lists are read
        if s.splash.tick(
            eng.is_some() && !s.home.loading(),
            std::time::Instant::now(),
        ) {
            dirty = true;
        }
        // updates: the timer's look, what the updater's thread found, what the card asked
        if let Some(u) = &mut updater {
            u.early_on = s.settings.early_betas;
            u.tick(s.settings.check_updates, &s.settings.skip_version);
            for h in u.heard() {
                update_ui::heard(&mut s, h);
                dirty = true;
                // the start-up screen's status line: what the first check found
                if s.splash.on && s.splash.check == splash::Check::Checking {
                    s.splash.check = match &s.update.now {
                        crate::update::Stage::Offered(o) => splash::Check::Found(o.version.clone()),
                        _ => splash::Check::UpToDate,
                    };
                }
            }
            for ask in std::mem::take(&mut s.update.asks) {
                dirty = true;
                carry_out_update(&mut s, u, ask);
            }
        } else {
            for ask in std::mem::take(&mut s.update.asks) {
                if ask == update_ui::UpdateAsk::Check {
                    s.update.checked = Some("This build doesn't look for updates.".into());
                }
            }
        }
        // the settings: what the interface keeps in its own places follows them, and a
        // change is kept (checks never write them)
        sync_settings(&mut s, &kept);
        if s.settings != kept {
            if !check {
                crate::settings::save(&s.settings);
            }
            kept = s.settings.clone();
            dirty = true;
        }
        // drawing time: kept every half minute while it changes, and at quitting (checks
        // never write it)
        if !check {
            let quitting = s.quit_now;
            s.drawtime
                .save(crate::shell::engine::drawtime::clock(), quitting);
            crate::shell::xp_ui::keep(&mut s, quitting);
            crate::shell::courses_ui::keep(&mut s);
        }
        if std::mem::take(&mut s.quit_now) {
            eprintln!("krayumi: quitting");
            win.close();
            // (closing to start the new version: it starts as this one leaves)
            if s.update.restarting {
                crate::update::start_new();
            }
            break;
        }
        if let Some(e) = &mut eng {
            // (the pen's samples since the last frame, to the GPU together)
            e.pen_flush();
            let (up, re) = upload_picture(
                &gpu,
                e,
                &mut s,
                &mut canvas,
                &mut comp_cell.borrow_mut(),
                canvas_rect,
            )?;
            canvas_dirty |= up;
            resized_now |= re;
        }
        let mut undo_changed = false;
        if let Some(e) = &eng {
            // (while transforming, the box's own steps count too)
            let xf = s.tooling.transform.is_some();
            let now = (
                e.painter.can_undo() || (xf && !s.tooling.xf_past.is_empty()),
                e.painter.can_redo() || (xf && !s.tooling.xf_next.is_empty()),
            );
            if now != (s.can_undo, s.can_redo) {
                (s.can_undo, s.can_redo) = now;
                undo_changed = true;
            }
        }
        // what the actions changed shows in this frame, not the next: the interface again
        // (a tool's box, Undo greyed…), and pixels just lifted
        if acted || undo_changed {
            if let Some(e) = &eng {
                sync_moving(&gpu, e, &mut s, &mut float_tex)?;
            }
            let again = ui.pass(&mut r, w, h, |f| {
                (mark, canvas_rect) = krayumi_probe::measure("frame.ui", || build(f, &mut s, w, h));
            });
            changed = again.or(changed);
            // (the actions this pass asked for wait for the next frame)
            dirty |= !s.actions.is_empty();
        }
        // the interface as it now is, to assistive technology (only while it listens)
        let fresh = a11y.take_fresh();
        if (changed.is_some() || fresh) && a11y.listening() {
            let title = if s.project.name.is_empty() {
                "Krayumi".to_string()
            } else {
                format!("{} — Krayumi", s.project.name)
            };
            a11y.resized(lw as f64, lh as f64);
            a11y.update(&ui, &title, k);
        }
        let (cw, ch) = (s.view.doc_w, s.view.doc_h);
        // the document, made once the card's size is known (the view fits it there)
        let new_canvas = canvas.is_none();
        if new_canvas {
            s.view.reset(canvas_rect);
            let mut e = engine::Engine::new(cw, ch);
            // drawing together: woken by the session's thread; a check never uses a relay
            e.together.waker = Some(win.waker());
            e.together.offline = quit_after.is_some() || stats.is_some();
            e.together.stats_on = stats.is_some();
            e.together.print_invite = true;
            e.together.auto = opts.together.clone();
            if let Some(n) = &opts.name {
                s.together.name = n.clone();
            }
            // set up (layers, drawings) before the first input reaches it; this may open a
            // project (the file named at start), so the picture takes the painter's size
            e.tick(&mut s, std::time::Instant::now());
            let (pw, ph) = (e.painter.width(), e.painter.height());
            if (pw, ph) != (cw, ch) {
                (s.view.doc_w, s.view.doc_h) = (pw, ph);
                s.view.reset(canvas_rect);
            }
            let mut c = Canvas::new(&gpu, pw, ph)?;
            c.set_p3(!e.space().is_srgb());
            c.upload_all(e.painter.rgba());
            canvas = Some(c);
            *comp_cell.borrow_mut() = compositor(&gpu, pw, ph);
            if let Some(k) = comp_cell.borrow_mut().as_mut() {
                k.set_p3_display(!e.space().is_srgb());
            }
            e.gpu_link = Some(engine::GpuLink {
                gpu: gpu.clone(),
                comp: comp_cell.clone(),
            });
            eng = Some(e);
        }
        // a document of another size (a project opened, a new one) whose picture hasn't
        // changed since (no upload went through the check above)
        if let Some(e) = &mut eng {
            // (the pen's samples since the last frame, to the GPU together)
            e.pen_flush();
            let (up, re) = upload_picture(
                &gpu,
                e,
                &mut s,
                &mut canvas,
                &mut comp_cell.borrow_mut(),
                canvas_rect,
            )?;
            canvas_dirty |= up;
            resized_now |= re;
        }
        let resized = std::mem::take(&mut resized_now);
        if resized {
            // the interface (the view's quad) catches up next pass
            dirty = true;
        }
        // (the brush's outline moving is something to show)
        // (the pointer gone off the canvas onto a bar that doesn't change on hover: a frame
        // anyway, or the outline stays at the edge and the system's arrow stays hidden)
        let outline = std::mem::take(&mut cursor_moved)
            && (canvas::wants_cursor(&s, canvas_rect, cursor_at)
                || outline_shown
                || canvas::selecting(&s));
        if changed.is_none() && !new_canvas && !canvas_dirty && !resized && !outline {
            // input that had nothing to show (the pointer moving over the canvas before a
            // stroke) is done with: the next frame's input is what it shows (not counted
            // from the hover before the press, nor making the pacer think it came late)
            if drag == Drag::None {
                (oldest_input, events) = (None, 0);
            }
            continue;
        }
        canvas_dirty = false;
        // a stroke's samples that came while this frame was being made go in it too (they'd
        // wait a whole refresh otherwise); anything else they did shows next frame
        if drag == Drag::Engine {
            win.poll()?;
            // (what it notes for pacing is for the next frame, and reset at present)
            #[allow(unused_assignments)]
            {
                read_input!();
            }
            if let Some(e) = &mut eng {
                // (the pen's samples since the last frame, to the GPU together)
                e.pen_flush();
                let (_, re) = upload_picture(
                    &gpu,
                    e,
                    &mut s,
                    &mut canvas,
                    &mut comp_cell.borrow_mut(),
                    canvas_rect,
                )?;
                resized_now |= re;
            }
        }
        // the brush's outline where the pointer is now (the newest input), and the system's
        // arrow hidden while it shows
        let outline_at = match drag {
            Drag::Size(x, y, _) => Some((x, y)),
            _ => cursor_at,
        };
        // (over the interface on the canvas too: the timeline, its cards and buttons show the
        // system's arrow, never the brush's outline or icon; mid-stroke the outline stays)
        let over_ui = cursor_at.is_some_and(|(x, y)| {
            ui.over_overlay(x, y)
                || (drag != Drag::Engine && s.canvas_ui.iter().any(|r| r.contains(x, y)))
        });
        // (off the paper, on the background round it: the system's arrow too, so it's never
        // lost; what's being dragged keeps its own)
        let off_paper = drag == Drag::None
            && cursor_at.is_some_and(|(x, y)| !canvas::on_paper(&s, canvas_rect, x, y));
        let mut outline_quads = canvas::cursor_quads(
            &s,
            canvas_rect,
            outline_at,
            drag == Drag::Engine,
            space || over_ui || zoom_key || off_paper,
            ui.scale,
        );
        // (a steadied stroke: where its line is heading, under the outline)
        let trail = match (&eng, drag) {
            (Some(e), Drag::Engine) => e.steady_trail(),
            _ => None,
        };
        let mut trail_quads = canvas::steady_preview_quads(&s, canvas_rect, trail, ui.scale);
        // (the pen held at a stroke's end: the hold's ring filling round it, #1128)
        let hold = match (&eng, drag) {
            (Some(e), Drag::Engine) => e.shape_hold_ring(),
            _ => None,
        };
        trail_quads.extend(canvas::hold_ring_quads(&s, canvas_rect, hold, ui.scale));
        // (the line drawn ahead of the pen, a refresh's worth: under the rest)
        let ahead_ms = (pacer.refresh_ns() as f32 / 1e6).min(16.7);
        let tail = match (&eng, drag) {
            (Some(e), Drag::Engine) => e.predicted_tail(ahead_ms),
            _ => None,
        };
        trail_quads.splice(
            0..0,
            canvas::predicted_tail_quads(&s, canvas_rect, tail, ui.scale),
        );
        let select_badge = canvas::select_badge_quads(
            &s,
            canvas_rect,
            cursor_at,
            (shift, alt),
            space || over_ui,
            ui.scale,
        );
        // each other tool's own pointer: a crosshair and its icon, or the hand while Space
        // is held
        // (the hand moves the view from anywhere: it stays a hand off the paper)
        let hand = space || turn_key || zoom_key || s.tool == crate::state::Tool::Hand;
        if !over_ui && (!off_paper || hand) {
            outline_quads.extend(canvas::tool_cursor_quads(
                &s,
                canvas_rect,
                outline_at,
                space || turn_key || zoom_key,
                ui.scale,
            ));
        }
        // (the selection badge isn't the brush's outline: the system's arrow stays)
        let badge_only = outline_quads.is_empty();
        outline_quads.splice(0..0, trail_quads);
        outline_quads.extend(select_badge);
        // a colour being picked: the loupe over the rest
        outline_quads.extend(canvas::loupe_quads(&s, cursor_at, ui.scale));
        // (the left-right arrows over a timeline cel's edge)
        win.set_cursor_resize(ui.resize_cursor());
        // a text field being typed in: the system's on-screen keyboard (#1163)
        win.set_text_input(ui.focused());
        win.set_cursor_hidden(
            !badge_only
                || (drag == Drag::Engine && canvas::wants_cursor(&s, canvas_rect, outline_at)),
        );
        outline_shown = !outline_quads.is_empty();
        // a Display P3 project shown in its wide colours where the window can be (#398):
        // the interface is drawn in P3 numbers then, the canvas as it is
        {
            let want = s.settings.wide_colour && eng.as_ref().is_some_and(|e| !e.space().is_srgb());
            if want != wide_asked || (want && !wide_on && wide_tries < WIDE_TRIES) {
                let on = win.set_p3(&gpu, want);
                wide_tries = if want != wide_asked {
                    0
                } else {
                    wide_tries + 1
                };
                wide_asked = want;
                if on != wide_on {
                    wide_on = on;
                    krayumi_gpu::set_screen_p3(on);
                }
            }
        }
        let gpu_from = krayumi_window::clock::now_ns();
        let img = win.acquire(&gpu)?;
        let on_gpu = eng.as_ref().is_some_and(|e| e.frames.gpu.on);
        let p3 = eng.as_ref().is_some_and(|e| !e.space().is_srgb());
        sync_held(&gpu, &s, p3, &mut held_tex)?;
        let second = match float_tex.as_mut() {
            Some((c, _)) => Some(c),
            None => held_tex.as_mut().map(|(c, _)| c),
        };
        let _draw_probe = krayumi_probe::span("frame.draw");
        r.draw_composited(
            &gpu,
            img,
            ui.theme.paper,
            &with_cursor(ui.shown(), outline_quads),
            canvas.as_mut(),
            second,
            comp_cell.borrow_mut().as_mut().filter(|_| on_gpu),
        )?;
        // (checks: `KRAYUMI_SHOT=<file.png>` keeps the 90th frame as it was drawn, the window
        // seen or not; `KRAYUMI_SHOT_FRAME` picks another)
        shot_frame(&gpu, img, &mut shots);
        // playback: a new frame drawn at once is handed over when due (it was made ahead)
        // (the frame as playback's clock counts it: the scene's while the whole scene plays)
        let play_frame = eng
            .as_ref()
            .map_or(s.frame, |e| engine::frames::play_frame(e, &s));
        let moved_on = s.playing && play_frame != last_sheet_frame;
        let at_once = plan.is_none();
        let mut due_ns = None;
        // how long the frame was held back once made (not part of making it)
        let mut held_ns = 0u64;
        if moved_on && plan.is_none() {
            let made = krayumi_window::clock::now_ns().saturating_sub(work_from);
            play_work.push_back(made);
            if play_work.len() > 48 {
                play_work.pop_front();
            }
            if let Some(due) = eng.as_ref().and_then(engine::frames::play_due) {
                let now = std::time::Instant::now();
                due_ns = Some(if due >= now {
                    krayumi_window::clock::now_ns() + (due - now).as_nanos() as u64
                } else {
                    krayumi_window::clock::now_ns().saturating_sub((now - due).as_nanos() as u64)
                });
                let hold = due.checked_sub(lead_shown).unwrap_or(due);
                let wait = hold.saturating_duration_since(std::time::Instant::now());
                if !wait.is_zero() && wait < std::time::Duration::from_millis(50) {
                    held_ns = wait.as_nanos() as u64;
                    krayumi_probe::waiting(|| std::thread::sleep(wait));
                }
            }
        }
        if !s.playing {
            play_work.clear();
        }
        last_sheet_frame = play_frame;
        // (what to reopen, should the device be lost)
        if reopen.recovery != s.project.recovery || reopen.path != s.project.path {
            reopen.recovery = s.project.recovery.clone();
            reopen.path = s.project.path.clone();
        }
        let frame = krayumi_probe::measure("frame.present", || win.present())?;
        krayumi_probe::frame_end();
        handed_at = krayumi_window::clock::now_ns();
        (view_moved, drew) = (false, false);

        let work_ns = krayumi_window::clock::now_ns()
            .saturating_sub(work_from)
            .saturating_sub(held_ns);
        // where the frame's time went
        let (brush_now, flush_now) = eng.as_ref().map_or((0, 0), |e| (e.brush_ns, e.flush_ns));
        let now_ns = krayumi_window::clock::now_ns();
        let parts = crate::applog::FrameParts {
            work_ms: work_ns as f64 / 1e6,
            wake_ms: woke.saturating_sub(work_from) as f64 / 1e6,
            pass_ms: pass_ns as f64 / 1e6,
            gpu_ms: now_ns.saturating_sub(gpu_from).saturating_sub(held_ns) as f64 / 1e6,
            brush_ms: brush_now.saturating_sub(brush_was) as f64 / 1e6,
            flush_ms: flush_now.saturating_sub(flush_was) as f64 / 1e6,
            latency_ms: oldest_input.map(|(_, at)| now_ns.saturating_sub(at) as f64 / 1e6),
            events,
        };
        (brush_was, flush_was) = (brush_now, flush_now);
        // (only frames input asked for: the startup's say nothing about drawing)
        if events > 0 {
            slow.frame(&parts, pacer.refresh_ns() as f64 / 1e6);
        }
        // (the layers' GPU memory: noted for a lost device, and a shortage kept for later runs)
        if let Some(c) = comp_cell.borrow().as_ref() {
            LAYERS_BYTES.store(c.tiles_bytes(), std::sync::atomic::Ordering::Relaxed);
            if c.memory_short() && !memory_short_noted {
                memory_short_noted = true;
                lower_layers_cap(c.tiles_bytes());
            }
        }
        // (a stroke: counted frame by frame while it's drawn, said in a line as it ends)
        let stroking = drag == Drag::Engine;
        if stroking {
            stroke_lag.frame(&parts);
        } else if stroking_was {
            let by = eng
                .as_ref()
                .map_or_else(String::new, engine::Engine::painted_by);
            stroke_lag.end(s.paint_brush(), s.brush_px(), &by);
        }
        stroking_was = stroking;
        if s.project.note != said_note {
            said_note.clone_from(&s.project.note);
            if said_note.starts_with("Couldn") {
                crate::applog::warn(&said_note);
            }
        }
        pacer.drawn(
            frame,
            plan.take(),
            // (only frames input asked for: the startup's say nothing about drawing)
            (events > 0).then_some(work_ns),
        );
        drawn += 1;
        recs.push(FrameRec {
            frame,
            input: oldest_input.take(),
            events: std::mem::take(&mut events),
            drawn_ns: krayumi_window::clock::now_ns(),
            sheet_frame: play_frame,
            work_ns,
            gpu_ns: krayumi_window::clock::now_ns()
                .saturating_sub(gpu_from)
                .saturating_sub(held_ns),
            held_ns,
            wake_ns: woke.saturating_sub(work_from),
            pass_ns,
            asked_ns: asked as i64 - work_from as i64,
            doc: (s.view.doc_w, s.view.doc_h),
            doc_gen: s.doc_id,
            export: s.export_progress,
            shown_ns: None,
            at_once,
            due_ns,
        });
    }
    // the window's size, for the next start; the settings, written
    if !check {
        let (lw, lh) = win.logical_size();
        if !win.fullscreen() {
            crate::settings::WindowPlace {
                width: lw,
                height: lh,
                maximized: win.maximized(),
            }
            .save();
        }
        crate::settings::flush();
    }
    // (a session in progress ends: the others see this app leave)
    // (each remote edit's shown time: the first frame drawn after it went in)
    let shown_after = |ns: u64| {
        recs.iter()
            .find(|r| r.drawn_ns >= ns)
            .and_then(|r| r.shown_ns)
    };
    let together_stats = eng.as_ref().map_or_else(
        || "null".to_string(),
        |e| engine::together::stats_json(e, &s, &shown_after),
    );
    if let Some(e) = &mut eng {
        engine::together::leave(e, &mut s, None);
    }
    if let (Some(path), Some(e)) = (&opts.save_doc, &mut eng) {
        // (the painter's own picture catches up with what the GPU composited)
        engine::frames::catch_up(e, &s);
        e.painter.flush();
        save_png(path, e.painter.rgba(), s.view.doc_w, s.view.doc_h)?;
    }
    if let Some(path) = stats {
        let v = s.view;
        let opt = |v: Option<u64>| v.map_or("null".into(), |v| v.to_string());
        let frames: Vec<String> = recs
            .iter()
            .map(|r| {
                format!(
                    "{{\"frame\": {}, \"inputMs\": {}, \"receivedNs\": {}, \"events\": {}, \"drawnNs\": {}, \"shownNs\": {}, \"sheetFrame\": {}, \"workNs\": {}, \"gpuNs\": {}, \"wakeNs\": {}, \"passNs\": {}, \"askedNs\": {}, \"doc\": [{}, {}], \"docGen\": {}, \"export\": {}, \"dueNs\": {}, \"heldNs\": {}}}",
                    r.frame,
                    opt(r.input.map(|i| i.0 as u64)),
                    opt(r.input.map(|i| i.1)),
                    r.events,
                    r.drawn_ns,
                    opt(r.shown_ns),
                    r.sheet_frame,
                    r.work_ns,
                    r.gpu_ns,
                    r.wake_ns,
                    r.pass_ns,
                    r.asked_ns,
                    r.doc.0,
                    r.doc.1,
                    r.doc_gen,
                    r.export
                        .map_or("null".to_string(), |(d, n)| format!("[{d}, {n}]")),
                    opt(r.due_ns),
                    r.held_ns
                )
            })
            .collect();
        let layers: Vec<String> = s
            .layers
            .iter()
            .map(|l| {
                format!(
                    "{{\"name\": {:?}, \"visible\": {}, \"locked\": {}}}",
                    l.name, l.visible, l.locked
                )
            })
            .collect();
        let c = canvas_rect;
        // what the sound played (the silent output's buffers, in checks)
        let sound = eng.as_mut().map_or_else(
            || "null".to_string(),
            |e| e.sound.stats_json(s.sound.cut_start, s.fps),
        );
        let gpu_layers = comp_cell.borrow().as_ref().map_or("null".to_string(), |k| {
            format!(
                "{{\"on\": {}, \"gpuMiB\": {:.1}, \"tiles\": {}, \"sources\": {}, \"uploads\": {}}}",
                eng.as_ref().is_some_and(|e| e.frames.gpu.on),
                k.gpu_bytes() as f64 / (1 << 20) as f64,
                k.tiles_held(),
                k.sources_held(),
                k.uploads
            )
        });
        let fonts_joined = ui.fonts_joined.map_or("null".to_string(), |t| {
            format!(
                "{:.1}",
                t.saturating_duration_since(started).as_secs_f64() * 1e3
            )
        });
        let json = format!(
            "{{\"seconds\": {:.3}, \"fontsJoinedMs\": {fonts_joined}, \"gpuLayers\": {gpu_layers}, \"together\": {together_stats}, \"startupToFirstFrameMs\": {}, \"framesDrawn\": {drawn}, \"framesPresented\": {presented}, \"drawingLate\": {}, \"marginMs\": {:.2}, \"framesLate\": {}, \"coolDowns\": {},\n \"view\": {{\"zoom\": {}, \"angle\": {}, \"flip\": {}, \"pan\": [{}, {}], \"docSize\": [{}, {}]}},\n \"canvasRect\": [{}, {}, {}, {}],\n \"state\": {{\"workspace\": {:?}, \"tool\": \"{:?}\", \"activeLayer\": {}, \"frame\": {}, \"playing\": {}, \"colour\": {:?}, \"layers\": [{}]}},\n \"sound\": {},\n \"frames\": [\n  {}\n ]}}\n",
            started.elapsed().as_secs_f64(),
            first_shown.map_or("null".into(), |v| format!("{v:.1}")),
            pacer.drawing_late(),
            pacer.margin_ms(),
            pacer.late,
            pacer.cool_downs,
            v.zoom,
            v.angle,
            v.flip,
            v.pan.0,
            v.pan.1,
            v.doc_w,
            v.doc_h,
            c.x,
            c.y,
            c.w,
            c.h,
            s.workspace.name(),
            s.tool,
            s.active_layer,
            s.frame,
            s.playing,
            s.colour,
            layers.join(", "),
            sound,
            frames.join(",\n  ")
        );
        std::fs::write(path, json)?;
    }
    Ok(())
}

#[cfg(test)]
mod held_keys_tests {
    use super::held_after_key;
    use krayumi_window::Mods;

    fn mods(shift: bool, alt: bool, ctrl: bool) -> Mods {
        Mods {
            shift,
            alt,
            ctrl,
            ..Default::default()
        }
    }

    /// Shift, Alt and Ctrl held: their own keys say so; any other key pressed puts right one
    /// whose release never came (let go in another window, or taken by Settings waiting for
    /// a shortcut); a key let go says nothing.
    #[test]
    fn modifiers_held_come_right_again() {
        let none = mods(false, false, false);
        let mut held = (false, false, false);
        held = held_after_key(held, "Shift_L", true, none);
        assert_eq!(
            held,
            (true, false, false),
            "(its own mods are from before it)"
        );
        held = held_after_key(held, "Alt_L", true, mods(true, false, false));
        held = held_after_key(held, "Control_R", true, mods(true, true, false));
        assert_eq!(held, (true, true, true));
        held = held_after_key(held, "Shift_R", false, mods(true, true, true));
        assert_eq!(held, (false, true, true));
        // the releases of Alt and Ctrl lost: the next key says what's held
        held = held_after_key(held, "b", false, none);
        assert_eq!(held, (false, true, true), "a key let go says nothing");
        held = held_after_key(held, "b", true, none);
        assert_eq!(held, (false, false, false));
        // Shift held while a key is pressed: Shift held
        held = held_after_key(held, "z", true, mods(true, false, false));
        assert_eq!(held, (true, false, false));
    }
}

#[cfg(test)]
mod tab_tests {
    use super::*;
    use crate::shell::engine::{Phase, Sample};
    use tabs_ui::TabAsk;

    fn stroke(e: &mut engine::Engine, s: &mut State, y: f32) {
        let at = |e: &mut engine::Engine, s: &mut State, phase, x: f32, ms| {
            e.pointer(
                s,
                phase,
                Sample {
                    x,
                    y,
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms,
                },
            )
        };
        at(e, s, Phase::Down, 40.0, 0);
        for i in 1..30 {
            at(e, s, Phase::Move, 40.0 + i as f32 * 8.0, i * 8);
        }
        at(e, s, Phase::Up, 280.0, 240);
        e.tick(s, std::time::Instant::now());
    }

    fn painted(e: &mut engine::Engine) -> usize {
        e.painter.flush();
        e.painter.rgba().chunks(4).filter(|p| p[0] < 200).count()
    }

    /// Runs `test` with room for two whole engines and their tabs moved about: more than a
    /// test thread's usual 2 MB of stack in a debug build, where every frame keeps room for
    /// all its locals.
    fn roomy(test: fn()) {
        std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(test)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn two_projects_keep_their_own_drawing_and_undo() {
        roomy(two_projects_keep_their_own_drawing_and_undo_body);
    }

    fn two_projects_keep_their_own_drawing_and_undo_body() {
        let mut s = State::blank(Default::default());
        s.workspace = crate::state::Workspace::Draw;
        let mut e = engine::Engine::new(400, 300);
        e.tick(&mut s, std::time::Instant::now());
        stroke(&mut e, &mut s, 100.0);
        let first = painted(&mut e);
        assert!(first > 0);
        let mut others = vec![None];
        let mut serial = 0;
        // a new tab: the start page, an empty engine; the first project kept aside
        let mut e = switch_tab(TabAsk::New, &mut s, e, &mut others, &mut serial, || {
            engine::Engine::new(400, 300)
        });
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.tabs.at, 1);
        assert_eq!(others.len(), 2);
        assert!(others[0].is_some() && others[1].is_none());
        assert!(s.home.shown, "a new tab starts on the start page");
        assert_ne!(s.doc_id, others[0].as_ref().unwrap().0.doc_id);
        assert_eq!(painted(&mut e), 0, "nothing of the first project");
        // draw in the second, then back to the first: its own picture
        s.home.shown = false;
        s.workspace = crate::state::Workspace::Draw;
        stroke(&mut e, &mut s, 200.0);
        stroke(&mut e, &mut s, 220.0);
        let second = painted(&mut e);
        assert!(second > first);
        let mut e = switch_tab(
            TabAsk::Show(0),
            &mut s,
            e,
            &mut others,
            &mut serial,
            || unreachable!(),
        );
        engine::frames::shown_again(&mut e);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.tabs.at, 0);
        assert_eq!(painted(&mut e), first, "the first project as it was");
        // its own undo: one stroke to take back, and then none left
        e.apply(&mut s, &crate::state::Action::Undo);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(painted(&mut e), 0);
        // the second still has both its strokes
        let mut e = switch_tab(
            TabAsk::Show(1),
            &mut s,
            e,
            &mut others,
            &mut serial,
            || unreachable!(),
        );
        engine::frames::shown_again(&mut e);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(painted(&mut e), second);
        // closing it: the first shows again
        let e = switch_tab(
            TabAsk::Close(1),
            &mut s,
            e,
            &mut others,
            &mut serial,
            || unreachable!(),
        );
        assert_eq!(others.len(), 1);
        assert_eq!(s.tabs.at, 0);
        drop(e);
    }

    /// A sketchbook's frame sent to a project in a new tab, filled there (a tool a sketchbook
    /// hasn't), and put back: the sketchbook's tab gets it in place, in one undo step, and
    /// shows.
    #[test]
    fn a_frame_goes_to_a_tab_and_back_into_its_sketchbook() {
        roomy(a_frame_goes_to_a_tab_and_back_into_its_sketchbook_body);
    }

    fn a_frame_goes_to_a_tab_and_back_into_its_sketchbook_body() {
        let mut s = State::blank(Default::default());
        s.workspace = crate::state::Workspace::Draw;
        let mut e = engine::Engine::new(400, 300);
        e.tick(&mut s, std::time::Instant::now());
        e.apply(
            &mut s,
            &crate::state::Action::File(engine::sketch::NEW.into()),
        );
        e.tick(&mut s, std::time::Instant::now());
        assert!(s.sketch.on);
        let uid = s.sketch.uid;
        // a frame far from the middle, sent (its file made here, as Send does)
        let f = (-1000.0, -700.0, -900.0, -640.0);
        let path = engine::sketch::send_to_project(&e, &s, f).unwrap();
        let mut others = vec![None];
        let mut serial = 0;
        s.tabs.open_after = Some(path.to_string_lossy().into_owned());
        let mut e = switch_tab(TabAsk::New, &mut s, e, &mut others, &mut serial, || {
            engine::Engine::new(64, 64)
        });
        e.tick(&mut s, std::time::Instant::now());
        assert!(!s.sketch.on, "an ordinary project");
        let from = s.sketch.from.clone().expect("it knows where it came from");
        assert_eq!((from.uid, from.x0, from.y0), (uid, -1000, -700));
        assert_eq!((e.painter.width(), e.painter.height()), (100, 60));
        // painted solid red there (as a fill would)
        let lid = e.painter.active_layer();
        let red: Vec<u8> = [230u8, 20, 20, 255].repeat(100 * 60);
        assert!(e.painter.replace_layer_rgba(lid, &red, true));
        // put back: into the sketchbook's tab, which shows
        assert!(put_back_frame(&mut e, &mut s, &mut others));
        assert_eq!(s.tabs.ask, Some(TabAsk::Show(0)));
        let (ts, te) = others[0].as_mut().unwrap();
        assert!(te.sketch.is_some());
        // (x −1000 is in tile −16, 24 px in; y −700 in tile −11, 4 px in)
        let t = te.painter.tile_picture((-16, -11)).unwrap();
        let i = ((4 * 64 + 24) * 4) as usize;
        assert!(
            t[i] > 200 && t[i + 1] < 60,
            "red in the sketchbook: {:?}",
            &t[i..i + 4]
        );
        assert!(ts.project.unsaved);
        // one undo step takes it all away again
        te.apply(ts, &crate::state::Action::Undo);
        te.tick(ts, std::time::Instant::now());
        assert!(
            te.painter
                .tile_picture((-16, -11))
                .is_none_or(|t| t[i] > 240 && t[i + 1] > 240)
        );
    }

    /// A frame's project with its sketchbook closed says so, and changes nothing.
    #[test]
    fn put_back_needs_the_sketchbook_open() {
        let mut s = State::blank(Default::default());
        let mut e = engine::Engine::new(100, 60);
        e.tick(&mut s, std::time::Instant::now());
        s.sketch.from = Some(engine::sketch::FromSketch {
            uid: 42,
            x0: 0,
            y0: 0,
            name: "Ideas".into(),
            layers: Vec::new(),
        });
        let mut others: Vec<Option<(State, engine::Engine)>> = vec![None];
        assert!(!put_back_frame(&mut e, &mut s, &mut others));
        assert!(s.project.note.contains("Ideas"), "{}", s.project.note);
    }

    #[test]
    fn a_layer_dropped_on_another_tab_is_copied_there() {
        roomy(a_layer_dropped_on_another_tab_is_copied_there_body);
    }

    fn a_layer_dropped_on_another_tab_is_copied_there_body() {
        let mut s = State::blank(Default::default());
        s.workspace = crate::state::Workspace::Draw;
        let mut e = engine::Engine::new(400, 300);
        e.tick(&mut s, std::time::Instant::now());
        let mut others = vec![None];
        let mut serial = 0;
        // a second project (300 × 200), then back to the first and draw there
        let mut e = switch_tab(TabAsk::New, &mut s, e, &mut others, &mut serial, || {
            engine::Engine::new(300, 200)
        });
        e.tick(&mut s, std::time::Instant::now());
        let mut e = switch_tab(
            TabAsk::Show(0),
            &mut s,
            e,
            &mut others,
            &mut serial,
            || unreachable!(),
        );
        engine::frames::shown_again(&mut e);
        e.tick(&mut s, std::time::Instant::now());
        stroke(&mut e, &mut s, 100.0);
        let lid = e.painter.active_layer();
        let theirs = |o: &mut Vec<Option<(State, engine::Engine)>>| {
            let (_, te) = o[1].as_mut().unwrap();
            te.painter.layers().len()
        };
        let before = theirs(&mut others);
        assert!(send_layer(&mut e, &mut s, &mut others, lid, 1));
        assert_eq!(theirs(&mut others), before + 1, "a new layer there");
        assert!(others[1].as_ref().unwrap().0.project.unsaved);
        assert!(s.tabs.note.as_deref().unwrap().contains("went to"));
        // its pixels came (cut to the smaller canvas: the stroke at y 100 is inside it)
        let (_, te) = others[1].as_mut().unwrap();
        te.painter.flush();
        let id = te.painter.active_layer();
        assert!(te.painter.layer_rgba(id).chunks(4).any(|p| p[3] > 0));
        // here: nothing changed
        assert_eq!(e.painter.active_layer(), lid);
    }

    #[test]
    fn a_layer_is_fitted_to_another_canvas() {
        let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| i as u8).collect();
        let out = tabs_ui::fit_to(&rgba, 4, 3, 2, 5);
        assert_eq!(out.len(), 2 * 5 * 4);
        assert_eq!(&out[..8], &rgba[..8], "the top-left kept");
        assert!(out[3 * 2 * 4..].iter().all(|&b| b == 0), "below it: clear");
    }

    #[test]
    fn the_names_follow_each_project() {
        let mut s = State::blank(Default::default());
        s.project.name = "River".into();
        let mut b = State::blank(Default::default());
        b.project.name = "Forest".into();
        b.project.unsaved = true;
        let others = vec![Some((b, engine::Engine::new(64, 64))), None];
        s.tabs.at = 1;
        tab_names(&mut s, &others);
        let n: Vec<_> = s
            .tabs
            .names
            .iter()
            .map(|t| (t.name.as_str(), t.unsaved))
            .collect();
        assert_eq!(n, [("Forest", true), ("River", false)]);
    }
}

#[cfg(test)]
mod turn_tests {
    use super::turned_angle;

    fn deg(r: f32) -> f32 {
        r.to_degrees()
    }

    /// Turning by hand follows the pointer smoothly, settles upright (and at 90°, 180°,
    /// 270°) near it, and goes in 15° steps with Shift.
    #[test]
    fn the_view_turns_with_the_pointer_and_snaps_near_upright() {
        let r = f32::to_radians;
        // the pointer 40° further round: the view 40° turned
        assert!((deg(turned_angle(r(10.0), r(50.0), 0.0, false)) - 40.0).abs() < 0.01);
        // smooth: a little further is a little further (no steps)
        let a = deg(turned_angle(0.0, r(40.3), 0.0, false));
        assert!((a - 40.3).abs() < 0.01, "{a}");
        // near upright (and the other quarters): snapped
        assert!(deg(turned_angle(0.0, r(1.5), 0.0, false)).abs() < 1e-3);
        assert!((deg(turned_angle(0.0, r(91.8), 0.0, false)) - 90.0).abs() < 1e-3);
        // from a turned view, back past upright the other way: wraps round
        let b = deg(turned_angle(0.0, r(-30.0), r(10.0), false));
        assert!((b - 340.0).abs() < 0.01, "{b}");
        // Shift: 15° steps
        assert!((deg(turned_angle(0.0, r(37.0), 0.0, true)) - 30.0).abs() < 1e-3);
        assert!((deg(turned_angle(0.0, r(38.0), 0.0, true)) - 45.0).abs() < 1e-3);
    }
}
