//! Which processes this machine runs, on Linux and on a Mac.
#[derive(Debug)]
pub struct Proc {
    pub pid: u32,
    pub group: u32,
    pub session: u32,
    /// When it began, in a unit of the system's own. With the pid it says for certain which process is meant.
    pub began: u64,
    pub cpu_ms: u64,
    pub memory_kb: u64,
}

pub use os::{boot_id, has_in_environment, one, pids};

/// Those that can be read, so at least the person's own. One that has ended and only waits to be reaped is not among them.
pub fn all() -> Vec<Proc> {
    pids().into_iter().filter_map(one).collect()
}

/// One line of `/proc/<pid>/stat`, with `(ticks per second, kB per page)`.
#[cfg(any(target_os = "linux", test))]
pub fn parse_stat(text: &str, (hz, page_kb): (u64, u64)) -> Option<Proc> {
    // The command name is in brackets and may itself hold spaces and brackets.
    let (head, rest) = (text.split_once(' ')?.0, text.rsplit_once(')')?.1);
    let f: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    // A zombie has already ended; it only waits to be reaped. With more than one thread only its first has: the others still
    // hold its port, for a moment after a kill.
    if matches!(*f.first()?, "Z" | "X") && n(17)? <= 1 {
        return None;
    }
    Some(Proc { pid: head.parse().ok()?, group: n(2)? as u32, session: n(3)? as u32, began: n(19)?, cpu_ms: (n(11)? + n(12)?) * 1000 / hz, memory_kb: n(21)? * page_kb })
}

#[cfg(not(target_os = "macos"))]
mod os {
    use super::Proc;

    pub fn boot_id() -> String {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into()
    }
    pub fn pids() -> Vec<u32> {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()
    }
    pub fn one(pid: u32) -> Option<Proc> {
        // SAFETY: it only answers a question.
        let sys = |what| unsafe { libc::sysconf(what) }.max(1) as u64;
        super::parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?, (sys(libc::_SC_CLK_TCK), (sys(libc::_SC_PAGESIZE) / 1024).max(1)))
    }
    pub fn has_in_environment(pid: u32, entry: &str) -> bool {
        std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|e| e.split(|b| *b == 0).any(|v| v == entry.as_bytes()))
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::Proc;
    use std::ffi::{c_int, c_void};
    use std::ptr::null_mut;

    /// Changes with every start of the machine.
    pub fn boot_id() -> String {
        let mut b = [0u8; 64];
        let mut len = b.len();
        // SAFETY: it writes at most `len` bytes.
        let ok = unsafe { libc::sysctlbyname(c"kern.bootsessionuuid".as_ptr(), b.as_mut_ptr().cast(), &mut len, null_mut(), 0) };
        if ok != 0 { String::new() } else { String::from_utf8_lossy(&b[..len.min(b.len())]).trim_end_matches('\0').into() }
    }
    pub fn pids() -> Vec<u32> {
        // SAFETY: asked without a place to write, it only says how many there are.
        let many = unsafe { libc::proc_listallpids(null_mut(), 0) }.max(0) as usize;
        // More may start until the second call.
        let mut all = vec![0i32; many + 256];
        // SAFETY: it is told the size in bytes.
        let got = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), size_of_val(&all[..]) as c_int) }.max(0) as usize;
        all.into_iter().take(got).filter(|p| *p > 0).map(|p| p as u32).collect()
    }
    pub fn one(pid: u32) -> Option<Proc> {
        // SAFETY: all numbers, and it is told the size. It writes all of it or says it did not.
        let (got, i, session) = unsafe {
            let mut i: libc::proc_taskallinfo = std::mem::zeroed();
            let size = size_of::<libc::proc_taskallinfo>() as c_int;
            let got = libc::proc_pidinfo(pid as c_int, libc::PROC_PIDTASKALLINFO, 0, (&raw mut i).cast::<c_void>(), size) == size;
            (got, i, libc::getsid(pid as c_int))
        };
        if !got || session < 0 || i.pbsd.pbi_status == libc::SZOMB {
            return None;
        }
        Some(Proc {
            pid,
            group: i.pbsd.pbi_pgid,
            session: session as u32,
            began: i.pbsd.pbi_start_tvsec * 1_000_000 + i.pbsd.pbi_start_tvusec,
            cpu_ms: ms(i.ptinfo.pti_total_user + i.ptinfo.pti_total_system),
            memory_kb: i.ptinfo.pti_resident_size / 1024,
        })
    }
    /// The clock's own unit: a billionth of a second on Intel, about 42 of them on Apple's processors.
    #[allow(deprecated)] // It points to a crate for these two lines.
    fn ms(time: u64) -> u64 {
        let mut t = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: it only fills in the two.
        if unsafe { libc::mach_timebase_info(&mut t) } != 0 || t.denom == 0 {
            return 0;
        }
        (time as u128 * t.numer as u128 / t.denom as u128 / 1_000_000) as u64
    }
    /// Not for Apple's own programs, such as `/bin/sh`: the system keeps their environment to itself.
    pub fn has_in_environment(pid: u32, entry: &str) -> bool {
        environment(pid).is_some_and(|e| e.split(|b| *b == 0).any(|v| v == entry.as_bytes()))
    }
    fn environment(pid: u32) -> Option<Vec<u8>> {
        let mut what = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as c_int];
        let mut b = vec![0u8; 1 << 20];
        let mut len = b.len();
        // SAFETY: it writes at most `len` bytes.
        if unsafe { libc::sysctl(what.as_mut_ptr(), 3, b.as_mut_ptr().cast(), &mut len, null_mut(), 0) } != 0 {
            return None;
        }
        b.truncate(len);
        // How many arguments, the program, zeros, the arguments, and then the environment.
        let args = i32::from_ne_bytes(b.get(..4)?.try_into().ok()?).max(0) as usize;
        let mut at = 4 + b[4..].iter().position(|c| *c == 0)?;
        at += b[at..].iter().position(|c| *c != 0)?;
        for _ in 0..args {
            at += b[at..].iter().position(|c| *c == 0)? + 1;
        }
        Some(b.split_off(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_this_very_process() {
        let me = std::process::id();
        let here = all();
        let p = here.iter().find(|p| p.pid == me).expect("not in the list");
        assert!(p.group > 0 && p.session > 0 && p.began > 0 && p.memory_kb > 1000, "{p:?}");
        assert_eq!(one(me).unwrap().began, p.began);
        assert!(!boot_id().is_empty() && boot_id() == boot_id());
        assert!(one(u32::MAX >> 1).is_none());
        // Some work, to see the processor's time in the right unit.
        let (start, before) = (std::time::Instant::now(), one(me).unwrap().cpu_ms);
        while start.elapsed().as_millis() < 300 {
            std::hint::black_box(start);
        }
        let more = one(me).unwrap().cpu_ms - before;
        assert!((100..60_000).contains(&more), "{more} ms");
    }
}
