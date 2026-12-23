//! Wintab (the tablet drivers' own interface on Windows: Wacom, XP-Pen and Huion all ship
//! `wintab32.dll`), as a choice beside Windows Ink: some drivers give their full pressure,
//! tilt and side buttons only through it. Loaded at run time; a computer without the DLL
//! keeps Windows Ink.
//!
//! The context is the system one (`WTI_DEFSYSCTX`) with its output in tablet units, y up
//! from the bottom as tablets count it; each packet is mapped to the virtual desktop, then to the window. The
//! cursor's number modulo 3 says the eraser (2), as Qt reads it ("%3 for dual track").

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::input::*;

pub const WT_PACKET: u32 = 0x7FF0;
pub const WT_PROXIMITY: u32 = 0x7FF5;

const WTI_DEVICES: u32 = 100;
const WTI_DEFSYSCTX: u32 = 4;
const DVC_NAME: u32 = 1;
const DVC_NPRESSURE: u32 = 15;
const CXO_MESSAGES: u32 = 0x0004;
const CXO_CSRMESSAGES: u32 = 0x0008;

const PK_STATUS: u32 = 0x0002;
const PK_TIME: u32 = 0x0004;
const PK_CURSOR: u32 = 0x0020;
const PK_BUTTONS: u32 = 0x0040;
const PK_X: u32 = 0x0080;
const PK_Y: u32 = 0x0100;
const PK_NORMAL_PRESSURE: u32 = 0x0400;
const PK_ORIENTATION: u32 = 0x1000;
/// What each packet holds: the fields of [`Packet`], in pktdef.h's order.
const PACKETDATA: u32 = PK_STATUS
    | PK_TIME
    | PK_CURSOR
    | PK_BUTTONS
    | PK_X
    | PK_Y
    | PK_NORMAL_PRESSURE
    | PK_ORIENTATION;
const TPS_PROXIMITY: u32 = 0x0001;

