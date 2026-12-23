//! The system's file dialog (the desktop portal's FileChooser), asked without blocking: the
//! answer arrives later through [`Asked::answer`].
//!
//! For checks with no one to click: `KRAYUMI_DIALOG_ANSWER` = a path answers every dialog
//! with it at once (an empty value: cancelled).

use std::path::PathBuf;
use std::sync::mpsc;

/// What to ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub title: String,
    /// save (a new name) rather than open (an existing file)
    pub save: bool,
    /// the name suggested when saving
    pub name: Option<String>,
    /// file types offered: a label and its patterns ("Krayumi project", ["*.ppstudio"])
    pub filters: Vec<(String, Vec<String>)>,
}

/// A dialog asked; its answer comes later.
#[derive(Debug)]
pub struct Asked {
    rx: mpsc::Receiver<Option<PathBuf>>,
}

impl Asked {
    /// The answer, once there is one: Some(Some(path)) chosen, Some(None) cancelled, None not
    /// yet.
    pub fn answer(&self) -> Option<Option<PathBuf>> {
        self.rx.try_recv().ok()
    }
}

/// Whether the app may open the system's own windows (its file dialog, the file manager).
static SYSTEM_WINDOWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets the app open the system's own windows. Only the app run by its owner does this
/// (`main.rs`, a normal start): tests, checks (`--quit-after`, `--stats`) and anything using
/// the library never open a window on the owner's screen, whatever bus they reach.
pub fn allow_system_windows() {
    SYSTEM_WINDOWS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// See [`allow_system_windows`]; `KRAYUMI_NO_SYSTEM_WINDOWS` forbids them anyway.
pub fn system_windows_allowed() -> bool {
    SYSTEM_WINDOWS.load(std::sync::atomic::Ordering::Relaxed)
        && std::env::var_os("KRAYUMI_NO_SYSTEM_WINDOWS").is_none()
}

/// Whether the system prefers a dark look (the desktop portal's `color-scheme`: 1 is dark),
/// or None when it can't say. Asked only where the app may reach the system (a normal
/// start: a check's private bus could start a portal), on the calling thread: call it off
/// the window's.
pub fn prefers_dark() -> Option<bool> {
    if !system_windows_allowed() {
        return None;
    }
    #[cfg(windows)]
    return win::prefers_dark();
    #[cfg(not(windows))]
    portal_dark()
}

#[cfg(not(windows))]
fn portal_dark() -> Option<bool> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let settings = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .ok()?;
    let v: zbus::zvariant::OwnedValue = settings
        .call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))
        .ok()?;
    let n = u32::try_from(v).ok()?;
    Some(n == 1)
}

/// The folder the dialogs start in (Settings' projects folder; none: the system's choice).
static FOLDER: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Sets the folder the dialogs start in (the current app's `projectFolder`).
pub fn set_folder(dir: Option<PathBuf>) {
    if let Ok(mut f) = FOLDER.lock() {
        *f = dir;
    }
}

/// The folder the dialogs start in, if it's there.
pub fn folder() -> Option<PathBuf> {
    FOLDER
        .lock()
        .ok()
        .and_then(|f| f.clone())
        .filter(|d| d.is_dir())
}

#[cfg(test)]
thread_local! {
    /// (checks: how many dialogs were asked for)
    pub(crate) static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Opens the dialog (on another thread) and returns at once.
pub fn ask(a: Ask) -> Asked {
    #[cfg(test)]
    ASKED.with(|n| n.set(n.get() + 1));
    let (tx, rx) = mpsc::channel();
    if let Some(v) = std::env::var_os("KRAYUMI_DIALOG_ANSWER") {
        let _ = tx.send((!v.is_empty()).then(|| PathBuf::from(v)));
        return Asked { rx };
    }
    if !system_windows_allowed() {
        // (a check or a test: no window on anyone's screen; as if cancelled)
        let _ = tx.send(None);
        return Asked { rx };
    }
    std::thread::spawn(move || {
        #[cfg(windows)]
        let _ = tx.send(win::file_dialog(&a));
        #[cfg(not(windows))]
        let _ = tx.send(portal(&a));
    });
    Asked { rx }
}

/// Asks for a folder (the gallery's projects folder), as [`ask`] asks for a file.
pub fn ask_folder(title: &str) -> Asked {
    #[cfg(test)]
    ASKED.with(|n| n.set(n.get() + 1));
    let (tx, rx) = mpsc::channel();
    if let Some(v) = std::env::var_os("KRAYUMI_DIALOG_ANSWER") {
        let _ = tx.send((!v.is_empty()).then(|| PathBuf::from(v)));
        return Asked { rx };
    }
    if !system_windows_allowed() {
        let _ = tx.send(None);
        return Asked { rx };
    }
    let title = title.to_string();
    std::thread::spawn(move || {
        // (Windows' plain dialog has no folder mode: a name saved in the folder chosen)
        #[cfg(windows)]
        let _ = tx.send(
            win::file_dialog(&Ask {
                title,
                save: true,
                name: Some("Use this folder".into()),
                filters: Vec::new(),
            })
            .and_then(|p| p.parent().map(|d| d.to_path_buf())),
        );
        #[cfg(not(windows))]
        let _ = tx.send(
            match portal_call(
                &Ask {
                    title,
                    save: false,
                    name: None,
                    filters: Vec::new(),
                },
                true,
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("the folder dialog couldn't open: {e}");
                    crate::applog::warn(format!("the folder dialog couldn't open: {e}"));
                    None
                }
            },
        );
    });
    Asked { rx }
}

#[cfg(not(windows))]
/// The portal's FileChooser (org.freedesktop.portal.FileChooser): OpenFile or SaveFile, then
/// its Request's Response signal carries the chosen file. None: cancelled, or no portal.
fn portal(a: &Ask) -> Option<PathBuf> {
    match portal_call(a, false) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("the file dialog couldn't open: {e}");
            crate::applog::warn(format!("the file dialog couldn't open: {e}"));
            None
        }
    }
}

