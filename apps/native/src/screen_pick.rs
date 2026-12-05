//! A colour picked from anywhere on the screen (S14-T04: the Colour tab's "Pick from
//! screen", Shift+I), outside the app's window too: a reference in a browser, another app.
//! Asked without blocking; the answer arrives later through [`Picking::answer`].
//!
//! - **Linux** (Wayland and X11): the desktop portal's `Screenshot.PickColor`, so the
//!   desktop's own picker shows (its magnifier, and on Wayland the only way an app may read
//!   the screen).
//! - **Windows:** the screen is captured, shown over every monitor with a magnifier at the
//!   pointer; a click takes the colour under it, Escape or a right-click lets it go.
//!
//! For checks with no one to click: `KRAYUMI_PICK_ANSWER` = `#rrggbb` answers at once (an
//! empty value: cancelled). Tests and checks never put anything on the owner's screen
//! ([`crate::shell::dialog::system_windows_allowed`]).

use std::sync::{Arc, Mutex, mpsc};

/// A pick's answer: the colour (sRGB, 0–1), or why there's none ("" when let go).
pub type Picked = Result<[f32; 3], String>;

/// A pick asked for; its answer comes later.
#[derive(Clone)]
pub struct Picking {
    rx: Arc<Mutex<mpsc::Receiver<Picked>>>,
}

impl std::fmt::Debug for Picking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Picking")
    }
}

impl PartialEq for Picking {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.rx, &other.rx)
    }
}

impl Picking {
    /// The answer, once there is one: Ok(colour), or Err(why there's none: "" when let go).
    pub fn answer(&self) -> Option<Picked> {
        self.rx.lock().ok()?.try_recv().ok()
    }
}

/// `#rrggbb` as 0–1.
fn parse_hex(v: &str) -> Option<[f32; 3]> {
    let v = v.trim().trim_start_matches('#');
    if v.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(v, 16).ok()?;
    Some([
        ((n >> 16) & 255) as f32 / 255.0,
        ((n >> 8) & 255) as f32 / 255.0,
        (n & 255) as f32 / 255.0,
    ])
}

/// Starts picking (the system's picker, on another thread) and returns at once.
pub fn pick() -> Picking {
    let (tx, rx) = mpsc::channel();
    let picking = Picking {
        rx: Arc::new(Mutex::new(rx)),
    };
    if let Some(v) = std::env::var_os("KRAYUMI_PICK_ANSWER") {
        let v = v.to_string_lossy().to_string();
        let _ = tx.send(parse_hex(&v).ok_or_else(String::new));
        return picking;
    }
    if !crate::shell::dialog::system_windows_allowed() {
        let _ = tx.send(Err(String::new()));
        return picking;
    }
    std::thread::spawn(move || {
        #[cfg(windows)]
        let r = win::pick();
        #[cfg(not(windows))]
        let r = portal_pick();
        let _ = tx.send(r);
    });
    picking
}

