//! Locking the converter's own process down before it reads an upload (S21-T04).
//!
//! Once [`lock_down`] returns, the process:
//! - can't take more than 1 GiB of memory or 20 s of CPU, or write a file of any size;
//! - can't gain privileges (`no_new_privs`);
//! - can make only the system calls reading memory and its standard input and output need
//!   (seccomp): no opening files, no network, no starting programs. Any other call kills
//!   the process at once.
//!
//! Only Linux (the server's system) has this; elsewhere [`lock_down`] refuses, so the
//! converter never runs unprotected by accident.

/// Memory the process may map.
pub const MEMORY: u64 = 1 << 30;
/// CPU seconds.
pub const CPU_SECONDS: u64 = 20;

#[cfg(target_os = "linux")]
pub fn lock_down() -> Result<(), String> {
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter};
    use std::collections::BTreeMap;

    let limit = |what, n: u64| {
        let r = libc::rlimit {
            rlim_cur: n as libc::rlim_t,
            rlim_max: n as libc::rlim_t,
        };
        // SAFETY: setrlimit reads a valid rlimit.
        if unsafe { libc::setrlimit(what, &r) } != 0 {
            return Err(format!("setrlimit {what} failed"));
        }
        Ok(())
    };
    limit(libc::RLIMIT_AS, MEMORY)?;
    limit(libc::RLIMIT_CPU, CPU_SECONDS)?;
    limit(libc::RLIMIT_FSIZE, 0)?;
    limit(libc::RLIMIT_CORE, 0)?;
    limit(libc::RLIMIT_NPROC, 0)?;

    // SAFETY: plain prctl with integer arguments.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err("no_new_privs failed".into());
    }

    let allowed: &[libc::c_long] = &[
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_brk,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_mprotect,
        libc::SYS_futex,
        libc::SYS_getrandom,
        libc::SYS_clock_gettime,
        libc::SYS_sched_yield,
        libc::SYS_rt_sigreturn,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigaction,
        libc::SYS_sigaltstack,
        // (a panic's abort)
        libc::SYS_gettid,
        libc::SYS_getpid,
        libc::SYS_tgkill,
    ];
    // (c_long is i64 on the 64-bit systems the server runs; the cast keeps others building)
    #[allow(clippy::unnecessary_cast)]
    let rules: BTreeMap<i64, Vec<seccompiler::SeccompRule>> =
        allowed.iter().map(|&n| (n as i64, Vec::new())).collect();
    let arch = std::env::consts::ARCH
        .try_into()
        .map_err(|_| format!("no seccomp for {}", std::env::consts::ARCH))?;
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::KillProcess,
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| e.to_string())?;
    let program: BpfProgram = filter
        .try_into()
        .map_err(|e: seccompiler::BackendError| e.to_string())?;
    seccompiler::apply_filter_all_threads(&program).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn lock_down() -> Result<(), String> {
    Err("the converter runs only on Linux, where it can lock itself down".into())
}