#[repr(C)]
#[derive(Clone, Copy)]
struct LogContextW {
    name: [u16; 40],
    options: u32,
    status: u32,
    locks: u32,
    msg_base: u32,
    device: u32,
    pkt_rate: u32,
    pkt_data: u32,
    pkt_mode: u32,
    move_mask: u32,
    btn_dn_mask: u32,
    btn_up_mask: u32,
    in_org_x: i32,
    in_org_y: i32,
    in_org_z: i32,
    in_ext_x: i32,
    in_ext_y: i32,
    in_ext_z: i32,
    out_org_x: i32,
    out_org_y: i32,
    out_org_z: i32,
    out_ext_x: i32,
    out_ext_y: i32,
    out_ext_z: i32,
    sens_x: u32,
    sens_y: u32,
    sens_z: u32,
    sys_mode: i32,
    sys_org_x: i32,
    sys_org_y: i32,
    sys_ext_x: i32,
    sys_ext_y: i32,
    sys_sens_x: u32,
    sys_sens_y: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Axis {
    min: i32,
    max: i32,
    units: u32,
    resolution: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Orientation {
    azimuth: i32,
    altitude: i32,
    twist: i32,
}

/// One packet, as [`PACKETDATA`] asks (absolute mode: every field as it is now).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Packet {
    status: u32,
    time: u32,
    cursor: u32,
    buttons: u32,
    x: i32,
    y: i32,
    pressure: u32,
    orientation: Orientation,
}

type WtInfoW = unsafe extern "system" fn(u32, u32, *mut c_void) -> u32;
type WtOpenW = unsafe extern "system" fn(HWND, *mut LogContextW, i32) -> *mut c_void;
type WtClose = unsafe extern "system" fn(*mut c_void) -> i32;
type WtPacketsGet = unsafe extern "system" fn(*mut c_void, i32, *mut c_void) -> i32;
type WtOverlap = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type WtQueueSizeSet = unsafe extern "system" fn(*mut c_void, i32) -> i32;

/// An open Wintab context on the window.
pub struct Wintab {
    ctx: *mut c_void,
    close: WtClose,
    packets_get: WtPacketsGet,
    overlap: WtOverlap,
    lc: LogContextW,
    pressure_max: f32,
    /// the tablet's name, as the driver gives it
    pub name: String,
    /// the pen is near the tablet: the mouse messages it makes are left out
    pub near: bool,
    touching: bool,
    /// what the tablet's surface covers (#1130)
    pub mapping: TabletMapping,
}

impl Drop for Wintab {
    fn drop(&mut self) {
        // SAFETY: the context this opened, closed once
        unsafe { (self.close)(self.ctx) };
    }
}

/// `name` from the DLL, as the type `T` (a function pointer).
///
/// # Safety
/// `T` must be the function's real signature.
unsafe fn proc<T: Copy>(lib: *mut c_void, name: &[u8]) -> Option<T> {
    // SAFETY: a NUL-terminated name, a loaded module
    let p = unsafe { GetProcAddress(lib, name.as_ptr()) }?;
    // SAFETY: the caller names the signature
    Some(unsafe { std::mem::transmute_copy::<_, T>(&p) })
}

impl Wintab {
    /// Wintab on `hwnd`, when a driver installed it (None: no DLL, no tablet, or it
    /// refused the context).
    pub fn open(hwnd: HWND) -> Option<Wintab> {
        let dll: Vec<u16> = "wintab32.dll\0".encode_utf16().collect();
        // SAFETY: a NUL-terminated wide name; the module stays loaded for the process
        unsafe {
            // (from Windows' own system folder only, where tablet drivers install it: a
            // wintab32.dll left beside a drawing or in the folder the app was started from
            // is never the one loaded)
            let lib = LoadLibraryExW(
                dll.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if lib.is_null() {
                return None;
            }
            let info: WtInfoW = proc(lib, b"WTInfoW\0")?;
            let open: WtOpenW = proc(lib, b"WTOpenW\0")?;
            let close: WtClose = proc(lib, b"WTClose\0")?;
            let packets_get: WtPacketsGet = proc(lib, b"WTPacketsGet\0")?;
            let overlap: WtOverlap = proc(lib, b"WTOverlap\0")?;
            let queue: Option<WtQueueSizeSet> = proc(lib, b"WTQueueSizeSet\0");
            // no tablet: WTInfo(0, 0) says 0
            if info(0, 0, std::ptr::null_mut()) == 0 {
                return None;
            }
            let mut lc: LogContextW = std::mem::zeroed();
            if info(WTI_DEFSYSCTX, 0, (&mut lc as *mut LogContextW).cast()) == 0 {
                return None;
            }
            lc.options |= CXO_MESSAGES | CXO_CSRMESSAGES;
            lc.pkt_data = PACKETDATA;
            lc.move_mask = PACKETDATA;
            lc.pkt_mode = 0;
            lc.out_org_x = 0;
            lc.out_ext_x = lc.in_ext_x;
            // (y as the tablet gives it, up from the bottom: flipped when mapped, below)
            lc.out_org_y = 0;
            lc.out_ext_y = lc.in_ext_y;
            let mut axis = Axis::default();
            info(
                WTI_DEVICES + lc.device,
                DVC_NPRESSURE,
                (&mut axis as *mut Axis).cast(),
            );
            let mut name = [0u16; 128];
            info(WTI_DEVICES + lc.device, DVC_NAME, name.as_mut_ptr().cast());
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let ctx = open(hwnd, &mut lc, 1);
            if ctx.is_null() {
                return None;
            }
            if let Some(q) = queue {
                q(ctx, 128);
            }
            Some(Wintab {
                ctx,
                close,
                packets_get,
                overlap,
                lc,
                pressure_max: (axis.max.max(1)) as f32,
                name: String::from_utf16_lossy(&name[..end]),
                near: false,
                touching: false,
                mapping: TabletMapping::default(),
            })
        }
    }

    /// The area the tablet covers, in screen pixels (x, y, width, height): the desktop,
    /// the window's monitor or the window's own client area.
    fn area(&self, hwnd: HWND) -> (f64, f64, f64, f64) {
        let lc = self.lc;
        let desktop = (
            lc.sys_org_x as f64,
            lc.sys_org_y as f64,
            lc.sys_ext_x as f64,
            lc.sys_ext_y as f64,
        );
        match self.mapping.area {
            TabletArea::Desktop => desktop,
            TabletArea::Monitor => {
                // SAFETY: the window's own handle; a zeroed MONITORINFO with its size set
                unsafe {
                    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(mon, &mut mi) == 0 {
                        return desktop;
                    }
                    let r = mi.rcMonitor;
                    (
                        r.left as f64,
                        r.top as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                    )
                }
            }
            TabletArea::Window => {
                // SAFETY: the window's own handle
                unsafe {
                    let mut r: RECT = std::mem::zeroed();
                    if GetClientRect(hwnd, &mut r) == 0 {
                        return desktop;
                    }
                    let mut o = POINT { x: 0, y: 0 };
                    ClientToScreen(hwnd, &mut o);
                    (
                        o.x as f64,
                        o.y as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                    )
                }
            }
        }
    }

    /// The window came to the front: its context on top.
    pub fn activate(&self, on: bool) {
        // SAFETY: the open context
        unsafe { (self.overlap)(self.ctx, on as i32) };
    }

    /// A proximity message: leaving (`l`'s low word 0) ends the pen's visit.
    pub fn proximity(&mut self, l: isize, out: &mut Vec<InputEvent>, time_ms: u32) {
        let entering = (l & 0xffff) != 0;
        if !entering && self.near {
            self.near = false;
            self.touching = false;
            out.push(InputEvent::Pen(PenEvent {
                phase: PenPhase::Leave,
                tool: PenTool::Pen,
                tool_serial: 0,
                sample: PenSample::default(),
                buttons: 0,
                time_ms,
            }));
        }
    }

    /// The packets waiting, as pen events for the window at `hwnd` (scale `k`: device
    /// pixels a logical one).
    pub fn packets(&mut self, hwnd: HWND, k: f64, out: &mut Vec<InputEvent>) {
        let mut buf = [Packet::default(); 128];
        // SAFETY: room for 128 packets of the asked layout
        let n = unsafe { (self.packets_get)(self.ctx, buf.len() as i32, buf.as_mut_ptr().cast()) };
        let lc = self.lc;
        let tablet_aspect = lc.in_ext_x.max(1) as f64 / lc.in_ext_y.max(1) as f64;
        let area = self.area(hwnd);
        for p in &buf[..n.clamp(0, buf.len() as i32) as usize] {
            // (out of the context: the pen has gone; its leaving is the proximity message's)
            if p.status & TPS_PROXIMITY != 0 {
                continue;
            }
            // the context's output units (y up from the bottom) across the tablet (y down),
            // onto the area it covers (#1130), then to the window
            let fx = (p.x - lc.out_org_x) as f64 / lc.out_ext_x.max(1) as f64;
            let fy = 1.0 - (p.y - lc.out_org_y) as f64 / lc.out_ext_y.max(1) as f64;
            let (ax, ay) = map_tablet(
                fx,
                fy,
                tablet_aspect,
                area.2 / area.3.max(1.0),
                self.mapping,
            );
            let sx = area.0 + ax * area.2;
            let sy = area.1 + ay * area.3;
            let mut pt = POINT {
                x: sx.floor() as i32,
                y: sy.floor() as i32,
            };
            // SAFETY: the window's own handle
            unsafe { ScreenToClient(hwnd, &mut pt) };
            let (x, y) = (
                (pt.x as f64 + sx.fract()) / k,
                (pt.y as f64 + sy.fract()) / k,
            );
            let tip = p.buttons & 1 != 0;
            let eraser = p.cursor % 3 == 2;
            // tilt: altitude (tenths of a degree up from the tablet) and azimuth (round
            // from north): as x and y tilt in degrees, as the Wayland pen gives them
            let alt = (p.orientation.altitude.abs() as f32 / 10.0).clamp(0.0, 90.0);
            let az = (p.orientation.azimuth as f32 / 10.0).to_radians();
            let lean = 90.0 - alt;
            let sample = PenSample {
                x,
                y,
                pressure: if tip {
                    (p.pressure as f32 / self.pressure_max).clamp(0.0, 1.0)
                } else {
                    0.0
                },
                tilt_x: lean * az.sin(),
                tilt_y: -lean * az.cos(),
                rotation: p.orientation.twist as f32 / 10.0,
                distance: if tip { 0.0 } else { 0.5 },
            };
            let ev = |phase| {
                InputEvent::Pen(PenEvent {
                    phase,
                    tool: if eraser {
                        PenTool::Eraser
                    } else {
                        PenTool::Pen
                    },
                    tool_serial: p.cursor as u64,
                    sample,
                    // (the side buttons: the driver's bits 1 and 2)
                    buttons: (p.buttons >> 1) & 3,
                    time_ms: p.time,
                })
            };
            if !self.near {
                self.near = true;
                out.push(ev(PenPhase::Enter));
            }
            match (self.touching, tip) {
                (false, true) => out.push(ev(PenPhase::Down)),
                (true, false) => out.push(ev(PenPhase::Up)),
                (true, true) => out.push(ev(PenPhase::Move)),
                (false, false) => out.push(ev(PenPhase::Hover)),
            }
            self.touching = tip;
        }
    }
}
