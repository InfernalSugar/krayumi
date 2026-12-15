//! Pages sent to a printer through the system's own print dialog (S19-T16, #645), without
//! blocking the window: on Linux the desktop portal's Print (PreparePrint shows the dialog,
//! then Print takes the PDF), on Windows the Print dialog and the printer drawn on
//! directly. Where there's neither (no portal with Print, macOS), the PDF opens in the
//! system's viewer, to print from there.
//!
//! Never from tests or checks: only the app its owner started may open the system's
//! windows ([`crate::shell::dialog::system_windows_allowed`]).

use std::path::Path;
use std::sync::Arc;

/// Prints the pages: `pdf` is them as a PDF (`points` its paper, `landscape` its way up),
/// `pages` the same pages as pictures (RGBA, `size` px each). Returns at once.
pub fn send(
    title: &str,
    pdf: &Path,
    pages: Arc<Vec<Vec<u8>>>,
    size: (u32, u32),
    points: (f64, f64),
    landscape: bool,
) {
    if !crate::shell::dialog::system_windows_allowed() {
        return;
    }
    let title = title.to_string();
    let pdf = pdf.to_path_buf();
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            let _ = (&pdf, points, landscape);
            if let Err(e) = win::print(&title, &pages, size) {
                eprintln!("printing didn't work: {e}");
                crate::applog::warn(format!("printing didn't work: {e}"));
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&pages, size);
            if let Err(e) = portal_print(&title, &pdf, points, landscape) {
                eprintln!("the print dialog couldn't open ({e}): opening the PDF to print");
                open_pdf(&pdf);
            }
        }
    });
}

/// The PDF opened in the system's viewer.
#[cfg(not(windows))]
fn open_pdf(pdf: &Path) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener).arg(pdf).spawn();
}

/// A token for a portal Request (its path is known before calling: no Response missed).
#[cfg(not(windows))]
fn token(tag: &str) -> String {
    format!(
        "krayumi{tag}{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() % 1_000_000_000)
    )
}

/// The portal's Print: the dialog (PreparePrint), then the PDF handed over (Print).
#[cfg(not(windows))]
fn portal_print(title: &str, pdf: &Path, points: (f64, f64), landscape: bool) -> zbus::Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const DEST: &str = "org.freedesktop.portal.Desktop";
    let conn = zbus::blocking::Connection::session()?;
    let sender = conn
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = |token: &str| {
        zbus::blocking::Proxy::new(
            &conn,
            DEST,
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
            "org.freedesktop.portal.Request",
        )
    };
    let print = zbus::blocking::Proxy::new(
        &conn,
        DEST,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Print",
    )?;
    // the dialog, set to our paper
    let first = token("print");
    let req = request(&first)?;
    let mut responses = req.receive_signal("Response")?;
    let settings: HashMap<&str, Value> = HashMap::new();
    let mut setup: HashMap<&str, Value> = HashMap::new();
    let mm = |pt: f64| pt / 72.0 * 25.4;
    // (the page setup's size is the paper's, portrait; the orientation turns it)
    let (w, h) = if landscape {
        (points.1, points.0)
    } else {
        points
    };
    setup.insert("Width", Value::from(mm(w)));
    setup.insert("Height", Value::from(mm(h)));
    setup.insert(
        "Orientation",
        Value::from(if landscape { "landscape" } else { "portrait" }),
    );
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(first.as_str()));
    options.insert("modal", Value::from(true));
    let _: OwnedObjectPath = print.call("PreparePrint", &("", title, settings, setup, options))?;
    let Some(msg) = responses.next() else {
        return Ok(());
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if code != 0 {
        return Ok(()); // cancelled
    }
    let job = results
        .get("token")
        .and_then(|v| u32::try_from(v.clone()).ok())
        .unwrap_or(0);
    // the PDF handed over
    let second = token("job");
    let req = request(&second)?;
    let mut done = req.receive_signal("Response")?;
    let file = std::fs::File::open(pdf).map_err(|e| zbus::Error::Failure(e.to_string()))?;
    let fd = zbus::zvariant::Fd::from(std::os::fd::AsFd::as_fd(&file));
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(second.as_str()));
    options.insert("modal", Value::from(true));
    options.insert("token", Value::from(job));
    let _: OwnedObjectPath = print.call("Print", &("", title, fd, options))?;
    let _ = done.next();
    Ok(())
}

/// Windows: the Print dialog (comdlg32), then each page drawn on the printer, fitted to
/// what it can print and centred.
#[cfg(windows)]
mod win {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps, HALFTONE,
        HORZRES, SRCCOPY, SetStretchBltMode, StretchDIBits, VERTRES,
    };
    use windows_sys::Win32::Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PRINTDLGW, PrintDlgW,
    };

    pub fn print(title: &str, pages: &[Vec<u8>], (w, h): (u32, u32)) -> Result<(), String> {
        let mut pd: PRINTDLGW = unsafe { std::mem::zeroed() };
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS;
        pd.nCopies = 1;
        // SAFETY: `pd` is a zeroed PRINTDLGW with its size set
        if unsafe { PrintDlgW(&mut pd) } == 0 {
            return Ok(()); // cancelled
        }
        let dc = pd.hDC;
        if dc.is_null() {
            return Err("the printer gave nothing to draw on".into());
        }
        let name: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let mut doc: DOCINFOW = unsafe { std::mem::zeroed() };
        doc.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
        doc.lpszDocName = name.as_ptr();
        // SAFETY: `dc` is the printer's, from the dialog; every buffer outlives its call
        let result = unsafe {
            if StartDocW(dc, &doc) <= 0 {
                DeleteDC(dc);
                return Err("the printer didn't start".into());
            }
            let (dw, dh) = (
                GetDeviceCaps(dc, HORZRES as i32),
                GetDeviceCaps(dc, VERTRES as i32),
            );
            let k = (dw as f64 / w.max(1) as f64).min(dh as f64 / h.max(1) as f64);
            let (tw, th) = ((w as f64 * k) as i32, (h as f64 * k) as i32);
            let (x, y) = ((dw - tw) / 2, (dh - th) / 2);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w as i32;
            // (top row first)
            info.bmiHeader.biHeight = -(h as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            SetStretchBltMode(dc, HALFTONE);
            let mut ok = true;
            for page in pages {
                // (RGBA to the BGRA Windows reads)
                let bgra: Vec<u8> = page
                    .chunks_exact(4)
                    .flat_map(|p| [p[2], p[1], p[0], 255])
                    .collect();
                StartPage(dc);
                let drawn = StretchDIBits(
                    dc,
                    x,
                    y,
                    tw,
                    th,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    bgra.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                ok &= drawn > 0;
                EndPage(dc);
            }
            EndDoc(dc);
            DeleteDC(dc);
            ok
        };
        if result {
            Ok(())
        } else {
            Err("a page couldn't be drawn on the printer".into())
        }
    }
}
