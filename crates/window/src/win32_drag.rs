//! Dragging files out of the window on Windows (OLE drag and drop): the shell makes the
//! files' data object (it offers `CF_HDROP` and the shell's own formats, so Explorer, the
//! desktop, chat and mail apps take the files), and a small `IDropSource` of ours says
//! when the drag ends: the left button let go (dropped) or Escape (cancelled).
//!
//! `DoDragDrop` runs its own message loop until the drag ends: the window's messages keep
//! coming (it repaints), but the app's own loop waits.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, E_NOINTERFACE, E_POINTER,
    S_OK,
};
use windows_sys::Win32::System::Ole::{DROPEFFECT_COPY, DoDragDrop, OleInitialize};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{ILFree, SHCreateDataObject, SHParseDisplayName};
use windows_sys::core::{BOOL, GUID, HRESULT};

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IDROPSOURCE: GUID = GUID::from_u128(0x00000121_0000_0000_c000_000000000046);
const IID_IDATAOBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
/// `grfKeyState`'s left button (MK_LBUTTON)
const MK_LBUTTON: u32 = 0x0001;
/// DROPEFFECT_LINK: a shortcut, where the target prefers one
const DROPEFFECT_LINK: u32 = 4;

/// IDropSource's table: IUnknown's three, then QueryContinueDrag and GiveFeedback.
#[repr(C)]
struct DropSourceVtbl {
    query_interface:
        unsafe extern "system" fn(*mut DropSource, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut DropSource) -> u32,
    release: unsafe extern "system" fn(*mut DropSource) -> u32,
    query_continue_drag: unsafe extern "system" fn(*mut DropSource, BOOL, u32) -> HRESULT,
    give_feedback: unsafe extern "system" fn(*mut DropSource, u32) -> HRESULT,
}

#[repr(C)]
struct DropSource {
    vtbl: *const DropSourceVtbl,
    refs: AtomicU32,
}

static VTBL: DropSourceVtbl = DropSourceVtbl {
    query_interface,
    add_ref,
    release,
    query_continue_drag,
    give_feedback,
};

unsafe extern "system" fn query_interface(
    this: *mut DropSource,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM hands valid pointers; `this` lives while it has references
    unsafe {
        let iid = &*iid;
        if same(iid, &IID_IUNKNOWN) || same(iid, &IID_IDROPSOURCE) {
            add_ref(this);
            *out = this as *mut c_void;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

fn same(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

unsafe extern "system" fn add_ref(this: *mut DropSource) -> u32 {
    // SAFETY: `this` is a live DropSource
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut DropSource) -> u32 {
    // SAFETY: `this` is a live DropSource, made by Box::into_raw; freed at its last release
    unsafe {
        let left = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            drop(Box::from_raw(this));
        }
        left
    }
}

/// Escape cancels; the left button let go drops; otherwise the drag goes on.
unsafe extern "system" fn query_continue_drag(
    _this: *mut DropSource,
    escape: BOOL,
    keys: u32,
) -> HRESULT {
    drag_step(escape != 0, keys)
}

fn drag_step(escape: bool, keys: u32) -> HRESULT {
    if escape {
        DRAGDROP_S_CANCEL
    } else if keys & MK_LBUTTON == 0 {
        DRAGDROP_S_DROP
    } else {
        S_OK
    }
}

/// The system's own drag cursors.
unsafe extern "system" fn give_feedback(_this: *mut DropSource, _effect: u32) -> HRESULT {
    DRAGDROP_S_USEDEFAULTCURSORS
}

/// A file's path as the shell's item list (absolute: from the desktop), freed on drop.
struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        // SAFETY: made by SHParseDisplayName, freed once
        unsafe { ILFree(self.0) }
    }
}

fn pidl(path: &std::path::Path) -> Option<Pidl> {
    let path = std::path::absolute(path).ok()?;
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect();
    let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: a NUL-ended wide string; `p` written on success
    let hr = unsafe {
        SHParseDisplayName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut p,
            0,
            std::ptr::null_mut(),
        )
    };
    (hr >= 0 && !p.is_null()).then_some(Pidl(p))
}

/// Drags `paths` out of the window as files, until the pointer's button is let go: true
/// when they were dropped somewhere. Call while the button that began it is held (the
/// window's mouse capture is let go first, so other windows see the drag).
pub(crate) fn drag_files(paths: &[PathBuf]) -> bool {
    let items: Vec<Pidl> = paths.iter().filter_map(|p| pidl(p)).collect();
    if items.is_empty() {
        return false;
    }
    // SAFETY: OLE on this (the window's) thread, once: later calls only count up; the
    // data object and drop source are COM objects released after the drag
    unsafe {
        // (S_FALSE: already on; RPC_E_CHANGED_MODE: the thread is COM's free-threaded one,
        // where OLE's drag can't run)
        if OleInitialize(std::ptr::null()) < 0 {
            return false;
        }
        let list: Vec<*const ITEMIDLIST> = items.iter().map(|p| p.0 as *const _).collect();
        let mut data: *mut c_void = std::ptr::null_mut();
        // (no folder: the lists are absolute, from the desktop)
        let hr = SHCreateDataObject(
            std::ptr::null(),
            list.len() as u32,
            list.as_ptr(),
            std::ptr::null_mut(),
            &IID_IDATAOBJECT,
            &mut data,
        );
        if hr < 0 || data.is_null() {
            return false;
        }
        let source = Box::into_raw(Box::new(DropSource {
            vtbl: &VTBL,
            refs: AtomicU32::new(1),
        }));
        windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        let mut effect = 0u32;
        let hr = DoDragDrop(
            data,
            source as *mut c_void,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
        release(source);
        // the data object's own Release (its table starts as IUnknown's)
        let vtbl = *(data as *const *const windows_sys::core::IUnknown_Vtbl);
        ((*vtbl).Release)(data);
        hr == DRAGDROP_S_DROP && effect != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drag_ends_when_the_button_is_let_go_or_escape_is_pressed() {
        assert_eq!(drag_step(false, MK_LBUTTON), S_OK);
        assert_eq!(drag_step(false, 0), DRAGDROP_S_DROP);
        assert_eq!(drag_step(true, MK_LBUTTON), DRAGDROP_S_CANCEL);
    }

    #[test]
    fn the_drop_source_answers_for_itself_and_frees_itself() {
        let s = Box::into_raw(Box::new(DropSource {
            vtbl: &VTBL,
            refs: AtomicU32::new(1),
        }));
        let mut out = std::ptr::null_mut();
        // SAFETY: a live DropSource, released back to nothing
        unsafe {
            assert_eq!(query_interface(s, &IID_IDROPSOURCE, &mut out), S_OK);
            assert_eq!(out, s as *mut c_void);
            assert_eq!(
                query_interface(s, &IID_IDATAOBJECT, &mut out),
                E_NOINTERFACE
            );
            assert!(out.is_null());
            assert_eq!(release(s), 1);
            assert_eq!(release(s), 0);
        }
    }

    #[test]
    fn a_file_becomes_the_shells_item_list() {
        let f = std::env::temp_dir().join("krayumi-drag-test.ppstudio");
        std::fs::write(&f, b"x").unwrap();
        assert!(pidl(&f).is_some());
        std::fs::remove_file(&f).unwrap();
    }
}
