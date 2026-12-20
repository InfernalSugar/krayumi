//! The window on Wayland (Linux).

pub mod clipboard;
mod keyboard;

use crate::clock;
use crate::input::*;

use std::collections::{HashMap, HashSet};
use std::os::fd::AsFd;

use krayumi_gpu::{DRM_FORMAT_XRGB8888, DmabufImage, Gpu};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_output, wl_registry, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_v1, wp_color_manager_v1, wp_image_description_creator_params_v1,
    wp_image_description_v1,
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1, zwp_linux_dmabuf_v1,
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1, zwp_pointer_gestures_v1,
};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

pub use clipboard::Waker;
pub use wayland_client::protocol::wl_output::WlOutput;

use keyboard::Keyboard;
use wayland_client::backend::ObjectId;
use wayland_client::event_created_child;
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_seat, wl_touch};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2, zwp_tablet_pad_dial_v2, zwp_tablet_pad_group_v2, zwp_tablet_pad_ring_v2,
    zwp_tablet_pad_strip_v2, zwp_tablet_pad_v2, zwp_tablet_seat_v2, zwp_tablet_tool_v2,
    zwp_tablet_v2,
};

#[derive(Debug)]
pub enum Error {
    /// no Wayland display to connect to, or it went away
    Wayland(String),
    /// the compositor lacks something the window needs
    Missing(&'static str),
    Gpu(krayumi_gpu::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Wayland(e) => write!(f, "Wayland: {e}"),
            Error::Missing(w) => write!(f, "the compositor has no {w}"),
            Error::Gpu(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// Whether the graphics device was lost ([`krayumi_gpu::Error::device_lost`]).
    pub fn device_lost(&self) -> bool {
        matches!(self, Error::Gpu(e) if e.device_lost())
    }
}

impl From<krayumi_gpu::Error> for Error {
    fn from(e: krayumi_gpu::Error) -> Self {
        Error::Gpu(e)
    }
}

fn wl(e: impl std::fmt::Display) -> Error {
    Error::Wayland(e.to_string())
}

/// Whether a Wayland error is only "not now" (the socket would block): what's waiting goes
/// with the next flush or read, so it isn't an error.
fn not_now(e: &wayland_client::backend::WaylandError) -> bool {
    matches!(e, wayland_client::backend::WaylandError::Io(io)
        if io.kind() == std::io::ErrorKind::WouldBlock)
}

/// Send what's queued for the compositor; a full socket waits for the next go.
fn flush(c: &Connection, at: &str) -> Result<()> {
    match c.flush() {
        Ok(()) => Ok(()),
        Err(e) if not_now(&e) => Ok(()),
        Err(e) => Err(Error::Wayland(format!("{at}: {e}"))),
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A frame the compositor showed.
#[derive(Debug, Clone, Copy)]
pub struct Presented {
    /// which frame (as `present` numbered it)
    pub frame: u64,
    /// when it reached the screen (the compositor's clock, usually CLOCK_MONOTONIC), ns
    pub at_ns: u64,
    /// the output's refresh period then, ns (0: unknown, e.g. variable refresh)
    pub refresh_ns: u32,
}

/// One monitor, as the compositor describes it.
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub name: String,
    /// its current mode's refresh, mHz
    pub refresh_mhz: i32,
    pub width: i32,
    pub height: i32,
}

/// What the window's event handlers keep (Wayland's dispatch writes here).
#[derive(Default)]
pub(crate) struct State {
    open: bool,
    /// closing asks the app first (see [`Window::ask_before_closing`]), and it was asked
    close_asks: bool,
    close_asked: bool,
    /// the size the compositor asked for (logical pixels; 0: ours to choose)
    asked: (i32, i32),
    /// the size we choose when it's ours to (logical pixels)
    own_size: (u32, u32),
    /// the compositor has it maximized, full screen
    maximized: bool,
    fullscreen: bool,
    configured: bool,
    /// a configure to ack before the next commit
    ack: Option<u32>,
    /// scale × 120 (fractional-scale), or the integer buffer scale × 120
    scale120: u32,
    /// the compositor sends fractional scales: integer ones are ignored
    fractional: bool,
    frame_due: bool,
    /// when the compositor last asked for a frame (CLOCK_MONOTONIC ns)
    frame_due_at: u64,
    busy: HashSet<u64>,
    outputs: HashMap<u32, Output>,
    output_ids: HashMap<wayland_client::backend::ObjectId, u32>,
    on: Vec<u32>,
    presented: Vec<Presented>,
    discarded: u32,
    /// the clock presentation times are on (Linux clock ids; 1 = CLOCK_MONOTONIC)
    clock_id: u32,
    refused: bool,
    modifiers: Vec<u64>,
    // input
    input: Vec<InputEvent>,
    /// tablet pads' rings, strips and dials (their numbers) and where each last was
    pad_rings: Vec<ObjectId>,
    pad_strips: Vec<ObjectId>,
    pad_dials: Vec<ObjectId>,
    pad_ring_at: HashMap<u32, f64>,
    pad_strip_at: HashMap<u32, f64>,
    pointer: Option<wl_pointer::WlPointer>,
    /// the pen tablets the compositor told of
    tablets: std::collections::HashMap<ObjectId, TabletInfo>,
    /// touchpad pinches (#1107): the protocol, and the pinch got for the pointer
    gestures: Option<zwp_pointer_gestures_v1::ZwpPointerGesturesV1>,
    pinch: Option<zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1>,
    /// the on-screen keyboard (#1163): text-input v3, asked for while a text field is
    /// being typed in; what it typed, waiting for its `done`
    text_input_mgr: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3>,
    text_input: Option<zwp_text_input_v3::ZwpTextInputV3>,
    ti_entered: bool,
    /// the field the app has being typed in (another: the keyboard asked for again)
    ti_want: Option<u64>,
    ti_on: Option<u64>,
    ti_text: Option<String>,
    ti_delete: (u32, u32),
    pointer_gatherer: PointerGatherer,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    /// a touch screen's fingers, and where each is (surface px)
    touch: Option<wl_touch::WlTouch>,
    fingers: HashMap<i32, (f64, f64)>,
    keymap: Option<Keyboard>,
    pens: HashMap<ObjectId, PenGatherer>,
    /// the system's clipboard
    clip: clipboard::Clip,
    /// the pointer's arrow over the window: hidden (the app draws its own), and what's
    /// needed to hide it and bring it back (the serials of the pointer's and the pens'
    /// last entering; the cursor-shape manager, where the compositor has one)
    cursor_hidden: bool,
    /// the left-right arrows shown instead of the arrow (over a grip dragged sideways)
    cursor_resize: bool,
    pointer_serial: Option<u32>,
    pen_serials: HashMap<ObjectId, (zwp_tablet_tool_v2::ZwpTabletToolV2, u32)>,
    shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    /// colour management (#398): what the compositor says it can do
    cm: ColourOffer,
}

/// What the compositor's colour management offers, and how the window's Display P3
/// description is getting on.
#[derive(Debug, Default, Clone, Copy)]
struct ColourOffer {
    display_p3: bool,
    tf_srgb: bool,
    tf_gamma22: bool,
    perceptual: bool,
    parametric: bool,
    /// the Display P3 description: None while it's being made, then whether it's ready
    p3_ready: Option<bool>,
}

impl ColourOffer {
    fn p3_possible(&self) -> bool {
        self.display_p3 && (self.tf_srgb || self.tf_gamma22) && self.perceptual && self.parametric
    }
}

struct Slot {
    image: DmabufImage,
    buffer: wl_buffer::WlBuffer,
    id: u64,
}

/// A window on the screen.
pub struct Window {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    st: State,
    _globals: GlobalList,
    surface: wl_surface::WlSurface,
    xdg: xdg_surface::XdgSurface,
    top: xdg_toplevel::XdgToplevel,
    dmabuf: zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    presentation: Option<wp_presentation::WpPresentation>,
    viewport: Option<wp_viewport::WpViewport>,
    _fractional: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    outputs: Vec<WlOutput>,
    slots: Vec<Slot>,
    /// the slot acquired for the next present
    current: Option<usize>,
    next_id: u64,
    /// frames presented so far
    frames: u64,
    /// the size the slots are (device pixels)
    slot_size: (u32, u32),
    /// the clipboard's manager (copying makes a source with it)
    data: Option<wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager>,
    /// what wakes the window's wait from other threads
    wake: clipboard::Wake,
    /// colour management (#398): the manager, the window's surface for it, its Display P3
    /// description, and whether the window is shown as Display P3 now
    cm: Option<wp_color_manager_v1::WpColorManagerV1>,
    cm_surface: Option<wp_color_management_surface_v1::WpColorManagementSurfaceV1>,
    p3_desc: Option<wp_image_description_v1::WpImageDescriptionV1>,
    p3_on: bool,
}

/// How a window opens.
#[derive(Debug, Clone)]
pub struct Options {
    pub title: String,
    /// the app's id (its desktop entry's name: the dock groups windows by it)
    pub app_id: String,
    /// its size (logical pixels) when the compositor leaves it to the app
    pub size: (u32, u32),
    /// opened maximized
    pub maximized: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            title: "Krayumi".into(),
            app_id: "app.krayumi.native".into(),
            size: (1280, 800),
            maximized: false,
        }
    }
}

impl Window {
    /// Open a window on the display in `WAYLAND_DISPLAY`.
    pub fn new(gpu: &Gpu, title: &str) -> Result<Window> {
        Window::open(
            gpu,
            Options {
                title: title.into(),
                ..Default::default()
            },
        )
    }

    /// Open a window as `opts` says, on the display in `WAYLAND_DISPLAY`.
    pub fn open(gpu: &Gpu, opts: Options) -> Result<Window> {
        let title = opts.title.as_str();
        let conn = Connection::connect_to_env().map_err(wl)?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)
            .map_err(|e| Error::Wayland(format!("listing what the compositor offers: {e}")))?;
        let qh = queue.handle();
        let compositor: wl_compositor::WlCompositor = globals
            .bind(&qh, 4..=6, ())
            .map_err(|_| Error::Missing("wl_compositor 4+"))?;
        let wm: xdg_wm_base::XdgWmBase = globals
            .bind(&qh, 1..=6, ())
            .map_err(|_| Error::Missing("xdg_wm_base"))?;
        // version 3: the dmabuf modifiers come as events
        let dmabuf: zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1 = globals
            .bind(&qh, 3..=3, ())
            .map_err(|_| Error::Missing("zwp_linux_dmabuf_v1"))?;
        let presentation: Option<wp_presentation::WpPresentation> =
            globals.bind(&qh, 1..=2, ()).ok();
        let viewporter: Option<wp_viewporter::WpViewporter> = globals.bind(&qh, 1..=1, ()).ok();
        let fractional: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1> =
            globals.bind(&qh, 1..=1, ()).ok();
        let decorations: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1> =
            globals.bind(&qh, 1..=1, ()).ok();
        // input: the seat (pointer, keyboard) and the pen (tablet v2)
        let seat: Option<wl_seat::WlSeat> = globals.bind(&qh, 1..=9, ()).ok();
        let tablets: Option<zwp_tablet_manager_v2::ZwpTabletManagerV2> =
            globals.bind(&qh, 1..=2, ()).ok();
        if let (Some(seat), Some(t)) = (&seat, &tablets) {
            t.get_tablet_seat(seat, &qh, ());
        }
        // touchpad pinches and turns (#1107)
        let gestures: Option<zwp_pointer_gestures_v1::ZwpPointerGesturesV1> =
            globals.bind(&qh, 1..=3, ()).ok();
        // the on-screen keyboard's text (#1163)
        let text_input_mgr: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3> =
            globals.bind(&qh, 1..=1, ()).ok();
        // the pointer's arrow back after hiding it (where the compositor offers shapes)
        let shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1> =
            globals.bind(&qh, 1..=1, ()).ok();
        // colour management (#398): the window's pixels can be described as Display P3
        let cm: Option<wp_color_manager_v1::WpColorManagerV1> = globals.bind(&qh, 1..=1, ()).ok();
        // the clipboard (copying an invite, pasting one)
        let data: Option<wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager> =
            globals.bind(&qh, 1..=3, ()).ok();
        // every monitor, to know their refresh rates
        let mut outputs = Vec::new();
        let mut st = State {
            open: true,
            scale120: 120,
            own_size: (opts.size.0.max(1), opts.size.1.max(1)),
            shapes,
            gestures,
            text_input_mgr,
            ..Default::default()
        };
        for g in globals.contents().clone_list() {
            if g.interface == "wl_output" {
                let o: WlOutput = globals
                    .registry()
                    .bind(g.name, g.version.min(4), &qh, g.name);
                st.output_ids.insert(o.id(), g.name);
                st.outputs.insert(g.name, Output::default());
                outputs.push(o);
            }
        }
        if let (Some(seat), Some(m)) = (&seat, &data) {
            st.clip.device = Some(m.get_data_device(seat, &qh, ()));
        }
        let surface = compositor.create_surface(&qh, ());
        let xdg = wm.get_xdg_surface(&surface, &qh, ());
        let top = xdg.get_toplevel(&qh, ());
        top.set_title(title.into());
        top.set_app_id(opts.app_id.clone());
        if opts.maximized {
            top.set_maximized();
        }
        if let Some(d) = &decorations {
            // the compositor draws the frame, where it draws frames (Hyprland draws none)
            let deco = d.get_toplevel_decoration(&top, &qh, ());
            deco.set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
        }
        let viewport = viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &qh, ()));
        let fractional = match (&fractional, &viewport) {
            (Some(f), Some(_)) => Some(f.get_fractional_scale(&surface, &qh, ())),
            _ => None,
        };
        surface.commit();
        queue
            .roundtrip(&mut st)
            .map_err(|e| Error::Wayland(format!("opening the window: {e}")))?;
        while !st.configured {
            queue
                .blocking_dispatch(&mut st)
                .map_err(|e| Error::Wayland(format!("waiting to be shown: {e}")))?;
        }
        st.frame_due = true;
        let _ = gpu;
        let wake = clipboard::Wake::new().map_err(wl)?;
        st.clip.waker = Some(wake.waker());
        Ok(Window {
            conn,
            queue,
            qh,
            st,
            _globals: globals,
            surface,
            xdg,
            top,
            dmabuf,
            presentation,
            viewport,
            _fractional: fractional,
            outputs,
            slots: Vec::new(),
            current: None,
            next_id: 1,
            frames: 0,
            slot_size: (0, 0),
            data,
            wake,
            cm,
            cm_surface: None,
            p3_desc: None,
            p3_on: false,
        })
    }

    /// Whether the compositor can show the window's pixels as Display P3 (#398): it has
    /// colour management with Display P3 primaries, the sRGB curve and parametric
    /// descriptions.
    pub fn can_show_p3(&self, _gpu: &Gpu) -> bool {
        self.cm.is_some() && self.st.cm.p3_possible() && self.st.cm.p3_ready != Some(false)
    }

    /// The window's pixels described as Display P3 (`true`: wider colours on a wide screen;
    /// the interface must be drawn in P3 numbers then) or as sRGB, from the next frame.
    /// Returns whether they're Display P3 now: describing them takes the compositor's
    /// answer, so the first frames after asking are still sRGB.
    pub fn set_p3(&mut self, gpu: &Gpu, on: bool) -> bool {
        if !on || !self.can_show_p3(gpu) {
            if self.p3_on {
                if let Some(c) = &self.cm_surface {
                    c.unset_image_description();
                }
                self.p3_on = false;
            }
            return false;
        }
        let Some(cm) = self.cm.clone() else {
            return false;
        };
        if self.cm_surface.is_none() {
            self.cm_surface = Some(cm.get_surface(&self.surface, &self.qh, ()));
        }
        if self.p3_desc.is_none() {
            let maker = cm.create_parametric_creator(&self.qh, ());
            maker.set_primaries_named(wp_color_manager_v1::Primaries::DisplayP3);
            maker.set_tf_named(if self.st.cm.tf_srgb {
                wp_color_manager_v1::TransferFunction::Srgb
            } else {
                wp_color_manager_v1::TransferFunction::Gamma22
            });
            self.st.cm.p3_ready = None;
            self.p3_desc = Some(maker.create(&self.qh, ()));
            let _ = self.conn.flush();
        }
        if self.st.cm.p3_ready != Some(true) {
            return false;
        }
        if !self.p3_on
            && let (Some(c), Some(d)) = (&self.cm_surface, &self.p3_desc)
        {
            c.set_image_description(d, wp_color_manager_v1::RenderIntent::Perceptual);
            self.p3_on = true;
        }
        self.p3_on
    }

    /// Wait for the compositor (a frame due, a resize, a close…) or a [`Waker`], then handle
    /// what came.
    pub fn wait(&mut self) -> Result<()> {
        self.wait_until(u64::MAX)?;
        if self.st.refused {
            return Err(Error::Wayland(
                "the compositor refused a frame's dmabuf".into(),
            ));
        }
        Ok(())
    }

    /// Wait for the compositor until `deadline_ns` (CLOCK_MONOTONIC) at the latest, or until
    /// a [`Waker`] wakes it. True if something came.
    pub fn wait_until(&mut self, deadline_ns: u64) -> Result<bool> {
        flush(&self.conn, "sending")?;
        if self.queue.dispatch_pending(&mut self.st).map_err(wl)? > 0 {
            return Ok(true);
        }
        if self.wake.drain() {
            return Ok(true);
        }
        let Some(guard) = self.queue.prepare_read() else {
            return Ok(self.queue.dispatch_pending(&mut self.st).map_err(wl)? > 0);
        };
        // (a deadline already past still reads what has arrived: a caller with work due
        // all the time mustn't starve the compositor's events, frame callbacks included)
        let wait = deadline_ns.saturating_sub(clock::now_ns());
        let (socket, woken) = clock::wait_readable2(&guard.connection_fd(), &self.wake.fd(), wait);
        if socket {
            // (readable, then nothing there: not an error, the next wait reads it)
            match guard.read() {
                Ok(_) => {}
                Err(e) if not_now(&e) => {}
                Err(e) => return Err(Error::Wayland(format!("reading: {e}"))),
            }
        } else {
            drop(guard);
        }
        let woken = woken && self.wake.drain();
        Ok(self.queue.dispatch_pending(&mut self.st).map_err(wl)? > 0 || woken)
    }

    /// Something that ends the window's wait from another thread (work arrived for it).
    pub fn waker(&self) -> Waker {
        self.wake.waker()
    }

    /// Puts `text` on the system's clipboard (for pasting in any app). False when the
    /// compositor offers no clipboard.
    pub fn set_clipboard(&mut self, text: &str) -> bool {
        let ok = clipboard::set(&mut self.st, self.data.as_ref(), &self.qh, text);
        let _ = self.conn.flush();
        ok
    }

    /// Puts a picture on the system's clipboard, transparency kept, for pasting into any
    /// app: as `image/png` (`png`; Windows also takes the straight RGBA `rgba`, `w` × `h`).
    /// False when the compositor offers no clipboard.
    pub fn set_clipboard_picture(&mut self, _rgba: &[u8], _w: u32, _h: u32, png: Vec<u8>) -> bool {
        let ok = clipboard::set_png(&mut self.st, self.data.as_ref(), &self.qh, png);
        let _ = self.conn.flush();
        ok
    }

    /// Asks for the clipboard's text: it comes as [`InputEvent::Paste`] (false: nothing to
    /// paste).
    pub fn request_paste(&mut self) -> bool {
        let w = self.wake.waker();
        let ok = clipboard::request(&mut self.st, w);
        let _ = self.conn.flush();
        ok
    }

    /// Drags `paths` out of the window to another app (a file manager, the desktop), as
    /// files: call while the pointer's button that began it is held. False when the
    /// compositor has no drag and drop.
    pub fn start_file_drag(&mut self, paths: &[std::path::PathBuf]) -> bool {
        let ok = clipboard::start_drag(
            &mut self.st,
            self.data.as_ref(),
            &self.qh,
            &self.surface,
            paths,
        );
        let _ = self.conn.flush();
        ok
    }

    /// Whether the system's clipboard holds another app's picture (a paste takes it).
    pub fn clipboard_has_picture(&self) -> bool {
        clipboard::has_picture(&self.st)
    }

    /// Asks for the clipboard's picture: it comes as [`InputEvent::PastePicture`] (false:
    /// there's none).
    pub fn request_picture(&mut self) -> bool {
        let w = self.wake.waker();
        let ok = clipboard::request_picture(&mut self.st, w);
        let _ = self.conn.flush();
        ok
    }

    /// Handle what's arrived without waiting.
    pub fn poll(&mut self) -> Result<()> {
        flush(&self.conn, "sending")?;
        if let Some(guard) = self.queue.prepare_read() {
            // nothing queued: read whatever is on the socket now (it doesn't block when empty)
            let _ = guard.read();
        }
        self.queue.dispatch_pending(&mut self.st).map_err(wl)?;
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.st.open
    }

    /// From now on, the window's close button (or the compositor's close) only asks:
    /// [`Window::take_close_request`] says so, and the app calls [`Window::close`] when it's
    /// ready (e.g. after asking to save). Without this, closing closes at once.
    /// Hides the pointer's arrow (and the pens') over the window, or brings it back: the app
    /// draws its own (the brush's outline). Bringing it back needs the compositor's cursor
    /// shapes; without them it stays as it is (shown).
    /// Wintab is Windows' own: the pen here always comes through the tablet protocol.
    pub fn set_wintab(&mut self, _on: bool) -> bool {
        false
    }

    /// What a pen tablet covers is the compositor's to say on Wayland (Hyprland's
    /// `input:tablet:output`, GNOME's and KDE's tablet settings): false, nothing changed.
    pub fn set_tablet_mapping(&mut self, _m: TabletMapping) -> bool {
        false
    }

    /// Asks for the on-screen keyboard while `field` (the text field being typed in) is
    /// some, again for another field, and lets it go after (#1163): the compositor's (Phosh, GNOME and KDE on touch screens).
    pub fn set_text_input(&mut self, field: Option<u64>) {
        self.st.ti_want = field;
        self.st.text_input_follow();
    }

    /// The pen tablets the compositor told of (name and USB ids).
    pub fn tablets(&self) -> Vec<TabletInfo> {
        let mut v: Vec<TabletInfo> = self.st.tablets.values().cloned().collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    pub fn set_cursor_hidden(&mut self, hidden: bool) {
        let st = &mut self.st;
        if st.cursor_hidden == hidden || (hidden && st.shapes.is_none()) {
            return;
        }
        st.cursor_hidden = hidden;
        if let (Some(p), Some(serial)) = (&st.pointer, st.pointer_serial) {
            if hidden {
                p.set_cursor(serial, None, 0, 0);
            } else if let Some(m) = &st.shapes {
                let d = m.get_pointer(p, &self.qh, ());
                d.set_shape(serial, shape_of(st.cursor_resize));
                d.destroy();
            }
        }
        for (tool, serial) in st.pen_serials.values() {
            if hidden {
                tool.set_cursor(*serial, None, 0, 0);
            } else if let Some(m) = &st.shapes {
                let d = m.get_tablet_tool_v2(tool, &self.qh, ());
                d.set_shape(*serial, shape_of(st.cursor_resize));
                d.destroy();
            }
        }
        let _ = self.conn.flush();
    }

    /// The left-right arrows (over something dragged sideways: a timeline cel's edge), or
    /// the arrow again. Needs the compositor's cursor shapes; not while the pointer is
    /// hidden (it shows when it's brought back).
    pub fn set_cursor_resize(&mut self, resize: bool) {
        let st = &mut self.st;
        if st.cursor_resize == resize {
            return;
        }
        st.cursor_resize = resize;
        let Some(m) = &st.shapes else { return };
        if st.cursor_hidden {
            return;
        }
        if let (Some(p), Some(serial)) = (&st.pointer, st.pointer_serial) {
            let d = m.get_pointer(p, &self.qh, ());
            d.set_shape(serial, shape_of(resize));
            d.destroy();
        }
        for (tool, serial) in st.pen_serials.values() {
            let d = m.get_tablet_tool_v2(tool, &self.qh, ());
            d.set_shape(*serial, shape_of(resize));
            d.destroy();
        }
        let _ = self.conn.flush();
    }

    pub fn ask_before_closing(&mut self) {
        self.st.close_asks = true;
    }

    /// Whether closing was asked for since the last call.
    pub fn take_close_request(&mut self) -> bool {
        std::mem::take(&mut self.st.close_asked)
    }

    /// Closes the window: [`Window::is_open`] is false from now on.
    pub fn close(&mut self) {
        self.st.open = false;
    }

    /// The compositor is ready for a new frame.
    pub fn wants_frame(&self) -> bool {
        self.st.frame_due
    }

    /// When the compositor last asked for a frame (its frame callback came), CLOCK_MONOTONIC
    /// ns; 0 before it first did.
    pub fn frame_asked_at(&self) -> u64 {
        self.st.frame_due_at
    }

    /// The window's size in logical pixels.
    pub fn logical_size(&self) -> (u32, u32) {
        let (w, h) = self.st.asked;
        (
            if w > 0 { w as u32 } else { self.st.own_size.0 },
            if h > 0 { h as u32 } else { self.st.own_size.1 },
        )
    }

    /// Whether the compositor has the window maximized, and full screen.
    pub fn maximized(&self) -> bool {
        self.st.maximized
    }

    pub fn fullscreen(&self) -> bool {
        self.st.fullscreen
    }

    /// The scale from logical to device pixels (1.0, 1.25, 2.0…).
    pub fn scale(&self) -> f64 {
        self.st.scale120 as f64 / 120.0
    }

    /// The size frames are drawn at, in device pixels.
    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.logical_size();
        let s = self.st.scale120 as u64;
        (
            ((w as u64 * s + 60) / 120) as u32,
            ((h as u64 * s + 60) / 120) as u32,
        )
    }

    /// The monitors the window is on.
    pub fn outputs(&self) -> Vec<Output> {
        self.st
            .on
            .iter()
            .filter_map(|n| self.st.outputs.get(n).cloned())
            .collect()
    }

    /// Every monitor (for the app to put the window on one).
    pub fn all_outputs(&self) -> Vec<(WlOutput, Output)> {
        self.outputs
            .iter()
            .filter_map(|o| {
                self.st
                    .output_ids
                    .get(&o.id())
                    .and_then(|n| self.st.outputs.get(n))
                    .map(|i| (o.clone(), i.clone()))
            })
            .collect()
    }

    /// The refresh period of the monitor the window is on now, ns: from the last presented
    /// frame, or the monitor's mode before any frame has been shown.
    pub fn refresh_ns(&self) -> Option<u32> {
        if let Some(p) = self.st.presented.iter().rev().find(|p| p.refresh_ns > 0) {
            return Some(p.refresh_ns);
        }
        self.outputs()
            .iter()
            .map(|o| o.refresh_mhz)
            .filter(|&m| m > 0)
            .max()
            .map(|m| (1e12 / m as f64).round() as u32)
    }

    /// Frames shown since the last call, oldest first.
    pub fn take_presented(&mut self) -> Vec<Presented> {
        std::mem::take(&mut self.st.presented)
    }

    /// Input since the last call, in order.
    pub fn take_input(&mut self) -> Vec<InputEvent> {
        if let Ok(mut a) = self.st.clip.arrived.lock() {
            self.st.input.extend(a.drain(..).map(InputEvent::Paste));
        }
        if let Ok(mut p) = self.st.clip.pictures.lock() {
            self.st
                .input
                .extend(p.drain(..).map(InputEvent::PastePicture));
        }
        let dropped: Vec<_> = self
            .st
            .clip
            .dropped
            .lock()
            .map(|mut d| d.drain(..).collect())
            .unwrap_or_default();
        if !dropped.is_empty() {
            // (the drops are done: their offers finished)
            for o in self.st.clip.dropping.drain(..) {
                o.finish();
                o.destroy();
            }
            let _ = self.conn.flush();
            for (paths, x, y) in dropped {
                if !paths.is_empty() {
                    self.st.input.push(InputEvent::Dropped { paths, x, y });
                }
            }
        }
        std::mem::take(&mut self.st.input)
    }

    /// Frames the compositor never showed (it skipped them), since the window opened.
    pub fn discarded(&self) -> u32 {
        self.st.discarded
    }

    /// Fullscreen on a monitor (None: the compositor picks), or back to a window.
    pub fn set_fullscreen(&mut self, on: Option<Option<&WlOutput>>) {
        match on {
            Some(o) => self.top.set_fullscreen(o),
            None => self.top.unset_fullscreen(),
        }
        self.surface.commit();
    }

    pub fn set_maximized(&mut self, on: bool) {
        if on {
            self.top.set_maximized()
        } else {
            self.top.unset_maximized()
        }
        self.surface.commit();
    }

    /// An image to draw the next frame into, at `size()`.
    pub fn acquire(&mut self, gpu: &Gpu) -> Result<&DmabufImage> {
        let size = self.size();
        if size != self.slot_size {
            // a new size: new images (the compositor keeps the old ones it still shows)
            for s in self.slots.drain(..) {
                s.buffer.destroy();
                self.st.busy.remove(&s.id);
            }
            self.slot_size = size;
        }
        let free = self
            .slots
            .iter()
            .position(|s| !self.st.busy.contains(&s.id));
        let i = match free {
            Some(i) => i,
            None if self.slots.len() < 3 => {
                let image = DmabufImage::new(gpu, size.0, size.1, &self.st.modifiers)?;
                let fd = image.export(gpu)?;
                let params = self.dmabuf.create_params(&self.qh, ());
                params.add(
                    fd.as_fd(),
                    0,
                    image.offset,
                    image.stride,
                    (image.modifier >> 32) as u32,
                    image.modifier as u32,
                );
                let id = self.next_id;
                self.next_id += 1;
                let buffer = params.create_immed(
                    size.0 as i32,
                    size.1 as i32,
                    DRM_FORMAT_XRGB8888,
                    zwp_linux_buffer_params_v1::Flags::empty(),
                    &self.qh,
                    id,
                );
                params.destroy();
                self.slots.push(Slot { image, buffer, id });
                self.slots.len() - 1
            }
            None => {
                // all three still on screen or queued: wait for one back
                while self.slots.iter().all(|s| self.st.busy.contains(&s.id)) {
                    self.wait()?;
                }
                return self.acquire(gpu);
            }
        };
        self.current = Some(i);
        Ok(&self.slots[i].image)
    }

    /// The clock presentation times are on (1 = CLOCK_MONOTONIC, as almost always).
    pub fn clock_id(&self) -> u32 {
        self.st.clock_id
    }

    /// Show the acquired image (drawn and handed to the compositor by the GPU). Returns the
    /// frame's number, which its `Presented` carries.
    pub fn present(&mut self) -> Result<u64> {
        let i = self
            .current
            .take()
            .ok_or(Error::Wayland("present without acquire".into()))?;
        let slot = &self.slots[i];
        if let Some(serial) = self.st.ack.take() {
            self.xdg.ack_configure(serial);
        }
        let (lw, lh) = self.logical_size();
        if let Some(v) = &self.viewport {
            // device pixels in, logical pixels on screen
            v.set_destination(lw as i32, lh as i32);
            self.surface.set_buffer_scale(1);
        } else {
            self.surface
                .set_buffer_scale((self.st.scale120 / 120).max(1) as i32);
        }
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, slot.image.width as i32, slot.image.height as i32);
        self.surface.frame(&self.qh, ());
        self.frames += 1;
        let frame = self.frames;
        if let Some(p) = &self.presentation {
            p.feedback(&self.surface, &self.qh, frame);
        }
        self.surface.commit();
        self.st.busy.insert(slot.id);
        self.st.frame_due = false;
        flush(&self.conn, "presenting")?;
        Ok(frame)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        for s in self.slots.drain(..) {
            s.buffer.destroy();
        }
        if let Some(d) = self.p3_desc.take() {
            d.destroy();
        }
        if let Some(c) = self.cm_surface.take() {
            c.destroy();
        }
        self.top.destroy();
        self.xdg.destroy();
        self.surface.destroy();
        let _ = self.conn.flush();
    }
}