#[cfg(not(windows))]
/// The portal's PickColor: its Request's Response carries the colour. Err("") when let go.
fn portal_pick() -> Result<[f32; 3], String> {
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const DEST: &str = "org.freedesktop.portal.Desktop";
    let call = || -> zbus::Result<Option<[f32; 3]>> {
        let conn = zbus::blocking::Connection::session()?;
        let token = format!(
            "krayumipick{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() % 1_000_000_000)
        );
        let sender = conn
            .unique_name()
            .map(|n| n.trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = zbus::blocking::Proxy::new(
            &conn,
            DEST,
            path.as_str(),
            "org.freedesktop.portal.Request",
        )?;
        let mut responses = request.receive_signal("Response")?;
        let shot = zbus::blocking::Proxy::new(
            &conn,
            DEST,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
        )?;
        let mut options: HashMap<&str, Value> = HashMap::new();
        options.insert("handle_token", Value::from(token.as_str()));
        let _: OwnedObjectPath = shot.call("PickColor", &("", options))?;
        let Some(msg) = responses.next() else {
            return Ok(None);
        };
        let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
        if code != 0 {
            return Ok(None);
        }
        let Some(c) = results.get("color") else {
            return Ok(None);
        };
        let (r, g, b): (f64, f64, f64) = c.clone().try_into()?;
        Ok(Some(
            [r as f32, g as f32, b as f32].map(|v| v.clamp(0.0, 1.0)),
        ))
    };
    match call() {
        Ok(Some(c)) => Ok(c),
        Ok(None) => Err(String::new()),
        Err(e) => {
            eprintln!("picking from the screen failed: {e}");
            Err(
                "This desktop has no colour picker for apps (the desktop portal's Screenshot)."
                    .into(),
            )
        }
    }
}

/// Windows: the screen captured and shown over every monitor, a magnifier at the pointer.
#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// The magnifier: this many screen pixels across, each drawn this big.
    const CELLS: i32 = 15;
    const ZOOM: i32 = 9;

    struct Shot {
        /// the captured screen in a memory DC
        dc: HDC,
        /// its top-left on the virtual screen, its size
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        /// its pixels, BGRA, top-down
        px: Vec<u8>,
        picked: Option<Result<[f32; 3], String>>,
    }

    thread_local! {
        static SHOT: RefCell<Option<Shot>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The colour at window point (x, y).
    fn colour_at(s: &Shot, x: i32, y: i32) -> Option<[f32; 3]> {
        if x < 0 || y < 0 || x >= s.w || y >= s.h {
            return None;
        }
        let i = ((y * s.w + x) * 4) as usize;
        let p = s.px.get(i..i + 3)?;
        Some([
            p[2] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[0] as f32 / 255.0,
        ])
    }

    unsafe fn paint(hwnd: HWND, s: &Shot) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            // (drawn off screen first, then put up at once: no flicker)
            let back = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, s.w, s.h);
            let old = SelectObject(back, bmp as HGDIOBJ);
            BitBlt(back, 0, 0, s.w, s.h, s.dc, 0, 0, SRCCOPY);
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            let (cx, cy) = (p.x - s.x, p.y - s.y);
            let side = CELLS * ZOOM;
            // the magnifier below right of the pointer (kept on the screen)
            let mut mx = cx + 24;
            let mut my = cy + 24;
            if mx + side > s.w {
                mx = cx - 24 - side;
            }
            if my + side > s.h {
                my = cy - 24 - side;
            }
            SetStretchBltMode(back, COLORONCOLOR);
            StretchBlt(
                back,
                mx,
                my,
                side,
                side,
                s.dc,
                cx - CELLS / 2,
                cy - CELLS / 2,
                CELLS,
                CELLS,
                SRCCOPY,
            );
            // its frame, and the pixel to be picked
            let frame = CreateSolidBrush(0x001A_1616);
            let r = RECT {
                left: mx - 2,
                top: my - 2,
                right: mx + side + 2,
                bottom: my + side + 2,
            };
            FrameRect(back, &r, frame);
            let white = CreateSolidBrush(0x00FF_FFFF);
            let c0 = (CELLS / 2) * ZOOM;
            let r = RECT {
                left: mx + c0 - 1,
                top: my + c0 - 1,
                right: mx + c0 + ZOOM + 1,
                bottom: my + c0 + ZOOM + 1,
            };
            FrameRect(back, &r, white);
            // the colour under it, as a chip under the magnifier
            if let Some(c) = colour_at(s, cx, cy) {
                let [r8, g8, b8] = c.map(|v| (v * 255.0).round() as u32);
                let chip = CreateSolidBrush(r8 | (g8 << 8) | (b8 << 16));
                let r = RECT {
                    left: mx,
                    top: my + side + 4,
                    right: mx + side,
                    bottom: my + side + 24,
                };
                FillRect(back, &r, chip);
                FrameRect(back, &r, frame);
                DeleteObject(chip as HGDIOBJ);
            }
            DeleteObject(frame as HGDIOBJ);
            DeleteObject(white as HGDIOBJ);
            BitBlt(dc, 0, 0, s.w, s.h, back, 0, 0, SRCCOPY);
            SelectObject(back, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(back);
            EndPaint(hwnd, &ps);
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            let done = |r: Result<[f32; 3], String>| {
                SHOT.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        s.picked = Some(r);
                    }
                });
                DestroyWindow(hwnd);
            };
            match msg {
                WM_PAINT => {
                    SHOT.with(|s| {
                        if let Some(s) = s.borrow().as_ref() {
                            paint(hwnd, s);
                        }
                    });
                    0
                }
                WM_ERASEBKGND => 1,
                WM_MOUSEMOVE => {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    0
                }
                WM_SETCURSOR => {
                    SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                    1
                }
                WM_LBUTTONDOWN => {
                    let mut p = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut p);
                    let c = SHOT.with(|s| {
                        s.borrow()
                            .as_ref()
                            .and_then(|s| colour_at(s, p.x - s.x, p.y - s.y))
                    });
                    done(c.ok_or_else(String::new));
                    0
                }
                WM_RBUTTONDOWN => {
                    done(Err(String::new()));
                    0
                }
                WM_KEYDOWN if wp == VK_ESCAPE as usize => {
                    done(Err(String::new()));
                    0
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }

    pub fn pick() -> Result<[f32; 3], String> {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if w <= 0 || h <= 0 {
                return Err("The screen couldn't be read.".into());
            }
            // the screen, captured
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp as HGDIOBJ);
            BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
            // (the bitmap can't be selected while its bits are read)
            SelectObject(mem, old);
            GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                px.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(mem, bmp as HGDIOBJ);
            ReleaseDC(null_mut(), screen);
            SHOT.with(|s| {
                *s.borrow_mut() = Some(Shot {
                    dc: mem,
                    x,
                    y,
                    w,
                    h,
                    px,
                    picked: None,
                })
            });
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide("KrayumiScreenPick");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                hbrBackground: null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let title = wide("Pick a colour");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                inst,
                std::ptr::null(),
            );
            let picked = if hwnd.is_null() {
                Err("The picker couldn't open.".into())
            } else {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                SHOT.with(|s| s.borrow_mut().as_mut().and_then(|s| s.picked.take()))
                    .unwrap_or(Err(String::new()))
            };
            SHOT.with(|s| *s.borrow_mut() = None);
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem);
            UnregisterClassW(class.as_ptr(), inst);
            picked
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_answers_read() {
        assert_eq!(parse_hex("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(parse_hex("zz"), None);
    }

    #[test]
    fn checks_never_open_the_picker() {
        // (no system windows in tests: let go at once)
        let p = pick();
        let t = std::time::Instant::now();
        loop {
            if let Some(a) = p.answer() {
                assert!(a.is_err());
                break;
            }
            assert!(t.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
