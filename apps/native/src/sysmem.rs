//! How much memory the computer has, for the layers' budget (S18-T36): the painter may keep
//! as many layers as half of it holds (`brush::layer_cap_for`).

/// The computer's memory, bytes (none: it couldn't be read).
pub fn total() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let t = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: u64 = t
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        Some(kb * 1024)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: a zeroed struct with its length set, as the call asks
        (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.ullTotalPhys)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// The layers' share: half the computer's memory (4 GiB when it can't be read).
pub fn layer_budget() -> u64 {
    total().map_or(brush::DEFAULT_MEMORY_BUDGET, |t| t / 2)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_budget_is_half_the_memory() {
        if let Some(t) = super::total() {
            assert!(t > 256 << 20, "{t}");
            assert_eq!(super::layer_budget(), t / 2);
        }
        // a 4K canvas on a 16 GiB computer: a few hundred layers; 16K: the minimum
        assert!(brush::layer_cap_for(3840, 2160, 8 << 30) > 400);
        assert_eq!(
            brush::layer_cap_for(16384, 16384, 8 << 30),
            brush::MIN_LAYER_CAP
        );
        assert_eq!(brush::layer_cap_for(500, 500, 8 << 30), brush::MAX_LAYERS);
    }
}