// ---- the compositor's events ----

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wp_color_management_surface_v1::WpColorManagementSurfaceV1);
delegate_noop!(State: ignore wp_image_description_creator_params_v1::WpImageDescriptionCreatorParamsV1);

impl Dispatch<wp_color_manager_v1::WpColorManagerV1, ()> for State {
    fn event(
        st: &mut Self,
        _: &wp_color_manager_v1::WpColorManagerV1,
        event: wp_color_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_color_manager_v1::{Event, Feature, Primaries, RenderIntent, TransferFunction};
        match event {
            Event::SupportedIntent {
                render_intent: WEnum::Value(RenderIntent::Perceptual),
            } => st.cm.perceptual = true,
            Event::SupportedFeature {
                feature: WEnum::Value(Feature::Parametric),
            } => st.cm.parametric = true,
            Event::SupportedTfNamed {
                tf: WEnum::Value(TransferFunction::Srgb),
            } => st.cm.tf_srgb = true,
            Event::SupportedTfNamed {
                tf: WEnum::Value(TransferFunction::Gamma22),
            } => st.cm.tf_gamma22 = true,
            Event::SupportedPrimariesNamed {
                primaries: WEnum::Value(Primaries::DisplayP3),
            } => st.cm.display_p3 = true,
            _ => {}
        }
    }
}