#[cfg(not(windows))]
fn portal_call(a: &Ask, directory: bool) -> zbus::Result<Option<PathBuf>> {
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const DEST: &str = "org.freedesktop.portal.Desktop";
    let conn = zbus::blocking::Connection::session()?;
    // the Request's path is known before calling (from a token of ours), so its Response
    // can't be missed
    let token = format!(
        "krayumi{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() % 1_000_000_000)
    );
    let sender = conn
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let path = request_path(&sender, &token);
    let request =
        zbus::blocking::Proxy::new(&conn, DEST, path.as_str(), "org.freedesktop.portal.Request")?;
    let mut responses = request.receive_signal("Response")?;
    let chooser = zbus::blocking::Proxy::new(
        &conn,
        DEST,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("modal", Value::from(true));
    if directory {
        options.insert("directory", Value::from(true));
    }
    // (it starts in Settings' projects folder: the portal takes its path's bytes, ending 0)
    if let Some(dir) = folder() {
        use std::os::unix::ffi::OsStrExt;
        let mut b = dir.as_os_str().as_bytes().to_vec();
        b.push(0);
        options.insert("current_folder", Value::from(b));
    }
    let filters: Vec<(String, Vec<(u32, String)>)> = a
        .filters
        .iter()
        .map(|(label, pats)| {
            (
                label.clone(),
                pats.iter().map(|p| (0u32, p.clone())).collect(),
            )
        })
        .collect();
    if !filters.is_empty() {
        options.insert("filters", Value::from(filters));
    }
    if let Some(n) = &a.name {
        options.insert("current_name", Value::from(n.as_str()));
    }
    let method = if a.save { "SaveFile" } else { "OpenFile" };
    let _: OwnedObjectPath = chooser.call(method, &("", a.title.as_str(), options))?;
    let Some(msg) = responses.next() else {
        return Ok(None);
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if code != 0 {
        return Ok(None); // cancelled (1) or ended otherwise (2)
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .unwrap_or_default();
    Ok(uris.first().and_then(|u| path_from_uri(u)))
}

#[cfg(not(windows))]
/// Where the portal puts a Request it makes for `sender` (its unique name, ':' dropped and '.'
/// as '_') with our `token`.
fn request_path(sender: &str, token: &str) -> String {
    format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
}

#[cfg(not(windows))]
/// A `file://` URI's path, percent-escapes decoded.
fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // (file://host/path: the path starts at the first '/')
    let rest = &rest[rest.find('/')?..];
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).ok()?, 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Windows: the system's Open and Save dialogs (comdlg32), and its light or dark setting.
#[cfg(windows)]
mod win {
    use super::{Ask, PathBuf};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The Open or Save dialog for `a`; None when cancelled.
    pub fn file_dialog(a: &Ask) -> Option<PathBuf> {
        // the filter: "label\0patterns\0" pairs, ended by another \0 ("*.png;*.jpg")
        let mut filter = String::new();
        for (label, pats) in &a.filters {
            filter.push_str(label);
            filter.push('\0');
            filter.push_str(&pats.join(";"));
            filter.push('\0');
        }
        if a.filters.is_empty() {
            filter.push_str("All files\0*.*\0");
        }
        filter.push('\0');
        let filter: Vec<u16> = filter.encode_utf16().collect();
        let title = wide(&a.title);
        let mut file = vec![0u16; 4096];
        if let Some(n) = &a.name {
            for (i, c) in n.encode_utf16().take(4000).enumerate() {
                file[i] = c;
            }
        }
        let dir = super::folder().map(|d| wide(&d.to_string_lossy()));
        // (the default extension: the first pattern's, "*.ppstudio" → "ppstudio")
        let ext = a
            .filters
            .first()
            .and_then(|f| f.1.first())
            .and_then(|p| p.strip_prefix("*."))
            .map(wide);
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        if let Some(d) = &dir {
            ofn.lpstrInitialDir = d.as_ptr();
        }
        if let Some(e) = &ext {
            ofn.lpstrDefExt = e.as_ptr();
        }
        ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
        // SAFETY: every buffer the struct points at lives until the call returns
        let ok = unsafe {
            if a.save {
                ofn.Flags |= OFN_OVERWRITEPROMPT;
                GetSaveFileNameW(&mut ofn)
            } else {
                ofn.Flags |= OFN_FILEMUSTEXIST;
                GetOpenFileNameW(&mut ofn)
            }
        };
        if ok == 0 {
            return None;
        }
        let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
        Some(PathBuf::from(String::from_utf16_lossy(&file[..end])))
    }

    /// Whether apps should look dark (Settings › Personalisation › Colours).
    pub fn prefers_dark() -> Option<bool> {
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let name = wide("AppsUseLightTheme");
        let mut v: u32 = 0;
        let mut n = 4u32;
        // SAFETY: reads one DWORD into `v`
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut v as *mut u32).cast(),
                &mut n,
            )
        };
        (r == 0).then_some(v == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn uris_become_paths() {
        assert_eq!(
            path_from_uri("file:///home/ali/My%20Films/Ember%E2%80%99s%20cut.ppstudio"),
            Some(PathBuf::from("/home/ali/My Films/Ember’s cut.ppstudio"))
        );
        assert_eq!(
            path_from_uri("file://localhost/tmp/a.mp4"),
            Some(PathBuf::from("/tmp/a.mp4"))
        );
        assert_eq!(path_from_uri("https://example.org/a"), None);
        // a stray % stays as it is
        assert_eq!(
            path_from_uri("file:///tmp/100%"),
            Some(PathBuf::from("/tmp/100%"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn the_request_path_follows_the_portal_rule() {
        assert_eq!(
            request_path("1_42", "krayumi7"),
            "/org/freedesktop/portal/desktop/request/1_42/krayumi7"
        );
    }

    #[test]
    fn checks_answer_at_once() {
        // (the variable is read at each ask; set for this test only)
        // SAFETY: tests touching the environment run in this one test
        unsafe { std::env::set_var("KRAYUMI_DIALOG_ANSWER", "/tmp/x.ppstudio") };
        let a = ask(Ask {
            title: "Open".into(),
            save: false,
            name: None,
            filters: vec![],
        });
        assert_eq!(a.answer(), Some(Some(PathBuf::from("/tmp/x.ppstudio"))));
        unsafe { std::env::set_var("KRAYUMI_DIALOG_ANSWER", "") };
        let a = ask(Ask {
            title: "Open".into(),
            save: false,
            name: None,
            filters: vec![],
        });
        assert_eq!(a.answer(), Some(None), "empty: cancelled");
        unsafe { std::env::remove_var("KRAYUMI_DIALOG_ANSWER") };
        // no answer given, and the system's windows not allowed (as in every test): cancelled
        // at once, no dialog
        let a = ask(Ask {
            title: "Open".into(),
            save: false,
            name: None,
            filters: vec![],
        });
        assert_eq!(a.answer(), Some(None));
    }
}
