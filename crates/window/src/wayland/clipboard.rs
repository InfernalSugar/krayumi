//! Text on the system's clipboard (`wl_data_device`: what Ctrl+C and Ctrl+V share between
//! apps), and waking the window from another thread.
//!
//! - **Copy:** [`crate::Window::set_clipboard`] offers the text as the selection, and
//!   [`crate::Window::set_clipboard_picture`] a picture (`image/png`, transparency kept); the
//!   compositor asks for it when another app pastes, and it's written then.
//! - **Paste:** [`crate::Window::request_paste`] asks the selection's owner for its text; it
//!   arrives later as [`crate::InputEvent::Paste`] (read on its own thread, so the window
//!   never waits on another app).
//! - **Pictures:** [`crate::Window::request_picture`] asks for the selection's PNG (another
//!   app's copied picture); it arrives as [`crate::InputEvent::PastePicture`].
//! - **Dropping files:** a drag from a file manager is accepted as a list of files
//!   (`text/uri-list`); when it's dropped they arrive as [`crate::InputEvent::Dropped`].
//! - **Dragging files out:** [`crate::Window::start_file_drag`] drags this app's files to
//!   another app (a file manager, the desktop) as a `text/uri-list`; the window doesn't take
//!   its own drag as a drop.
//! - **Waking:** [`Waker::wake`] ends the window's wait from any thread (a pipe the wait
//!   watches as well as the compositor's socket), so work that arrives from elsewhere (the
//!   network) is handled at once without the window polling.

use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use wayland_client::protocol::{
    wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source,
};
use wayland_client::{Connection, Dispatch, QueueHandle, event_created_child};

use super::State;

/// The text types offered and taken, best first.
const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// The most text a paste takes (an invite code is ~150 bytes; nothing pasted needs more).
const MAX_PASTE: u64 = 1 << 20;
/// The largest picture a paste takes (a 8K picture as PNG is well under it).
const MAX_PICTURE: u64 = 256 << 20;
/// A picture's type, as apps offer copied pictures.
const PNG: &str = "image/png";
/// A list of files dragged from a file manager.
const URI_LIST: &str = "text/uri-list";

/// Ends the window's wait from any thread ([`crate::Window::waker`]).
#[derive(Clone, Debug)]
pub struct Waker(Arc<UnixStream>);

impl Waker {
    /// The window wakes (at once if it's waiting, else at its next wait).
    pub fn wake(&self) {
        // (a full pipe is already a wake)
        let _ = (&*self.0).write(&[1]);
    }
}

/// The window's side of the pipe.
pub(crate) struct Wake {
    rx: UnixStream,
    tx: Arc<UnixStream>,
}

impl Wake {
    pub(crate) fn new() -> std::io::Result<Wake> {
        let (rx, tx) = UnixStream::pair()?;
        rx.set_nonblocking(true)?;
        tx.set_nonblocking(true)?;
        Ok(Wake {
            rx,
            tx: Arc::new(tx),
        })
    }

    pub(crate) fn waker(&self) -> Waker {
        Waker(self.tx.clone())
    }

    pub(crate) fn fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.rx.as_fd()
    }

    /// Empties the pipe; whether anything was in it.
    pub(crate) fn drain(&self) -> bool {
        let mut buf = [0u8; 64];
        let mut any = false;
        while let Ok(n) = (&self.rx).read(&mut buf) {
            if n == 0 {
                break;
            }
            any = true;
        }
        any
    }
}

/// Files dropped, and where (logical px).
pub(crate) type Drop = (Vec<std::path::PathBuf>, f64, f64);

