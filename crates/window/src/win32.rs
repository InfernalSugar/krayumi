//! The window on Win32 (Windows), with the same API as the Wayland one.
//!
//! - **Size and scale:** per-monitor DPI aware (v2): drawn at the monitor's real pixel
//!   density, the scale following the monitor the window is on (`WM_DPICHANGED`).
//! - **Frames:** a Vulkan swapchain on the window ([`krayumi_gpu::swapchain`]), FIFO: a
//!   frame waits for the display's refresh when the queue is full.
//! - **Pacing:** a frame is wanted once the display has shown the last one: the next vblank
//!   is predicted from the desktop compositor's timing (DWM), so the window runs at the
//!   monitor's rate and the pacer sees when each frame reached the screen.
//! - **Input:** the mouse through its own messages; pens (pressure, tilt, rotation, the
//!   barrel button and eraser) and touch through `WM_POINTER`; keys as the keysym names the
//!   app knows from xkb ("a", "Escape", "bracketleft"…), with the text they type in the
//!   current layout.
//! - **Clipboard:** text (`CF_UNICODETEXT`) and pictures (the registered "PNG" format), read
//!   at once and handed to the app as the Wayland window's later events are. Files dropped
//!   from Explorer arrive as [`InputEvent::Dropped`].

use std::ffi::c_void;
use std::sync::Arc;

use krayumi_gpu::swapchain::Swapchain;
use krayumi_gpu::{FrameImage, Gpu};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
    ValidateRect,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerPenInfo, GetPointerTouchInfo, GetPointerType, POINTER_FLAG_INCONTACT,
    POINTER_FLAG_INRANGE, POINTER_PEN_INFO, POINTER_TOUCH_INFO,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::clock;
use crate::input::*;

