//! How busy a machine is, for the dashboard.
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Load {
    /// Of all processors together, from 0 to 1.
    pub cpu: f32,
    /// In kB: used, and in all.
    pub memory: (u64, u64),
    /// The same for the disk the person's own folder is on.
    pub disk: (u64, u64),
}

/// Takes a moment: how busy the processor is only shows over time.
pub(super) fn now() -> Result<Load, String> {
    let before = os::times()?;
    std::thread::sleep(Duration::from_millis(250));
    Ok(Load { cpu: busy(before, os::times()?), memory: os::memory()?, disk: os::disk()? })
}

/// Idle time and all time, at two moments.
fn busy(a: (u64, u64), b: (u64, u64)) -> f32 {
    let (idle, all) = (b.0.saturating_sub(a.0), b.1.saturating_sub(a.1));
    if all == 0 { 0.0 } else { 1.0 - (idle as f32 / all as f32).min(1.0) }
}

#[cfg(any(target_os = "linux", test))]
fn proc_times(stat: &str) -> Option<(u64, u64)> {
    // user nice system idle iowait irq softirq steal; what follows is part of the first two.
    let n: Vec<u64> = stat.lines().next()?.strip_prefix("cpu ")?.split_whitespace().take(8).map_while(|x| x.parse().ok()).collect();
    Some((n.get(3)? + n.get(4)?, n.iter().sum()))
}
#[cfg(any(target_os = "linux", test))]
fn proc_memory(info: &str) -> Option<(u64, u64)> {
    let get = |name: &str| info.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok());
    let all = get("MemTotal:")?;
    Some((all.saturating_sub(get("MemAvailable:")?), all))
}

#[cfg(unix)]
mod os {
    #[cfg(not(target_os = "macos"))]
    fn read<T>(path: &str, f: impl Fn(&str) -> Option<T>) -> Result<T, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        f(&text).ok_or_else(|| format!("{path}: not understood"))
    }
    #[cfg(not(target_os = "macos"))]
    pub fn times() -> Result<(u64, u64), String> {
        read("/proc/stat", super::proc_times)
    }
    #[cfg(not(target_os = "macos"))]
    pub fn memory() -> Result<(u64, u64), String> {
        read("/proc/meminfo", super::proc_memory)
    }
    /// Numbers the Mac's kernel keeps, as many as `T` holds.
    #[cfg(target_os = "macos")]
    #[allow(deprecated)] // It points to a crate for this one call.
    fn kernel<T>(what: i32) -> Result<T, String> {
        // SAFETY: only used for structs of numbers, and it is told how many fit.
        let (ok, t) = unsafe {
            let mut t: T = std::mem::zeroed();
            let mut many = (size_of::<T>() / size_of::<libc::integer_t>()) as libc::mach_msg_type_number_t;
            (libc::host_statistics64(libc::mach_host_self(), what, (&raw mut t).cast(), &mut many), t)
        };
        if ok == libc::KERN_SUCCESS { Ok(t) } else { Err(format!("the system did not say how busy it is ({ok})")) }
    }
    #[cfg(target_os = "macos")]
    pub fn times() -> Result<(u64, u64), String> {
        let t: libc::host_cpu_load_info = kernel(libc::HOST_CPU_LOAD_INFO)?;
        Ok((t.cpu_ticks[libc::CPU_STATE_IDLE as usize] as u64, t.cpu_ticks.iter().map(|n| *n as u64).sum()))
    }
    /// Used as Activity Monitor counts it, near enough: without what is only kept in case it is needed again.
    #[cfg(target_os = "macos")]
    pub fn memory() -> Result<(u64, u64), String> {
        let v: libc::vm_statistics64 = kernel(libc::HOST_VM_INFO64)?;
        // SAFETY: they only answer a question; the second is told how much it may write.
        let (page, all) = unsafe {
            let (mut all, mut len) = (0u64, size_of::<u64>());
            libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut all).cast(), &mut len, std::ptr::null_mut(), 0);
            (libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64, all / 1024)
        };
        let used = (v.active_count as u64 + v.wire_count as u64 + v.compressor_page_count as u64) * page / 1024;
        Ok((used.min(all), all))
    }
    #[allow(clippy::unnecessary_cast)] // Their size differs between systems.
    pub fn disk() -> Result<(u64, u64), String> {
        let home = std::ffi::CString::new(std::env::var("HOME").unwrap_or_else(|_| "/".into())).map_err(|e| e.to_string())?;
        // SAFETY: it only fills in the struct, for which all zeros is a value.
        let (ok, d) = unsafe {
            let mut d: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(home.as_ptr(), &mut d), d)
        };
        if ok != 0 {
            return Err(format!("disk: {}", std::io::Error::last_os_error()));
        }
        let kb = |blocks: u64| (blocks as u128 * d.f_frsize as u128 / 1024) as u64;
        Ok((kb((d.f_blocks as u64).saturating_sub(d.f_bfree as u64)), kb(d.f_blocks as u64)))
    }
}

#[cfg(windows)]
mod os {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    fn done(ok: i32) -> Result<(), String> {
        if ok == 0 { Err(std::io::Error::last_os_error().to_string()) } else { Ok(()) }
    }
    pub fn times() -> Result<(u64, u64), String> {
        const ZERO: FILETIME = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut idle, mut kernel, mut user) = (ZERO, ZERO, ZERO);
        // SAFETY: it only fills in the three.
        done(unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) })?;
        let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        // The kernel's time includes the idle time.
        Ok((n(idle), n(kernel) + n(user)))
    }
    pub fn memory() -> Result<(u64, u64), String> {
        // SAFETY: all numbers, and it is told its own size.
        let m = unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            done(GlobalMemoryStatusEx(&mut m))?;
            m
        };
        Ok((m.ullTotalPhys.saturating_sub(m.ullAvailPhys) / 1024, m.ullTotalPhys / 1024))
    }
    pub fn disk() -> Result<(u64, u64), String> {
        let home: Vec<u16> = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\".into()).encode_utf16().chain([0]).collect();
        let (mut all, mut free) = (0u64, 0u64);
        // SAFETY: the path ends in a zero, and the first number may be left out.
        done(unsafe { GetDiskFreeSpaceExW(home.as_ptr(), std::ptr::null_mut(), &mut all, &mut free) })?;
        Ok((all.saturating_sub(free) / 1024, all / 1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_linux_reports() {
        let (a, b) = ("cpu  100 0 100 700 100 0 0 0 50 0\ncpu0 1 1 1 1\n", "cpu  130 0 120 740 110 0 0 0 60 0\n");
        assert_eq!(proc_times(a), Some((800, 1000)));
        assert_eq!(busy(proc_times(a).unwrap(), proc_times(b).unwrap()), 0.5);
        assert_eq!(busy((5, 5), (5, 5)), 0.0);
        assert_eq!(proc_memory("MemTotal:       16000 kB\nMemFree:  10 kB\nMemAvailable:   12000 kB\n"), Some((4000, 16000)));
        assert_eq!((proc_times("intr 1"), proc_memory("MemTotal: 5 kB")), (None, None));
    }

    #[test]
    fn this_machine_makes_sense() {
        let l = now().unwrap();
        assert!((0.0..=1.0).contains(&l.cpu), "{l:?}");
        for (used, all) in [l.memory, l.disk] {
            assert!(used > 0 && used <= all, "{l:?}");
        }
    }
}
