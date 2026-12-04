//! The process's memory allocator, as the platform has it.
//!
//! glibc gives each thread that allocates an arena of its own (up to eight a core) and keeps
//! what's freed in it for that thread. The app's threads that decode and style drawings ahead
//! of time allocate tiles by the hundred and free them a moment later, so tens of megabytes
//! stayed held in their arenas (about 70 MiB at 4K, measured). Two arenas hold what's freed
//! for everyone.

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn mallopt(param: i32, value: i32) -> i32;
}

/// glibc's `M_ARENA_MAX`.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const M_ARENA_MAX: i32 = -8;

/// Keep the allocator to a couple of arenas (call once, early, before threads start).
pub fn share_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only changes the allocator's settings
    unsafe {
        mallopt(M_ARENA_MAX, 2);
    }
}