#[derive(Debug)]
pub enum Error {
    /// a Win32 call failed
    Win32(String),
    /// the system lacks something the window needs
    Missing(&'static str),
    Gpu(krayumi_gpu::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Win32(e) => write!(f, "Windows: {e}"),
            Error::Missing(w) => write!(f, "Windows has no {w}"),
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

pub type Result<T> = std::result::Result<T, Error>;

fn last_error(call: &str) -> Error {
    // SAFETY: reads the thread's last error
    Error::Win32(format!("{call}: error {}", unsafe { GetLastError() }))
}

/// A frame the display showed.
#[derive(Debug, Clone, Copy)]
pub struct Presented {
    /// which frame (as `present` numbered it)
    pub frame: u64,
    /// when it reached the screen ([`clock::now_ns`]'s clock), ns
    pub at_ns: u64,
    /// the display's refresh period then, ns (0: unknown)
    pub refresh_ns: u32,
}

/// One monitor.
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub name: String,
    /// its refresh, mHz
    pub refresh_mhz: i32,
    pub width: i32,
    pub height: i32,
}

/// A monitor to go full screen on (Windows: always the one the window is on).
pub struct Monitor;

/// Called with the next window's handle just before it first shows (assistive technology's
/// adapter attaches there: it must before the window is visible).
static BEFORE_SHOW: std::sync::Mutex<Option<Box<dyn FnOnce(isize) + Send>>> =
    std::sync::Mutex::new(None);

/// `f` runs with the next window's handle (HWND) just before it shows.
pub fn before_show(f: Box<dyn FnOnce(isize) + Send>) {
    if let Ok(mut g) = BEFORE_SHOW.lock() {
        *g = Some(f);
    }
}

/// How a window opens.
#[derive(Debug, Clone)]
pub struct Options {
    pub title: String,
    /// the app's id (Windows groups windows by the executable; kept for the same API)
    pub app_id: String,
    /// its size (logical pixels)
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

/// Ends the window's wait from any thread.
#[derive(Clone)]
pub struct Waker(Arc<Event>);

struct Event(HANDLE);
// SAFETY: an event handle may be signalled from any thread
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Waker {
    pub fn wake(&self) {
        // SAFETY: a live event handle (the window holds one too)
        unsafe { SetEvent(self.0.0) };
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

/// What the window procedure writes to (behind the window's user data).
struct State {
    open: bool,
    close_asks: bool,
    close_asked: bool,
    /// client size, physical pixels
    size: (u32, u32),
    dpi: u32,
    maximized: bool,
    fullscreen: bool,
    /// the window's place and style before going full screen
    before_full: Option<(isize, RECT)>,
    input: Vec<InputEvent>,
    cursor_hidden: bool,
    cursor_resize: bool,
    /// the mouse is over the window (WM_MOUSELEAVE asked for)
    mouse_in: bool,
    buttons: u32,
    /// the pen's last state, per pointer id: (touching, in range)
    pens: std::collections::HashMap<u32, (bool, bool)>,
    /// Wintab, when chosen over Windows Ink ([`Window::set_wintab`]) and there
    wintab: Option<crate::win32_wintab::Wintab>,
    mods: Mods,
}

impl State {
    fn scale(&self) -> f64 {
        self.dpi as f64 / 96.0
    }
}

pub struct Window {
    hwnd: HWND,
    hinstance: HINSTANCE,
    st: Box<State>,
    swap: Option<Swapchain>,
    /// the swapchain's size
    swap_size: (u32, u32),
    wake: Arc<Event>,
    frame: u64,
    /// presented frames not yet taken: (frame, predicted vblank)
    presented: Vec<Presented>,
    /// when the next frame is wanted (ns): the vblank after the last present
    next_frame_ns: u64,
    asked_at: u64,
    refresh_ns: u32,
}

const CLASS: &[u16] = &[
    b'K' as u16,
    b'r' as u16,
    b'a' as u16,
    b'y' as u16,
    b'u' as u16,
    b'm' as u16,
    b'i' as u16,
    0,
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Window {
    /// A window titled `title`, its size the default.
    pub fn new(gpu: &Gpu, title: &str) -> Result<Window> {
        Window::open(
            gpu,
            Options {
                title: title.into(),
                ..Default::default()
            },
        )
    }

    pub fn open(gpu: &Gpu, opts: Options) -> Result<Window> {
        // SAFETY: plain Win32 calls; the State box outlives the window (dropped after it)
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hinstance = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: LoadIconW(hinstance, 1 as _),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: CLASS.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            // (registering twice fails harmlessly: a second window shares the class)
            RegisterClassExW(&wc);
            let mut st = Box::new(State {
                open: true,
                close_asks: false,
                close_asked: false,
                size: (0, 0),
                dpi: 96,
                maximized: false,
                fullscreen: false,
                before_full: None,
                input: Vec::new(),
                cursor_hidden: false,
                cursor_resize: false,
                mouse_in: false,
                buttons: 0,
                pens: Default::default(),
                wintab: None,
                mods: Mods::default(),
            });
            let title = wide(&opts.title);
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                CLASS.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                opts.size.0 as i32,
                opts.size.1 as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                (&mut *st as *mut State) as *const c_void,
            );
            if hwnd.is_null() {
                return Err(last_error("CreateWindowExW"));
            }
            // the size asked for, in logical pixels at the monitor's scale
            st.dpi = GetDpiForWindow(hwnd).max(96);
            let k = st.scale();
            let mut r = RECT {
                left: 0,
                top: 0,
                right: (opts.size.0 as f64 * k).round() as i32,
                bottom: (opts.size.1 as f64 * k).round() as i32,
            };
            AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, 0, WS_EX_APPWINDOW);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOMOVE | SWP_NOZORDER,
            );
            DragAcceptFiles(hwnd, 1);
            if let Some(f) = BEFORE_SHOW.lock().ok().and_then(|mut g| g.take()) {
                f(hwnd as isize);
            }
            ShowWindow(
                hwnd,
                if opts.maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOW
                },
            );
            let mut cr = RECT::default();
            GetClientRect(hwnd, &mut cr);
            st.size = (
                (cr.right - cr.left).max(1) as u32,
                (cr.bottom - cr.top).max(1) as u32,
            );
            let ev = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
            if ev.is_null() {
                DestroyWindow(hwnd);
                return Err(last_error("CreateEventW"));
            }
            let swap =
                Swapchain::new(gpu, hinstance as isize, hwnd as isize, st.size.0, st.size.1)?;
            let swap_size = (swap.width, swap.height);
            let mut w = Window {
                hwnd,
                hinstance,
                st,
                swap: Some(swap),
                swap_size,
                wake: Arc::new(Event(ev)),
                frame: 0,
                presented: Vec::new(),
                next_frame_ns: 0,
                asked_at: clock::now_ns(),
                refresh_ns: 0,
            };
            w.refresh_ns = w.dwm_refresh().unwrap_or(0);
            w.st.input.push(InputEvent::Focus(true));
            Ok(w)
        }
    }

    /// The desktop compositor's refresh period (ns), and its next vblank on our clock.
    fn dwm_timing(&self) -> Option<(u32, u64)> {
        let mut t: DWM_TIMING_INFO = unsafe { std::mem::zeroed() };
        t.cbSize = std::mem::size_of::<DWM_TIMING_INFO>() as u32;
        // SAFETY: fills the struct; null: the whole desktop's timing
        if unsafe { DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut t) } != 0 {
            return None;
        }
        let mut f = 0i64;
        // SAFETY: writes one i64
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut f) };
        let f = f.max(1) as u128;
        let ns = |qpc: u64| (qpc as u128 * 1_000_000_000 / f) as u64;
        let period = ns(t.qpcRefreshPeriod);
        if period == 0 {
            return None;
        }
        Some((period.min(u32::MAX as u64) as u32, ns(t.qpcVBlank)))
    }

    fn dwm_refresh(&self) -> Option<u32> {
        self.dwm_timing().map(|t| t.0)
    }

    /// Wait until something happens (a message, a wake, a frame wanted).
    pub fn wait(&mut self) -> Result<()> {
        self.wait_until(u64::MAX).map(|_| ())
    }

    /// Wait until something happens or `deadline_ns` ([`clock::now_ns`]) passes. True if
    /// something happened.
    pub fn wait_until(&mut self, deadline_ns: u64) -> Result<bool> {
        let now = clock::now_ns();
        // (a frame due sooner ends the wait too)
        let until = if self.wants_frame() {
            now
        } else {
            deadline_ns.min(self.next_frame_ns.max(now))
        };
        let ms = if until == u64::MAX {
            INFINITE
        } else {
            (until.saturating_sub(now) / 1_000_000).min(u32::MAX as u64 - 1) as u32
        };
        let handles = [self.wake.0];
        // SAFETY: one live event handle; waits for it or any message
        let r = unsafe {
            MsgWaitForMultipleObjectsEx(1, handles.as_ptr(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        let woken = r == WAIT_OBJECT_0;
        let before = self.st.input.len();
        self.pump();
        Ok(woken || self.st.input.len() > before || self.wants_frame())
    }

    fn pump(&mut self) {
        // SAFETY: the window's own message loop, on its thread
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    self.st.open = false;
                    break;
                }
                DispatchMessageW(&msg);
            }
        }
    }

    pub fn waker(&self) -> Waker {
        Waker(self.wake.clone())
    }

    /// Drags `paths` out of the window to another app (Explorer, the desktop, a chat or
    /// mail app), as files, through OLE's drag and drop: call while the pointer's button that
    /// began it is held. It returns once the drag ends (OLE's own loop runs it), true when the
    /// files were dropped somewhere. The button's release went to the drag, not the window,
    /// so it's handed to the app here.
    pub fn start_file_drag(&mut self, paths: &[std::path::PathBuf]) -> bool {
        let dropped = crate::win32_drag::drag_files(paths);
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: plain calls on our own window
        unsafe {
            GetCursorPos(&mut p);
            ScreenToClient(self.hwnd, &mut p);
        }
        let k = self.st.scale();
        self.st.buttons = 0;
        self.st
            .input
            .push(InputEvent::Pointer(PointerEvent::Button {
                button: 0x110,
                pressed: false,
                x: p.x as f64 / k,
                y: p.y as f64 / k,
                time_ms: now_ms(),
            }));
        dropped
    }

    /// Puts a picture on the system's clipboard, transparency kept: as a `CF_DIBV5` bitmap
    /// (straight RGBA `rgba`, `w` × `h`) and as the registered "PNG" format (`png`), which
    /// apps that keep transparency read first.
    pub fn set_clipboard_picture(&mut self, rgba: &[u8], w: u32, h: u32, png: Vec<u8>) -> bool {
        use windows_sys::Win32::Graphics::Gdi::{BI_BITFIELDS, BITMAPV5HEADER};
        if rgba.len() != (w * h * 4) as usize || w == 0 || h == 0 {
            return false;
        }
        // the bitmap: its header, then BGRA rows from the bottom up
        let mut head: BITMAPV5HEADER = unsafe { std::mem::zeroed() };
        head.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
        head.bV5Width = w as i32;
        head.bV5Height = h as i32;
        head.bV5Planes = 1;
        head.bV5BitCount = 32;
        head.bV5Compression = BI_BITFIELDS;
        head.bV5SizeImage = w * h * 4;
        head.bV5RedMask = 0x00FF_0000;
        head.bV5GreenMask = 0x0000_FF00;
        head.bV5BlueMask = 0x0000_00FF;
        head.bV5AlphaMask = 0xFF00_0000;
        // LCS_sRGB
        head.bV5CSType = 0x7352_4742;
        let mut dib = Vec::with_capacity(head.bV5Size as usize + rgba.len());
        // SAFETY: the header is plain data
        dib.extend_from_slice(unsafe {
            std::slice::from_raw_parts(
                &head as *const BITMAPV5HEADER as *const u8,
                std::mem::size_of::<BITMAPV5HEADER>(),
            )
        });
        for y in (0..h as usize).rev() {
            for p in rgba[y * w as usize * 4..(y + 1) * w as usize * 4]
                .as_chunks::<4>()
                .0
            {
                dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        let png_format: Vec<u16> = "PNG\0".encode_utf16().collect();
        // SAFETY: the clipboard opened, filled with moveable global copies, closed
        unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return false;
            }
            EmptyClipboard();
            let put = |format: u32, bytes: &[u8]| -> bool {
                let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                if h.is_null() {
                    return false;
                }
                let p = GlobalLock(h) as *mut u8;
                if p.is_null() {
                    return false;
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
                GlobalUnlock(h);
                !SetClipboardData(format, h).is_null()
            };
            let a = put(windows_sys::Win32::System::Ole::CF_DIBV5 as u32, &dib);
            let pf = RegisterClipboardFormatW(png_format.as_ptr());
            let b = pf != 0 && put(pf, &png);
            CloseClipboard();
            a || b
        }
    }

    /// Puts `text` on the system's clipboard.
    pub fn set_clipboard(&mut self, text: &str) -> bool {
        let w = wide(text);
        // SAFETY: the clipboard opened, filled with a moveable global copy, closed
        unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return false;
            }
            EmptyClipboard();
            let bytes = w.len() * 2;
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
            let ok = !h.is_null() && {
                let p = GlobalLock(h) as *mut u16;
                if p.is_null() {
                    false
                } else {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(h);
                    !SetClipboardData(CF_UNICODETEXT as u32, h).is_null()
                }
            };
            CloseClipboard();
            ok
        }
    }

    /// Reads the clipboard's text: it comes as [`InputEvent::Paste`] (false: none).
    pub fn request_paste(&mut self) -> bool {
        // SAFETY: the clipboard opened, its text read while locked, closed
        let text = unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return false;
            }
            let h = GetClipboardData(CF_UNICODETEXT as u32);
            let mut out = None;
            if !h.is_null() {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    let n = GlobalSize(h) / 2;
                    let s = std::slice::from_raw_parts(p, n);
                    let end = s.iter().position(|&c| c == 0).unwrap_or(n);
                    out = Some(String::from_utf16_lossy(&s[..end]));
                    GlobalUnlock(h);
                }
            }
            CloseClipboard();
            out
        };
        match text {
            Some(t) => {
                self.st.input.push(InputEvent::Paste(t));
                true
            }
            None => false,
        }
    }

    fn png_format() -> u32 {
        let name = wide("PNG");
        // SAFETY: a nul-terminated name
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    /// Whether the clipboard holds a picture (as PNG).
    pub fn clipboard_has_picture(&self) -> bool {
        // SAFETY: a format query
        unsafe { IsClipboardFormatAvailable(Self::png_format()) != 0 }
    }

    /// Reads the clipboard's picture: it comes as [`InputEvent::PastePicture`].
    pub fn request_picture(&mut self) -> bool {
        // SAFETY: the clipboard opened, its PNG copied while locked, closed
        let bytes = unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return false;
            }
            let h = GetClipboardData(Self::png_format());
            let mut out = None;
            if !h.is_null() {
                let p = GlobalLock(h) as *const u8;
                if !p.is_null() {
                    out = Some(std::slice::from_raw_parts(p, GlobalSize(h)).to_vec());
                    GlobalUnlock(h);
                }
            }
            CloseClipboard();
            out
        };
        match bytes {
            Some(b) => {
                self.st.input.push(InputEvent::PastePicture(b));
                true
            }
            None => false,
        }
    }

    /// Handle what's arrived without waiting.
    pub fn poll(&mut self) -> Result<()> {
        self.pump();
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.st.open
    }

    /// Reads the pen through Wintab (the tablet driver's own interface) instead of Windows
    /// Ink, or back. True when Wintab is in use (false: asked off, or no driver offers it).
    pub fn set_wintab(&mut self, on: bool) -> bool {
        if on && self.st.wintab.is_none() {
            self.st.wintab = crate::win32_wintab::Wintab::open(self.hwnd);
            if let Some(w) = &self.st.wintab {
                w.activate(true);
            }
        } else if !on {
            self.st.wintab = None;
        }
        self.st.wintab.is_some()
    }

    /// What a pen tablet's surface covers, through Wintab (#1130): true when it's in use
    /// (Windows Ink maps the tablet as the driver's control panel says).
    pub fn set_tablet_mapping(&mut self, m: TabletMapping) -> bool {
        match self.st.wintab.as_mut() {
            Some(w) => {
                w.mapping = m;
                true
            }
            None => false,
        }
    }

    /// The on-screen keyboard while typing (#1163): Windows shows its touch keyboard by
    /// itself for a touch tap; nothing to do here.
    pub fn set_text_input(&mut self, _field: Option<u64>) {}

    /// The pen tablets known (Wintab's, while it's in use; Windows Ink names none).
    pub fn tablets(&self) -> Vec<TabletInfo> {
        self.st
            .wintab
            .as_ref()
            .map(|w| TabletInfo {
                name: w.name.clone(),
                ..Default::default()
            })
            .into_iter()
            .collect()
    }

    /// Hides the arrow over the window (the app draws its own), or brings it back.
    pub fn set_cursor_hidden(&mut self, hidden: bool) {
        if self.st.cursor_hidden != hidden {
            self.st.cursor_hidden = hidden;
            self.refresh_cursor();
        }
    }

    /// Left-right resize arrows (a timeline cel's edge), or back to the usual one.
    pub fn set_cursor_resize(&mut self, resize: bool) {
        if self.st.cursor_resize != resize {
            self.st.cursor_resize = resize;
            self.refresh_cursor();
        }
    }

    fn refresh_cursor(&self) {
        // SAFETY: setting the cursor shown now, on the window's thread
        unsafe { SetCursor(cursor_for(&self.st)) };
    }

    /// From now on the close button only asks (see [`Window::take_close_request`]).
    pub fn ask_before_closing(&mut self) {
        self.st.close_asks = true;
    }

    pub fn take_close_request(&mut self) -> bool {
        std::mem::take(&mut self.st.close_asked)
    }

    pub fn close(&mut self) {
        self.st.open = false;
    }

    /// Whether a frame is wanted now: the display has shown the last one.
    pub fn wants_frame(&self) -> bool {
        clock::now_ns() >= self.next_frame_ns
    }

    pub fn frame_asked_at(&self) -> u64 {
        self.asked_at.max(self.next_frame_ns)
    }

    /// The window's size in logical pixels.
    pub fn logical_size(&self) -> (u32, u32) {
        let k = self.st.scale();
        (
            (self.st.size.0 as f64 / k).round().max(1.0) as u32,
            (self.st.size.1 as f64 / k).round().max(1.0) as u32,
        )
    }

    pub fn maximized(&self) -> bool {
        self.st.maximized
    }

    pub fn fullscreen(&self) -> bool {
        self.st.fullscreen
    }

    pub fn scale(&self) -> f64 {
        self.st.scale()
    }

    /// The window's size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.st.size
    }

    /// The monitor the window is on.
    pub fn outputs(&self) -> Vec<Output> {
        // SAFETY: the window's monitor and its rectangle
        unsafe {
            let m = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(m, &mut mi);
            vec![Output {
                name: "monitor".into(),
                refresh_mhz: self
                    .refresh_ns
                    .checked_div(1)
                    .filter(|&n| n > 0)
                    .map_or(0, |n| (1e12 / n as f64).round() as i32),
                width: mi.rcMonitor.right - mi.rcMonitor.left,
                height: mi.rcMonitor.bottom - mi.rcMonitor.top,
            }]
        }
    }

    /// The display's refresh period (ns), when known.
    pub fn refresh_ns(&self) -> Option<u32> {
        (self.refresh_ns > 0).then_some(self.refresh_ns)
    }

    pub fn take_presented(&mut self) -> Vec<Presented> {
        let now = clock::now_ns();
        let (due, later): (Vec<_>, Vec<_>) = self.presented.drain(..).partition(|p| p.at_ns <= now);
        self.presented = later;
        due
    }

    pub fn take_input(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.st.input)
    }

    /// Frames dropped (none here: FIFO shows each).
    pub fn discarded(&self) -> u32 {
        0
    }

    /// Full screen (borderless, on the monitor the window is on), or back.
    pub fn set_fullscreen(&mut self, on: Option<Option<&Monitor>>) {
        let want = on.is_some();
        if want == self.st.fullscreen {
            return;
        }
        // SAFETY: the window's own style and place, on its thread
        unsafe {
            if want {
                let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let mut r = RECT::default();
                GetWindowRect(self.hwnd, &mut r);
                self.st.before_full = Some((style, r));
                let m = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                GetMonitorInfoW(m, &mut mi);
                SetWindowLongPtrW(
                    self.hwnd,
                    GWL_STYLE,
                    style & !(WS_OVERLAPPEDWINDOW as isize) | WS_POPUP as isize,
                );
                let mr = mi.rcMonitor;
                SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    mr.left,
                    mr.top,
                    mr.right - mr.left,
                    mr.bottom - mr.top,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
                );
            } else if let Some((style, r)) = self.st.before_full.take() {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, style);
                SetWindowPos(
                    self.hwnd,
                    std::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOZORDER,
                );
            }
        }
        self.st.fullscreen = want;
    }

    pub fn set_maximized(&mut self, on: bool) {
        // SAFETY: shows the window maximized or restored
        unsafe { ShowWindow(self.hwnd, if on { SW_MAXIMIZE } else { SW_RESTORE }) };
    }

    /// The image to draw the next frame into (the swapchain made again first if the window
    /// changed size).
    pub fn acquire(&mut self, gpu: &Gpu) -> Result<&FrameImage> {
        let size = self.st.size;
        let swap = self.swap.as_mut().ok_or(Error::Missing("swapchain"))?;
        if size != self.swap_size || swap.width != size.0 || swap.height != size.1 {
            swap.resize(gpu, size.0, size.1)?;
            self.swap_size = size;
        }
        for _ in 0..3 {
            let swap = self.swap.as_mut().unwrap();
            // (the borrow ends before a resize)
            let ok = swap.acquire(gpu)?.is_some();
            if ok {
                break;
            }
            swap.resize(gpu, size.0, size.1)?;
        }
        let swap = self.swap.as_mut().unwrap();
        swap.acquire(gpu)?.ok_or(Error::Missing(
            "a swapchain image (the window keeps changing size)",
        ))
    }

    /// Whether the window can be shown as Display P3 (#398): the driver offers a Display P3
    /// swapchain on its monitor.
    pub fn can_show_p3(&self, gpu: &Gpu) -> bool {
        self.swap.as_ref().is_some_and(|s| s.can_show_p3(gpu))
    }

    /// The window's pixels shown as Display P3 (`true`; the interface must be drawn in P3
    /// numbers then) or sRGB, from the next frame (the swapchain is made again). Returns
    /// whether they're Display P3 now.
    pub fn set_p3(&mut self, gpu: &Gpu, on: bool) -> bool {
        let on = on && self.can_show_p3(gpu);
        self.swap
            .as_mut()
            .is_some_and(|s| s.set_p3(gpu, on).unwrap_or(false))
    }

    /// The clock presentation times are on (Windows: the performance counter).
    pub fn clock_id(&self) -> u32 {
        0
    }

    /// Shows the frame drawn since [`Window::acquire`]. Returns its number.
    pub fn present(&mut self) -> Result<u64> {
        let swap = self.swap.as_mut().ok_or(Error::Missing("swapchain"))?;
        if !swap.present()? {
            // out of date: made again at the next acquire
            self.swap_size = (0, 0);
        }
        self.frame += 1;
        let now = clock::now_ns();
        let (period, vblank) = self
            .dwm_timing()
            .unwrap_or((self.refresh_ns.max(16_666_667), now));
        self.refresh_ns = period;
        let p = period as u64;
        // the next vblank after now: when this frame shows, and when the next is wanted
        let next = if vblank > now {
            vblank
        } else {
            vblank + ((now - vblank) / p + 1) * p
        };
        self.presented.push(Presented {
            frame: self.frame,
            at_ns: next,
            refresh_ns: period,
        });
        self.next_frame_ns = next.saturating_sub(p / 4);
        self.asked_at = self.next_frame_ns;
        Ok(self.frame)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // the swapchain (its surface) goes before its window
        drop(self.swap.take());
        // SAFETY: the window and its event, once
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            CloseHandle(self.wake.0);
            let _ = self.hinstance;
        }
    }
}

