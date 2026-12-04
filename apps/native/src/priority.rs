//! Threads that work in the background (decoding drawings ahead, exports, sound, drawing
//! together) run below the window's, so the window always gets a core when it has a frame
//! to draw.

/// The calling thread runs behind the window's by `nice` (Linux's nice value, 0–19; on
/// Windows any nice above 0 is "below normal", 10 and over "lowest").
pub fn lower_this_thread(nice: i32) {
    #[cfg(target_os = "linux")]
    // SAFETY: setpriority on the calling thread (on Linux, who 0 is this thread)
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, nice);
    }
    #[cfg(windows)]
    // SAFETY: the calling thread's own priority
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
            THREAD_PRIORITY_LOWEST,
        };
        let p = if nice >= 10 {
            THREAD_PRIORITY_LOWEST
        } else {
            THREAD_PRIORITY_BELOW_NORMAL
        };
        if nice > 0 {
            SetThreadPriority(GetCurrentThread(), p);
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = nice;
}

/// Gives what the allocator holds freed back to the system (glibc's `malloc_trim`; nothing
/// to do elsewhere).
pub fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: glibc's own call, no arguments that matter
    unsafe {
        libc::malloc_trim(0);
    }
}