/// What the clipboard keeps between the compositor's events.
#[derive(Default)]
pub(crate) struct Clip {
    pub(crate) device: Option<wl_data_device::WlDataDevice>,
    /// the text this app offers, and its source
    pub(crate) mine: Option<(wl_data_source::WlDataSource, Offer)>,
    /// offers being described (their text types so far)
    pub(crate) offers: Vec<(wl_data_offer::WlDataOffer, Vec<String>)>,
    /// the selection now (another app's, or this one's), and its text types
    pub(crate) selection: Option<(wl_data_offer::WlDataOffer, Vec<String>)>,
    /// pastes read on their threads, waiting to be taken as input
    pub(crate) arrived: Arc<Mutex<Vec<String>>>,
    /// the last input's serial (setting the selection needs one)
    pub(crate) serial: u32,
    /// pictures read on their threads, waiting to be taken as input
    pub(crate) pictures: Arc<Mutex<Vec<Vec<u8>>>>,
    /// a drag over the window: its offer (with files), where it is now
    pub(crate) drag: Option<(wl_data_offer::WlDataOffer, f64, f64)>,
    /// files dropped, read on their threads (and their offer, finished when they're taken)
    pub(crate) dropped: Arc<Mutex<Vec<Drop>>>,
    pub(crate) dropping: Vec<wl_data_offer::WlDataOffer>,
    /// wakes the window when a drop's files have been read
    pub(crate) waker: Option<Waker>,
    /// this app's files being dragged out: the drag's source and the list it gives
    pub(crate) drag_out: Option<(wl_data_source::WlDataSource, String)>,
}

/// What this app offers as the selection.
#[derive(Debug, Clone)]
pub(crate) enum Offer {
    Text(String),
    /// a PNG's bytes
    Png(std::sync::Arc<Vec<u8>>),
}

impl Clip {
    /// The best text type an offer has.
    fn text_type(types: &[String]) -> Option<&'static str> {
        TEXT.into_iter().find(|t| types.iter().any(|x| x == t))
    }
}

pub(crate) fn set(
    st: &mut State,
    manager: Option<&wl_data_device_manager::WlDataDeviceManager>,
    qh: &QueueHandle<State>,
    text: &str,
) -> bool {
    let (Some(m), Some(dev)) = (manager, st.clip.device.as_ref()) else {
        return false;
    };
    let src = m.create_data_source(qh, ());
    for t in TEXT {
        src.offer(t.into());
    }
    dev.set_selection(Some(&src), st.clip.serial);
    if let Some((old, _)) = st.clip.mine.replace((src, Offer::Text(text.to_string()))) {
        old.destroy();
    }
    true
}

/// Offers a picture (PNG bytes) as the selection, for pasting into any app.
pub(crate) fn set_png(
    st: &mut State,
    manager: Option<&wl_data_device_manager::WlDataDeviceManager>,
    qh: &QueueHandle<State>,
    png: Vec<u8>,
) -> bool {
    let (Some(m), Some(dev)) = (manager, st.clip.device.as_ref()) else {
        return false;
    };
    let src = m.create_data_source(qh, ());
    src.offer(PNG.into());
    dev.set_selection(Some(&src), st.clip.serial);
    if let Some((old, _)) = st
        .clip
        .mine
        .replace((src, Offer::Png(std::sync::Arc::new(png))))
    {
        old.destroy();
    }
    true
}

/// Starts dragging `paths` out of the window (the press that began it: the last input's
/// serial). False when the compositor offers no drag and drop.
pub(crate) fn start_drag(
    st: &mut State,
    manager: Option<&wl_data_device_manager::WlDataDeviceManager>,
    qh: &QueueHandle<State>,
    surface: &wayland_client::protocol::wl_surface::WlSurface,
    paths: &[std::path::PathBuf],
) -> bool {
    let (Some(m), Some(dev)) = (manager, st.clip.device.as_ref()) else {
        return false;
    };
    if paths.is_empty() {
        return false;
    }
    let src = m.create_data_source(qh, ());
    src.offer(URI_LIST.into());
    if wayland_client::Proxy::version(&src) >= 3 {
        src.set_actions(wl_data_device_manager::DndAction::Copy);
    }
    let list: String = paths.iter().map(|p| file_uri(p) + "\r\n").collect();
    dev.start_drag(Some(&src), surface, None, st.clip.serial);
    if let Some((old, _)) = st.clip.drag_out.replace((src, list)) {
        old.destroy();
    }
    true
}

/// A local file's `file://` URL (bytes outside the plain ones percent-escaped).
pub fn file_uri(p: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Whether the selection is another app's picture (Ctrl+V pastes it rather than this app's
/// own copy, as the current app's paste does).
pub(crate) fn has_picture(st: &State) -> bool {
    st.clip.mine.is_none()
        && st
            .clip
            .selection
            .as_ref()
            .is_some_and(|(_, types)| types.iter().any(|t| t == PNG))
}

/// Asks for the selection's picture: it arrives as [`crate::InputEvent::PastePicture`]
/// (true), or there's none.
pub(crate) fn request_picture(st: &mut State, waker: Waker) -> bool {
    if !has_picture(st) {
        return false;
    }
    let Some((offer, _)) = &st.clip.selection else {
        return false;
    };
    let Ok((rx, tx)) = UnixStream::pair() else {
        return false;
    };
    offer.receive(PNG.into(), tx.as_fd());
    drop(tx);
    let pictures = st.clip.pictures.clone();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = rx.set_read_timeout(Some(std::time::Duration::from_secs(10)));
        if (&rx).take(MAX_PICTURE).read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
            if let Ok(mut p) = pictures.lock() {
                p.push(bytes);
            }
            waker.wake();
        }
    });
    true
}