fn cursor_for(st: &State) -> HCURSOR {
    // SAFETY: system cursors
    unsafe {
        if st.cursor_hidden {
            std::ptr::null_mut()
        } else if st.cursor_resize {
            LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE)
        } else {
            LoadCursorW(std::ptr::null_mut(), IDC_ARROW)
        }
    }
}

fn now_ms() -> u32 {
    (clock::now_ns() / 1_000_000) as u32
}

fn mods_now() -> Mods {
    // SAFETY: reads the keyboard's state for this thread
    let down = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk as i32) } < 0;
    Mods {
        shift: down(VK_SHIFT),
        ctrl: down(VK_CONTROL),
        alt: down(VK_MENU),
        logo: down(VK_LWIN) || down(VK_RWIN),
        // SAFETY: as above (the toggle bit)
        caps_lock: unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0,
    }
}

fn lparam_xy(l: LPARAM) -> (i32, i32) {
    (
        (l & 0xffff) as i16 as i32,
        ((l >> 16) & 0xffff) as i16 as i32,
    )
}

/// A key as xkb names it (the app's shortcuts and text fields know those names), and its
/// keysym: named keys from a table, others from the character the layout gives the key.
fn key_name(vk: u32, scan: u32) -> (u32, String) {
    let named = match vk as VIRTUAL_KEY {
        VK_ESCAPE => Some((0xff1b, "Escape")),
        VK_BACK => Some((0xff08, "BackSpace")),
        VK_TAB => Some((0xff09, "Tab")),
        VK_RETURN => Some((0xff0d, "Return")),
        VK_SPACE => Some((0x20, "space")),
        VK_DELETE => Some((0xffff, "Delete")),
        VK_INSERT => Some((0xff63, "Insert")),
        VK_HOME => Some((0xff50, "Home")),
        VK_END => Some((0xff57, "End")),
        VK_PRIOR => Some((0xff55, "Prior")),
        VK_NEXT => Some((0xff56, "Next")),
        VK_LEFT => Some((0xff51, "Left")),
        VK_UP => Some((0xff52, "Up")),
        VK_RIGHT => Some((0xff53, "Right")),
        VK_DOWN => Some((0xff54, "Down")),
        VK_LSHIFT | VK_SHIFT => Some((0xffe1, "Shift_L")),
        VK_RSHIFT => Some((0xffe2, "Shift_R")),
        VK_LCONTROL | VK_CONTROL => Some((0xffe3, "Control_L")),
        VK_RCONTROL => Some((0xffe4, "Control_R")),
        VK_LMENU | VK_MENU => Some((0xffe9, "Alt_L")),
        VK_RMENU => Some((0xffea, "Alt_R")),
        VK_LWIN => Some((0xffeb, "Super_L")),
        VK_RWIN => Some((0xffec, "Super_R")),
        VK_CAPITAL => Some((0xffe5, "Caps_Lock")),
        VK_APPS => Some((0xff67, "Menu")),
        VK_NUMPAD0 => Some((0xffb0, "KP_0")),
        VK_NUMPAD1 => Some((0xffb1, "KP_1")),
        VK_NUMPAD2 => Some((0xffb2, "KP_2")),
        VK_NUMPAD3 => Some((0xffb3, "KP_3")),
        VK_NUMPAD4 => Some((0xffb4, "KP_4")),
        VK_NUMPAD5 => Some((0xffb5, "KP_5")),
        VK_NUMPAD6 => Some((0xffb6, "KP_6")),
        VK_NUMPAD7 => Some((0xffb7, "KP_7")),
        VK_NUMPAD8 => Some((0xffb8, "KP_8")),
        VK_NUMPAD9 => Some((0xffb9, "KP_9")),
        VK_ADD => Some((0xffab, "KP_Add")),
        VK_SUBTRACT => Some((0xffad, "KP_Subtract")),
        VK_MULTIPLY => Some((0xffaa, "KP_Multiply")),
        VK_DIVIDE => Some((0xffaf, "KP_Divide")),
        VK_DECIMAL => Some((0xffae, "KP_Decimal")),
        _ => None,
    };
    if let Some((sym, name)) = named {
        // (the keypad's Enter is the extended Return)
        if vk == VK_RETURN as u32 && scan & 0x100 != 0 {
            return (0xff8d, "KP_Enter".into());
        }
        return (sym, name.into());
    }
    if (VK_F1 as u32..=VK_F24 as u32).contains(&vk) {
        let n = vk - VK_F1 as u32 + 1;
        return (0xffbe + n - 1, format!("F{n}"));
    }
    // the character the key types with no modifiers, in the current layout
    // SAFETY: a mapping query
    let ch = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR) } & 0xffff;
    let c = char::from_u32(ch).unwrap_or('\0').to_ascii_lowercase();
    let name = match c {
        'a'..='z' | '0'..='9' => c.to_string(),
        ',' => "comma".into(),
        '.' => "period".into(),
        '[' => "bracketleft".into(),
        ']' => "bracketright".into(),
        '-' => "minus".into(),
        '=' => "equal".into(),
        '+' => "plus".into(),
        '/' => "slash".into(),
        '\\' => "backslash".into(),
        ';' => "semicolon".into(),
        '\'' => "apostrophe".into(),
        '`' => "grave".into(),
        '?' => "question".into(),
        '\0' => return (0, String::new()),
        other => other.to_string(),
    };
    (c as u32, name)
}

