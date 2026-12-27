//! Which driver a pen tablet is running on, for Settings › Input devices: the maker's own
//! (Huion, XP-Pen, Wacom, Gaomon), OpenTabletDriver, or on Linux the kernel's (hid-uclogic,
//! wacom, or the plain HID one that leaves the keys and rings unread).
//!
//! Read from what's running (the drivers' own apps and services) and, on Linux, which kernel
//! driver holds the tablet (`/sys/bus/hid/drivers`). Looked at on a thread of its own, at
//! most every few seconds while Settings shows it ([`now`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What was found: the drivers' apps running (their names), and per tablet (USB ids) the
/// kernel driver holding it (Linux).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub running: Vec<&'static str>,
    pub kernel: Vec<((u16, u16), String)>,
}

/// How often it's looked at again.
const AGAIN: Duration = Duration::from_secs(5);

struct Cache {
    at: Option<Instant>,
    looking: bool,
    found: Found,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    at: None,
    looking: false,
    found: Found {
        running: Vec::new(),
        kernel: Vec::new(),
    },
});

/// What's known now (empty the first time): a fresh look started when the last is old.
pub fn now() -> Found {
    let Ok(mut c) = CACHE.lock() else {
        return Found::default();
    };
    let stale = c.at.is_none_or(|t| t.elapsed() >= AGAIN);
    if stale && !c.looking {
        c.looking = true;
        let spawned = std::thread::Builder::new()
            .name("tablet-drivers".into())
            .spawn(|| {
                let found = look();
                if let Ok(mut c) = CACHE.lock() {
                    c.found = found;
                    c.at = Some(Instant::now());
                    c.looking = false;
                }
            });
        if spawned.is_err() {
            c.looking = false;
        }
    }
    c.found.clone()
}

/// The driver a process name says is running (its file name, any case, `.exe` or not).
pub fn driver_of(process: &str) -> Option<&'static str> {
    let p = process.to_lowercase();
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    // (Linux cuts a process's name to 15 letters: "OpenTabletDrive")
    if p.starts_with("opentabletdrive") || p == "otd-daemon" || p == "otd" {
        return Some("OpenTabletDriver");
    }
    if p.starts_with("huiontablet") || p == "huioncore" || p.starts_with("huiontabletcore") {
        return Some("Huion's driver");
    }
    if p.starts_with("gaomontablet") {
        return Some("Gaomon's driver");
    }
    if p == "pentablet" || p.starts_with("pentabletdriver") || p == "xppentablet" {
        return Some("XP-Pen's driver");
    }
    if p.starts_with("wtabletservice")
        || p.starts_with("wacom_tablet")
        || p == "wacomtabletdriver"
        || p == "wacom_touchuser"
    {
        return Some("Wacom's driver");
    }
    None
}

/// What a Linux kernel HID driver means for a tablet.
pub fn kernel_words(driver: &str) -> String {
    match driver {
        "uclogic" | "hid-uclogic" => "Linux's tablet driver (hid-uclogic)".into(),
        "wacom" => "Linux's Wacom driver".into(),
        "hid-generic" => {
            "Linux's plain HID driver: the pen works, but the keys, rings and dials may not reach apps"
                .into()
        }
        other => format!("Linux's {other} driver"),
    }
}

/// The USB ids in a HID device's name under `/sys/bus/hid/drivers/<driver>/`
/// (`0003:256C:006D.0001`).
pub fn ids_of_hid(entry: &str) -> Option<(u16, u16)> {
    let mut parts = entry.split(':');
    let _bus = parts.next()?;
    let vid = u16::from_str_radix(parts.next()?, 16).ok()?;
    let pid = u16::from_str_radix(parts.next()?.split('.').next()?, 16).ok()?;
    Some((vid, pid))
}

fn look() -> Found {
    let mut running: Vec<&'static str> = Vec::new();
    for name in processes() {
        if let Some(d) = driver_of(&name)
            && !running.contains(&d)
        {
            running.push(d);
        }
    }
    Found {
        running,
        kernel: kernel_drivers(),
    }
}

#[cfg(target_os = "linux")]
fn processes() -> Vec<String> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .map(|s| s.trim().to_string())
        .collect()
}

#[cfg(target_os = "macos")]
fn processes() -> Vec<String> {
    std::process::Command::new("ps")
        .args(["-A", "-o", "comm="])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.trim().rsplit('/').next().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(windows)]
fn processes() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: a process snapshot read with its own entry struct, sized as asked, and closed
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            out.push(String::from_utf16_lossy(&e.szExeFile[..n]));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn processes() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn kernel_drivers() -> Vec<((u16, u16), String)> {
    let mut out = Vec::new();
    for driver in [
        "uclogic",
        "hid-uclogic",
        "wacom",
        "hid-generic",
        "hid-multitouch",
    ] {
        let Ok(dir) = std::fs::read_dir(format!("/sys/bus/hid/drivers/{driver}")) else {
            continue;
        };
        for e in dir.flatten() {
            if let Some(ids) = ids_of_hid(&e.file_name().to_string_lossy())
                && !out.iter().any(|(i, _)| *i == ids)
            {
                out.push((ids, driver.to_string()));
            }
        }
    }
    out
}

#[cfg(not(target_os = "linux"))]
fn kernel_drivers() -> Vec<((u16, u16), String)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drivers_apps_are_known_by_their_process_names() {
        assert_eq!(driver_of("HuionTablet.exe"), Some("Huion's driver"));
        assert_eq!(driver_of("huiontablet"), Some("Huion's driver"));
        assert_eq!(driver_of("OpenTabletDrive"), Some("OpenTabletDriver"));
        assert_eq!(
            driver_of("OpenTabletDriver.Daemon.exe"),
            Some("OpenTabletDriver")
        );
        assert_eq!(driver_of("PenTablet"), Some("XP-Pen's driver"));
        assert_eq!(driver_of("WTabletServicePro.exe"), Some("Wacom's driver"));
        assert_eq!(driver_of("firefox"), None);
        assert_eq!(ids_of_hid("0003:256C:006D.0001"), Some((0x256c, 0x006d)));
        assert_eq!(ids_of_hid("module"), None);
        assert!(kernel_words("hid-generic").contains("keys"));
    }
}