/// The files a `text/uri-list` names (local ones: `file://` URLs, percent-decoded).
pub fn uri_list_paths(list: &str) -> Vec<std::path::PathBuf> {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let rest = l.strip_prefix("file://")?;
            // (file://host/path: the path after the host; the local host is empty)
            let path = &rest[rest.find('/')?..];
            let mut out = Vec::with_capacity(path.len());
            let b = path.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'%'
                    && i + 2 < b.len()
                    && let Ok(v) = u8::from_str_radix(&path[i + 1..i + 3], 16)
                {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b[i]);
                i += 1;
            }
            use std::os::unix::ffi::OsStringExt;
            Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(out)))
        })
        .collect()
}

/// Asks for the selection's text: it arrives as a paste (true), or there's none.
pub(crate) fn request(st: &mut State, waker: Waker) -> bool {
    // this app's own text (until another app takes the selection): no need to ask
    match &st.clip.mine {
        Some((_, Offer::Text(text))) => {
            st.input.push(crate::InputEvent::Paste(text.clone()));
            return true;
        }
        // (a picture of this app's: no text to paste)
        Some((_, Offer::Png(_))) => return false,
        None => {}
    }
    let Some((offer, types)) = &st.clip.selection else {
        return false;
    };
    let Some(t) = Clip::text_type(types) else {
        return false;
    };
    let Ok((rx, tx)) = UnixStream::pair() else {
        return false;
    };
    offer.receive(t.into(), tx.as_fd());
    drop(tx);
    let arrived = st.clip.arrived.clone();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = rx.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        if (&rx).take(MAX_PASTE).read_to_string(&mut text).is_ok() && !text.is_empty() {
            if let Ok(mut a) = arrived.lock() {
                a.push(text);
            }
            waker.wake();
        }
    });
    true
}