/// What the key types now, in the current layout (with the modifiers held), without
/// touching the keyboard's dead-key state.
fn key_text(vk: u32, scan: u32) -> Option<String> {
    let mut keys = [0u8; 256];
    let mut buf = [0u16; 8];
    // SAFETY: reads the keyboard state, converts without changing it (flag 4)
    let n = unsafe {
        if GetKeyboardState(keys.as_mut_ptr()) == 0 {
            return None;
        }
        // (Ctrl held types control characters: not text)
        if keys[VK_CONTROL as usize] & 0x80 != 0 && keys[VK_MENU as usize] & 0x80 == 0 {
            return None;
        }
        ToUnicode(
            vk,
            scan,
            keys.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            4,
        )
    };
    if n <= 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..n as usize]);
    (!s.chars().any(|c| c.is_control())).then_some(s)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the State pointer was set at WM_NCCREATE and cleared before the window goes
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(l as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, w, l);
        }
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if p.is_null() {
            return DefWindowProcW(hwnd, msg, w, l);
        }
        let st = &mut *p;
        let k = st.scale();
        let at = |l: LPARAM| {
            let (x, y) = lparam_xy(l);
            (x as f64 / k, y as f64 / k)
        };
        match msg {
            WM_CLOSE => {
                if st.close_asks {
                    st.close_asked = true;
                } else {
                    st.open = false;
                }
                0
            }
            WM_SIZE => {
                let (cw, ch) = ((l & 0xffff) as u32, ((l >> 16) & 0xffff) as u32);
                if cw > 0 && ch > 0 {
                    st.size = (cw, ch);
                }
                st.maximized = w as u32 == SIZE_MAXIMIZED;
                0
            }
            WM_DPICHANGED => {
                st.dpi = ((w >> 16) & 0xffff) as u32;
                let r = &*(l as *const RECT);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                0
            }
            m if m == crate::win32_wintab::WT_PACKET => {
                if let Some(wt) = st.wintab.as_mut() {
                    wt.packets(hwnd, k, &mut st.input);
                }
                0
            }
            m if m == crate::win32_wintab::WT_PROXIMITY => {
                if let Some(wt) = st.wintab.as_mut() {
                    wt.proximity(l, &mut st.input, now_ms());
                }
                0
            }
            WM_ACTIVATE => {
                if let Some(wt) = &st.wintab {
                    wt.activate((w & 0xffff) != 0);
                }
                DefWindowProcW(hwnd, msg, w, l)
            }
            WM_SETFOCUS => {
                st.mods = mods_now();
                st.input.push(InputEvent::Focus(true));
                st.input.push(InputEvent::Mods(st.mods));
                0
            }
            WM_KILLFOCUS => {
                st.input.push(InputEvent::Focus(false));
                0
            }
            WM_SETCURSOR if (l & 0xffff) as u32 == HTCLIENT => {
                SetCursor(cursor_for(st));
                1
            }
            // (the pen near, read through Wintab: the mouse messages it moves the arrow with
            // are its, and left out)
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
                if st.wintab.as_ref().is_some_and(|w| w.near) =>
            {
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = at(l);
                if !st.mouse_in {
                    st.mouse_in = true;
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut t);
                    st.input
                        .push(InputEvent::Pointer(PointerEvent::Enter { x, y }));
                }
                st.input.push(InputEvent::Pointer(PointerEvent::Move {
                    x,
                    y,
                    time_ms: now_ms(),
                }));
                0
            }
            WM_MOUSELEAVE => {
                st.mouse_in = false;
                st.input.push(InputEvent::Pointer(PointerEvent::Leave));
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
            | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let (button, pressed) = match msg {
                    WM_LBUTTONDOWN => (0x110, true),
                    WM_LBUTTONUP => (0x110, false),
                    WM_RBUTTONDOWN => (0x111, true),
                    WM_RBUTTONUP => (0x111, false),
                    WM_MBUTTONDOWN => (0x112, true),
                    WM_MBUTTONUP => (0x112, false),
                    // (XBUTTON1 back = BTN_SIDE, XBUTTON2 forward = BTN_EXTRA)
                    _ => (
                        if (w >> 16) & 0xffff == 1 {
                            0x113
                        } else {
                            0x114
                        },
                        msg == WM_XBUTTONDOWN,
                    ),
                };
                // (a held button keeps the mouse's moves coming outside the window)
                if pressed {
                    st.buttons += 1;
                    SetCapture(hwnd);
                } else {
                    st.buttons = st.buttons.saturating_sub(1);
                    if st.buttons == 0 {
                        ReleaseCapture();
                    }
                }
                let (x, y) = at(l);
                st.input.push(InputEvent::Pointer(PointerEvent::Button {
                    button,
                    pressed,
                    x,
                    y,
                    time_ms: now_ms(),
                }));
                if msg == WM_XBUTTONDOWN || msg == WM_XBUTTONUP {
                    1
                } else {
                    0
                }
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let notches = ((w >> 16) & 0xffff) as i16 as f64 / WHEEL_DELTA as f64;
                // (the wheel's position is on the screen)
                let mut pt = POINT {
                    x: lparam_xy(l).0,
                    y: lparam_xy(l).1,
                };
                ScreenToClient(hwnd, &mut pt);
                let (dx, dy) = if msg == WM_MOUSEWHEEL {
                    (0.0, -notches * 15.0)
                } else {
                    (notches * 15.0, 0.0)
                };
                st.input.push(InputEvent::Pointer(PointerEvent::Scroll {
                    dx,
                    dy,
                    wheel: true,
                    x: pt.x as f64 / k,
                    y: pt.y as f64 / k,
                    time_ms: now_ms(),
                }));
                0
            }
            WM_POINTERUPDATE
            | WM_POINTERDOWN
            | WM_POINTERUP
            | WM_POINTERENTER
            | WM_POINTERLEAVE
            | WM_POINTERCAPTURECHANGED => {
                if pointer(hwnd, st, msg, w, k) {
                    0
                } else {
                    DefWindowProcW(hwnd, msg, w, l)
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let vk = w as u32;
                let scan = ((l >> 16) & 0x1ff) as u32;
                let mods = mods_now();
                if mods != st.mods {
                    st.mods = mods;
                    st.input.push(InputEvent::Mods(mods));
                }
                let (keysym, name) = key_name(vk, scan);
                if !name.is_empty() {
                    let text = if pressed { key_text(vk, scan) } else { None };
                    st.input.push(InputEvent::Key(KeyEvent {
                        keysym,
                        name,
                        text,
                        pressed,
                        mods,
                        code: scan,
                        time_ms: now_ms(),
                    }));
                }
                // (Alt+F4 still closes; other Alt keys are the app's, not the system menu's)
                if (msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP) && vk != VK_F4 as u32 {
                    0
                } else {
                    DefWindowProcW(hwnd, msg, w, l)
                }
            }
            WM_SYSCHAR | WM_CHAR => 0,
            WM_DROPFILES => {
                let drop = w as HDROP;
                let n = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                let mut paths = Vec::new();
                for i in 0..n {
                    let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                    paths.push(std::path::PathBuf::from(String::from_utf16_lossy(
                        &buf[..len],
                    )));
                }
                let mut pt = POINT { x: 0, y: 0 };
                windows_sys::Win32::UI::Shell::DragQueryPoint(drop, &mut pt);
                DragFinish(drop);
                st.input.push(InputEvent::Dropped {
                    paths,
                    x: pt.x as f64 / k,
                    y: pt.y as f64 / k,
                });
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                ValidateRect(hwnd, std::ptr::null());
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// A pen or touch pointer message: true if it was one (handled), false for the mouse.
///
/// # Safety
/// On the window's thread, from its window procedure.
unsafe fn pointer(hwnd: HWND, st: &mut State, msg: u32, w: WPARAM, k: f64) -> bool {
    let id = (w & 0xffff) as u32;
    let mut kind = 0;
    // SAFETY: queries about this message's pointer
    unsafe {
        if GetPointerType(id, &mut kind) == 0 {
            return false;
        }
        let to_client = |p: POINT| {
            let mut q = p;
            ScreenToClient(hwnd, &mut q);
            (q.x as f64 / k, q.y as f64 / k)
        };
        // (Wintab in use: it reads the pen; Windows Ink's copy of it is left out)
        if kind == windows_sys::Win32::UI::WindowsAndMessaging::PT_PEN && st.wintab.is_some() {
            return true;
        }
        if kind == windows_sys::Win32::UI::WindowsAndMessaging::PT_PEN {
            let mut info: POINTER_PEN_INFO = std::mem::zeroed();
            if GetPointerPenInfo(id, &mut info) == 0 {
                return false;
            }
            let pi = &info.pointerInfo;
            let (x, y) = to_client(pi.ptPixelLocation);
            let flags = pi.pointerFlags;
            let touching = flags & POINTER_FLAG_INCONTACT != 0;
            let in_range = flags & POINTER_FLAG_INRANGE != 0 && msg != WM_POINTERLEAVE;
            let (was_touching, was_near) = st.pens.get(&id).copied().unwrap_or((false, false));
            let eraser = info.penFlags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED) != 0;
            let tool = if eraser {
                PenTool::Eraser
            } else {
                PenTool::Pen
            };
            let mut buttons = 0;
            if info.penFlags & PEN_FLAG_BARREL != 0 {
                buttons |= 1;
            }
            let sample = PenSample {
                x,
                y,
                // (Windows reads 0–1024)
                pressure: if touching {
                    (info.pressure as f32 / 1024.0).clamp(0.0, 1.0)
                } else {
                    0.0
                },
                tilt_x: info.tiltX as f32,
                tilt_y: info.tiltY as f32,
                rotation: info.rotation as f32,
                distance: if touching { 0.0 } else { 0.5 },
            };
            let mut push = |phase| {
                st.input.push(InputEvent::Pen(PenEvent {
                    phase,
                    tool,
                    tool_serial: id as u64,
                    sample,
                    buttons,
                    time_ms: pi.dwTime,
                }))
            };
            if in_range && !was_near {
                push(PenPhase::Enter);
            }
            match (was_touching, touching) {
                (false, true) => push(PenPhase::Down),
                (true, false) => push(PenPhase::Up),
                (true, true) => push(PenPhase::Move),
                (false, false) if in_range => push(PenPhase::Hover),
                _ => {}
            }
            if !in_range && was_near {
                push(PenPhase::Leave);
            }
            if in_range {
                st.pens.insert(id, (touching, true));
            } else {
                st.pens.remove(&id);
            }
            return true;
        }
        if kind == windows_sys::Win32::UI::WindowsAndMessaging::PT_TOUCH {
            let mut info: POINTER_TOUCH_INFO = std::mem::zeroed();
            if GetPointerTouchInfo(id, &mut info) == 0 {
                return false;
            }
            let pi = &info.pointerInfo;
            let (x, y) = to_client(pi.ptPixelLocation);
            let phase = match msg {
                WM_POINTERDOWN => TouchPhase::Down,
                WM_POINTERUP => TouchPhase::Up,
                WM_POINTERCAPTURECHANGED => TouchPhase::Cancel,
                WM_POINTERUPDATE => TouchPhase::Move,
                _ => return true,
            };
            st.input.push(InputEvent::Touch(TouchEvent {
                id: id as i32,
                phase,
                // (the app takes touch in surface pixels: as Wayland's, logical)
                x,
                y,
                time_ms: pi.dwTime,
            }));
            return true;
        }
    }
    false
}