impl Dispatch<wp_image_description_v1::WpImageDescriptionV1, ()> for State {
    fn event(
        st: &mut Self,
        _: &wp_image_description_v1::WpImageDescriptionV1,
        event: wp_image_description_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_image_description_v1::Event::Failed { .. } => st.cm.p3_ready = Some(false),
            wp_image_description_v1::Event::Ready { .. } => st.cm.p3_ready = Some(true),
            _ => {}
        }
    }
}
delegate_noop!(State: ignore wp_viewporter::WpViewporter);
delegate_noop!(State: ignore wp_viewport::WpViewport);
delegate_noop!(State: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(State: ignore zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
delegate_noop!(State: ignore zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1);
fn shape_of(resize: bool) -> wp_cursor_shape_device_v1::Shape {
    if resize {
        wp_cursor_shape_device_v1::Shape::EwResize
    } else {
        wp_cursor_shape_device_v1::Shape::Default
    }
}

delegate_noop!(State: ignore wp_cursor_shape_manager_v1::WpCursorShapeManagerV1);
delegate_noop!(State: ignore wp_cursor_shape_device_v1::WpCursorShapeDeviceV1);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        s: &mut Self,
        xs: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            if s.configured {
                // acked with the next frame, so the new size and the ack land together
                s.ack = Some(serial);
                s.frame_due = true;
            } else {
                xs.ack_configure(serial);
                s.configured = true;
            }
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        s: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        e: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                s.asked = (width, height);
                // (each state a u32, native-endian)
                let has = |want: xdg_toplevel::State| {
                    states
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|c| u32::from_ne_bytes(*c) == want as u32)
                };
                s.maximized = has(xdg_toplevel::State::Maximized);
                s.fullscreen = has(xdg_toplevel::State::Fullscreen);
            }
            // (said on the terminal: a window that closes at once can be told apart from one
            // that fails to open)
            xdg_toplevel::Event::Close if s.close_asks => {
                eprintln!("krayumi: the compositor asked the window to close");
                s.close_asked = true
            }
            xdg_toplevel::Event::Close => {
                eprintln!("krayumi: the compositor closed the window");
                s.open = false
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_surface::WlSurface,
        e: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_surface::Event::Enter { output } => {
                if let Some(&n) = s.output_ids.get(&output.id()) {
                    s.on.push(n);
                }
            }
            wl_surface::Event::Leave { output } => {
                if let Some(&n) = s.output_ids.get(&output.id()) {
                    s.on.retain(|&o| o != n);
                }
            }
            // without fractional scaling: the integer scale the compositor prefers
            wl_surface::Event::PreferredBufferScale { factor } if !s.fractional => {
                s.scale120 = (factor.max(1) as u32) * 120;
                s.frame_due = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        e: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = e {
            s.fractional = true;
            s.scale120 = scale.max(1);
            s.frame_due = true;
        }
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(
        s: &mut Self,
        _: &WlOutput,
        e: wl_output::Event,
        name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let o = s.outputs.entry(*name).or_default();
        match e {
            wl_output::Event::Mode {
                flags: WEnum::Value(f),
                width,
                height,
                refresh,
            } if f.contains(wl_output::Mode::Current) => {
                o.refresh_mhz = refresh;
                o.width = width;
                o.height = height;
            }
            wl_output::Event::Name { name } => o.name = name,
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        e: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = e {
            s.frame_due = true;
            s.frame_due_at = crate::clock::now_ns();
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, u64> for State {
    fn event(
        s: &mut Self,
        _: &wl_buffer::WlBuffer,
        e: wl_buffer::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = e {
            s.busy.remove(id);
        }
    }
}

impl Dispatch<zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        e: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier {
            format,
            modifier_hi,
            modifier_lo,
        } = e
            && format == DRM_FORMAT_XRGB8888
        {
            s.modifiers
                .push(((modifier_hi as u64) << 32) | modifier_lo as u64);
        }
    }
}

impl Dispatch<zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1,
        e: zwp_linux_buffer_params_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_buffer_params_v1::Event::Failed = e {
            s.refused = true;
        }
    }
}

impl Dispatch<wp_presentation::WpPresentation, ()> for State {
    fn event(
        s: &mut Self,
        _: &wp_presentation::WpPresentation,
        e: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = e {
            s.clock_id = clk_id;
        }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, u64> for State {
    fn event(
        s: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        e: wp_presentation_feedback::Event,
        frame: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                refresh,
                ..
            } => {
                let secs = ((tv_sec_hi as u64) << 32) | tv_sec_lo as u64;
                s.presented.push(Presented {
                    frame: *frame,
                    at_ns: secs * 1_000_000_000 + tv_nsec as u64,
                    refresh_ns: refresh,
                });
            }
            wp_presentation_feedback::Event::Discarded => s.discarded += 1,
            _ => {}
        }
    }
}

// ---- input ----

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            if c.contains(wl_seat::Capability::Pointer) && s.pointer.is_none() {
                let p = seat.get_pointer(qh, ());
                if let Some(g) = &s.gestures {
                    s.pinch = Some(g.get_pinch_gesture(&p, qh, ()));
                }
                s.pointer = Some(p);
            }
            if c.contains(wl_seat::Capability::Keyboard) && s.keyboard.is_none() {
                s.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if s.text_input.is_none()
                && let Some(m) = &s.text_input_mgr
            {
                s.text_input = Some(m.get_text_input(seat, qh, ()));
            }
            if c.contains(wl_seat::Capability::Touch) && s.touch.is_none() {
                s.touch = Some(seat.get_touch(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_touch::WlTouch,
        e: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_touch::Event as E;
        let ev = match e {
            E::Down {
                serial,
                time,
                id,
                x,
                y,
                ..
            } => {
                s.clip.serial = serial;
                s.fingers.insert(id, (x, y));
                TouchEvent {
                    id,
                    phase: TouchPhase::Down,
                    x,
                    y,
                    time_ms: time,
                }
            }
            E::Motion { time, id, x, y } => {
                s.fingers.insert(id, (x, y));
                TouchEvent {
                    id,
                    phase: TouchPhase::Move,
                    x,
                    y,
                    time_ms: time,
                }
            }
            E::Up { time, id, .. } => {
                let (x, y) = s.fingers.remove(&id).unwrap_or_default();
                TouchEvent {
                    id,
                    phase: TouchPhase::Up,
                    x,
                    y,
                    time_ms: time,
                }
            }
            E::Cancel => {
                s.fingers.clear();
                TouchEvent {
                    id: -1,
                    phase: TouchPhase::Cancel,
                    x: 0.0,
                    y: 0.0,
                    time_ms: 0,
                }
            }
            _ => return,
        };
        s.input.push(InputEvent::Touch(ev));
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        p: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event as E;
        let piece = match e {
            E::Enter {
                surface_x,
                surface_y,
                serial,
                ..
            } => {
                s.clip.serial = serial;
                s.pointer_serial = Some(serial);
                if s.cursor_hidden {
                    p.set_cursor(serial, None, 0, 0);
                }
                // (coming in, the compositor shows its arrow)
                s.cursor_resize = false;
                PointerPiece::Enter(surface_x, surface_y)
            }
            E::Leave { .. } => PointerPiece::Leave,
            E::Motion {
                time,
                surface_x,
                surface_y,
            } => PointerPiece::Motion(time, surface_x, surface_y),
            E::Button {
                time,
                button,
                state,
                serial,
            } => {
                s.clip.serial = serial;
                PointerPiece::Button(
                    time,
                    button,
                    state == WEnum::Value(wl_pointer::ButtonState::Pressed),
                )
            }
            E::Axis { time, axis, value } => PointerPiece::Axis(
                time,
                axis == WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
            ),
            E::AxisSource {
                axis_source: WEnum::Value(wl_pointer::AxisSource::Wheel),
            } => PointerPiece::WheelSource,
            E::Frame => PointerPiece::Frame,
            _ => return,
        };
        let mut out = s.pointer_gatherer.take(piece);
        // before version 5 there are no frames: each piece is a moment
        if p.version() < 5 && piece != PointerPiece::Frame {
            out.extend(s.pointer_gatherer.take(PointerPiece::Frame));
        }
        s.input.extend(out.into_iter().map(InputEvent::Pointer));
    }
}

delegate_noop!(State: ignore zwp_pointer_gestures_v1::ZwpPointerGesturesV1);
delegate_noop!(State: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

impl State {
    /// The on-screen keyboard asked for, or let go, as the app wants it (#1163): only while
    /// the compositor has given the text input to this window.
    fn text_input_follow(&mut self) {
        let want = self.ti_want.filter(|_| self.ti_entered);
        if want == self.ti_on {
            return;
        }
        let Some(ti) = &self.text_input else {
            return;
        };
        // (another field: let go of the last one's first, as the protocol asks)
        if self.ti_on.is_some() {
            ti.disable();
            ti.commit();
        }
        if want.is_some() {
            ti.enable();
            ti.set_content_type(
                zwp_text_input_v3::ContentHint::None,
                zwp_text_input_v3::ContentPurpose::Normal,
            );
            ti.commit();
        }
        self.ti_on = want;
    }
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_text_input_v3::ZwpTextInputV3,
        e: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event as E;
        match e {
            E::Enter { .. } => {
                s.ti_entered = true;
                s.ti_on = None;
                s.text_input_follow();
            }
            E::Leave { .. } => {
                s.ti_entered = false;
                s.ti_on = None;
            }
            E::CommitString { text } => s.ti_text = text,
            // (byte counts; the app gives no surrounding text, so a keyboard rarely sends
            // this: taken as that many letters, which is right for the usual ASCII)
            E::DeleteSurroundingText {
                before_length,
                after_length,
            } => s.ti_delete = (before_length, after_length),
            E::Done { .. } => {
                // (what the keyboard typed, as keys: BackSpaces first, then each letter)
                let key = |name: &str, keysym: u32, text: Option<String>, pressed: bool| {
                    InputEvent::Key(KeyEvent {
                        keysym,
                        name: name.to_string(),
                        text,
                        pressed,
                        mods: Mods::default(),
                        code: 0,
                        time_ms: 0,
                    })
                };
                let (before, after) = std::mem::take(&mut s.ti_delete);
                for _ in 0..before {
                    s.input.push(key("BackSpace", 0xff08, None, true));
                    s.input.push(key("BackSpace", 0xff08, None, false));
                }
                for _ in 0..after {
                    s.input.push(key("Delete", 0xffff, None, true));
                    s.input.push(key("Delete", 0xffff, None, false));
                }
                if let Some(t) = s.ti_text.take() {
                    for c in t.chars() {
                        let c = c.to_string();
                        s.input.push(key(&c, 0, Some(c.clone()), true));
                        s.input.push(key(&c, 0, None, false));
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1,
        e: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_pointer_gesture_pinch_v1::Event as E;
        let (x, y) = s.pointer_gatherer.pos();
        let (phase, dx, dy, scale, rotation) = match e {
            E::Begin { .. } => (PinchPhase::Begin, 0.0, 0.0, 1.0, 0.0),
            E::Update {
                dx,
                dy,
                scale,
                rotation,
                ..
            } => (PinchPhase::Update, dx, dy, scale, rotation),
            E::End { .. } => (PinchPhase::End, 0.0, 0.0, 1.0, 0.0),
            _ => return,
        };
        s.input.push(InputEvent::Pointer(PointerEvent::Pinch {
            phase,
            dx,
            dy,
            scale,
            rotation,
            x,
            y,
        }));
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event as E;
        match e {
            E::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                // (read from its start whatever was read of it before: a compositor may give
                // every app the same file, whose place in it they'd all move); a keymap that
                // can't be read: a US one, so keys still work
                use std::os::unix::fs::FileExt;
                let file = std::fs::File::from(fd);
                let mut buf = vec![0u8; size as usize];
                let text = file
                    .read_exact_at(&mut buf, 0)
                    .ok()
                    .and_then(|_| String::from_utf8(buf).ok());
                s.keymap = text
                    .as_deref()
                    .and_then(Keyboard::from_text)
                    .or_else(Keyboard::us);
            }
            E::Enter { serial, .. } => {
                s.clip.serial = serial;
                s.input.push(InputEvent::Focus(true))
            }
            E::Leave { .. } => s.input.push(InputEvent::Focus(false)),
            E::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(k) = &mut s.keymap {
                    k.set_mods(mods_depressed, mods_latched, mods_locked, group);
                    s.input.push(InputEvent::Mods(k.mods()));
                }
            }
            E::Key {
                time,
                key,
                state,
                serial,
            } => {
                s.clip.serial = serial;
                let pressed = state == WEnum::Value(wl_keyboard::KeyState::Pressed);
                let (keysym, name, text, mods) = match &s.keymap {
                    Some(k) => {
                        let (sym, name, text) = k.key(key);
                        (sym, name, text, k.mods())
                    }
                    None => (0, String::new(), None, Mods::default()),
                };
                s.input.push(InputEvent::Key(KeyEvent {
                    keysym,
                    name,
                    text: if pressed { text } else { None },
                    pressed,
                    mods,
                    code: key,
                    time_ms: time,
                }));
            }
            E::RepeatInfo { rate, delay } => s.input.push(InputEvent::KeyRepeat {
                rate,
                delay_ms: delay,
            }),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore zwp_tablet_manager_v2::ZwpTabletManagerV2);
// the tablets: their names and USB ids, for the app to know the maker (Wacom, XP-Pen,
// Huion) and name the pad after the tablet
impl Dispatch<zwp_tablet_v2::ZwpTabletV2, ()> for State {
    fn event(
        s: &mut Self,
        tablet: &zwp_tablet_v2::ZwpTabletV2,
        e: zwp_tablet_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_v2::Event as E;
        match e {
            E::Name { name } => s.tablets.entry(tablet.id()).or_default().name = name,
            E::Id { vid, pid } => {
                let t = s.tablets.entry(tablet.id()).or_default();
                t.vid = vid as u16;
                t.pid = pid as u16;
            }
            E::Removed => {
                s.tablets.remove(&tablet.id());
            }
            _ => {}
        }
    }
}

/// A pad control's number among those of its kind (in the order they arrived).
fn pad_index(list: &mut Vec<ObjectId>, id: ObjectId) -> u32 {
    match list.iter().position(|x| *x == id) {
        Some(i) => i as u32,
        None => {
            list.push(id);
            (list.len() - 1) as u32
        }
    }
}

impl Dispatch<zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2, ()> for State {
    fn event(
        s: &mut Self,
        ring: &zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2,
        e: zwp_tablet_pad_ring_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_pad_ring_v2::Event as E;
        let i = pad_index(&mut s.pad_rings, ring.id());
        match e {
            E::Angle { degrees } => {
                // (the change since the last angle, the short way round)
                if let Some(was) = s.pad_ring_at.insert(i, degrees) {
                    let d = (degrees - was + 540.0).rem_euclid(360.0) - 180.0;
                    if d != 0.0 {
                        s.input
                            .push(InputEvent::Pad(PadEvent::Ring { ring: i, delta: d }));
                    }
                }
            }
            E::Stop => {
                s.pad_ring_at.remove(&i);
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2, ()> for State {
    fn event(
        s: &mut Self,
        strip: &zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2,
        e: zwp_tablet_pad_strip_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_pad_strip_v2::Event as E;
        let i = pad_index(&mut s.pad_strips, strip.id());
        match e {
            E::Position { position } => {
                let at = position as f64 / 65535.0;
                if let Some(was) = s.pad_strip_at.insert(i, at) {
                    let d = at - was;
                    if d != 0.0 {
                        s.input
                            .push(InputEvent::Pad(PadEvent::Strip { strip: i, delta: d }));
                    }
                }
            }
            E::Stop => {
                s.pad_strip_at.remove(&i);
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2, ()> for State {
    fn event(
        s: &mut Self,
        dial: &zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2,
        e: zwp_tablet_pad_dial_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_pad_dial_v2::Event as E;
        let i = pad_index(&mut s.pad_dials, dial.id());
        if let E::Delta { value120 } = e {
            s.input.push(InputEvent::Pad(PadEvent::Dial {
                dial: i,
                delta: value120 as f64 / 120.0,
            }));
        }
    }
}

impl Dispatch<zwp_tablet_seat_v2::ZwpTabletSeatV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &zwp_tablet_seat_v2::ZwpTabletSeatV2,
        _: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // tablets, tools and pads arrive as new objects (below)
    }
    event_created_child!(State, zwp_tablet_seat_v2::ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (zwp_tablet_v2::ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (zwp_tablet_tool_v2::ZwpTabletToolV2, ()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (zwp_tablet_pad_v2::ZwpTabletPadV2, ()),
    ]);
}

impl Dispatch<zwp_tablet_pad_v2::ZwpTabletPadV2, ()> for State {
    fn event(
        s: &mut Self,
        _: &zwp_tablet_pad_v2::ZwpTabletPadV2,
        e: zwp_tablet_pad_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // the tablet's own buttons (its rings, strips and dials: their own objects)
        if let zwp_tablet_pad_v2::Event::Button { button, state, .. } = e {
            s.input.push(InputEvent::Pad(PadEvent::Button {
                button,
                pressed: matches!(state, WEnum::Value(zwp_tablet_pad_v2::ButtonState::Pressed)),
            }));
        }
    }
    event_created_child!(State, zwp_tablet_pad_v2::ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (zwp_tablet_pad_group_v2::ZwpTabletPadGroupV2, ()),
    ]);
}

impl Dispatch<zwp_tablet_pad_group_v2::ZwpTabletPadGroupV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &zwp_tablet_pad_group_v2::ZwpTabletPadGroupV2,
        _: zwp_tablet_pad_group_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    event_created_child!(State, zwp_tablet_pad_group_v2::ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2, ()),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2, ()),
        zwp_tablet_pad_group_v2::EVT_DIAL_OPCODE => (zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2, ()),
    ]);
}

impl Dispatch<zwp_tablet_tool_v2::ZwpTabletToolV2, ()> for State {
    fn event(
        s: &mut Self,
        tool: &zwp_tablet_tool_v2::ZwpTabletToolV2,
        e: zwp_tablet_tool_v2::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use zwp_tablet_tool_v2::{ButtonState, Event as E, Type};
        let piece = match e {
            E::Type {
                tool_type: WEnum::Value(t),
            } => PenPiece::Type(match t {
                Type::Eraser => PenTool::Eraser,
                Type::Brush => PenTool::Brush,
                Type::Pencil => PenTool::Pencil,
                Type::Airbrush => PenTool::Airbrush,
                Type::Finger => PenTool::Finger,
                Type::Mouse => PenTool::Mouse,
                Type::Lens => PenTool::Lens,
                _ => PenTool::Pen,
            }),
            E::HardwareSerial {
                hardware_serial_hi,
                hardware_serial_lo,
            } => PenPiece::Serial(((hardware_serial_hi as u64) << 32) | hardware_serial_lo as u64),
            E::ProximityIn { serial, .. } => {
                if s.cursor_hidden {
                    tool.set_cursor(serial, None, 0, 0);
                } else if s.cursor_resize
                    && let Some(m) = &s.shapes
                {
                    // (the pen comes in over a grip: its arrows, as the pointer's)
                    let d = m.get_tablet_tool_v2(tool, qh, ());
                    d.set_shape(serial, shape_of(true));
                    d.destroy();
                }
                s.pen_serials.insert(tool.id(), (tool.clone(), serial));
                PenPiece::ProximityIn
            }
            E::ProximityOut => PenPiece::ProximityOut,
            E::Down { serial } => {
                s.clip.serial = serial;
                PenPiece::Down
            }
            E::Up => PenPiece::Up,
            E::Motion { x, y } => PenPiece::Motion(x, y),
            E::Pressure { pressure } => PenPiece::Pressure(pressure),
            E::Distance { distance } => PenPiece::Distance(distance),
            E::Tilt { tilt_x, tilt_y } => PenPiece::Tilt(tilt_x, tilt_y),
            E::Rotation { degrees } => PenPiece::Rotation(degrees),
            E::Button { button, state, .. } => {
                PenPiece::Button(button, state == WEnum::Value(ButtonState::Pressed))
            }
            E::Frame { time } => PenPiece::Frame(time),
            E::Removed => {
                s.pen_serials.remove(&tool.id());
                s.pens.remove(&tool.id());
                return;
            }
            _ => return,
        };
        let out = s.pens.entry(tool.id()).or_default().take(piece);
        s.input.extend(out.into_iter().map(InputEvent::Pen));
    }
}