impl Dispatch<wl_data_device_manager::WlDataDeviceManager, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_device_manager::WlDataDeviceManager,
        _: wl_data_device_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_data_device::WlDataDevice,
        e: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event as E;
        use wl_data_device_manager::DndAction;
        match e {
            E::DataOffer { id } => s.clip.offers.push((id, Vec::new())),
            // a drag comes over the window: taken if it's files
            E::Enter {
                serial, x, y, id, ..
            } => {
                let Some(id) = id else { return };
                // (this app's own files dragged out: not a drop on it)
                if s.clip.drag_out.is_some() {
                    id.accept(serial, None);
                    return;
                }
                let files = s
                    .clip
                    .offers
                    .iter()
                    .any(|(o, types)| *o == id && types.iter().any(|t| t == URI_LIST));
                if files {
                    id.accept(serial, Some(URI_LIST.into()));
                    id.set_actions(DndAction::Copy, DndAction::Copy);
                    s.clip.drag = Some((id, x, y));
                } else {
                    id.accept(serial, None);
                }
            }
            E::Motion { x, y, .. } => {
                if let Some(d) = &mut s.clip.drag {
                    (d.1, d.2) = (x, y);
                }
            }
            E::Leave => {
                if let Some((o, ..)) = s.clip.drag.take() {
                    s.clip.offers.retain(|(x, _)| *x != o);
                    o.destroy();
                }
            }
            // dropped: the list read on its own thread (the offer finished once it's taken)
            E::Drop => {
                let Some((offer, x, y)) = s.clip.drag.take() else {
                    return;
                };
                s.clip.offers.retain(|(o, _)| *o != offer);
                let Ok((rx, tx)) = UnixStream::pair() else {
                    offer.destroy();
                    return;
                };
                offer.receive(URI_LIST.into(), tx.as_fd());
                drop(tx);
                s.clip.dropping.push(offer);
                let dropped = s.clip.dropped.clone();
                let waker = s.clip.waker.clone();
                std::thread::spawn(move || {
                    let mut text = String::new();
                    let _ = rx.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    let _ = (&rx).take(MAX_PASTE).read_to_string(&mut text);
                    let paths = uri_list_paths(&text);
                    if let Ok(mut d) = dropped.lock() {
                        d.push((paths, x, y));
                    }
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
            }
            E::Selection { id } => {
                let next = id.and_then(|id| {
                    let i = s.clip.offers.iter().position(|(o, _)| *o == id)?;
                    Some(s.clip.offers.remove(i))
                });
                if let Some((old, _)) = std::mem::replace(&mut s.clip.selection, next) {
                    old.destroy();
                }
                // (offers that were for dragging are let go too, but not one being dragged now)
                let dragging = s.clip.drag.as_ref().map(|d| d.0.clone());
                for (o, _) in s.clip.offers.drain(..) {
                    if Some(&o) != dragging.as_ref() {
                        o.destroy();
                    }
                }
                if let Some(d) = dragging {
                    s.clip.offers.push((d, vec![URI_LIST.into()]));
                }
            }
            _ => {}
        }
    }

    event_created_child!(State, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, ()> for State {
    fn event(
        s: &mut Self,
        offer: &wl_data_offer::WlDataOffer,
        e: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = e {
            // (a picture is wanted from the selection, as well as text)
            for (o, types) in s.clip.offers.iter_mut().chain(s.clip.selection.iter_mut()) {
                if o == offer {
                    types.push(mime_type.clone());
                }
            }
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, ()> for State {
    fn event(
        s: &mut Self,
        src: &wl_data_source::WlDataSource,
        e: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_data_source::Event::Send { fd, mime_type } => {
                if let Some((mine, offer)) = &s.clip.mine
                    && mine == src
                {
                    match offer {
                        Offer::Text(text) => write_out(fd, text.clone().into_bytes()),
                        Offer::Png(png) if mime_type == PNG => {
                            let png = png.clone();
                            std::thread::spawn(move || {
                                let mut f = std::fs::File::from(fd);
                                let _ = f.write_all(&png);
                            });
                        }
                        Offer::Png(_) => {}
                    }
                } else if let Some((out, list)) = &s.clip.drag_out
                    && out == src
                {
                    write_out(fd, list.clone().into_bytes());
                }
            }
            wl_data_source::Event::Cancelled => {
                if s.clip.mine.as_ref().is_some_and(|(m, _)| m == src) {
                    s.clip.mine = None;
                }
                if s.clip.drag_out.as_ref().is_some_and(|(m, _)| m == src) {
                    s.clip.drag_out = None;
                }
                src.destroy();
            }
            // a drag out ended (dropped and taken)
            wl_data_source::Event::DndFinished
                if s.clip.drag_out.as_ref().is_some_and(|(m, _)| m == src) =>
            {
                s.clip.drag_out = None;
                src.destroy();
            }
            _ => {}
        }
    }
}

/// Writes the text to the pasting app (on its own thread: the other app may read slowly).
fn write_out(fd: OwnedFd, bytes: Vec<u8>) {
    std::thread::spawn(move || {
        let mut f = std::fs::File::from(fd);
        let _ = f.write_all(&bytes);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_files_url_escapes_what_isnt_plain() {
        assert_eq!(
            file_uri(std::path::Path::new("/home/a/My drawings/fox #2.ppstudio")),
            "file:///home/a/My%20drawings/fox%20%232.ppstudio"
        );
        // and reads back as the same file
        let p = std::path::PathBuf::from("/tmp/é ü/x.ppstudio");
        assert_eq!(uri_list_paths(&(file_uri(&p) + "\r\n")), [p]);
    }

    #[test]
    fn a_dropped_file_list_names_its_files() {
        let list = "# a comment\r\nfile:///home/ana/Walk%20cycle.ppstudio\r\nfile://localhost/tmp/a.png\r\nhttps://example.com/x.png\r\n";
        assert_eq!(
            uri_list_paths(list),
            [
                std::path::PathBuf::from("/home/ana/Walk cycle.ppstudio"),
                std::path::PathBuf::from("/tmp/a.png"),
            ]
        );
        assert!(uri_list_paths("").is_empty());
        // (a stray % stays as it is)
        assert_eq!(
            uri_list_paths("file:///a%2"),
            [std::path::PathBuf::from("/a%2")]
        );
    }
}
