//! The processes of a server on Unix: everything in the session its shell leads.
use super::{Left, Record};
use std::process::{Child, Command};

pub fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into()
}

/// One line of `/proc/<pid>/stat`.
pub struct Proc {
    pub pid: u32,
    pub group: u32,
    pub session: u32,
    ticks: u64,
    cpu_ticks: u64,
    rss_pages: u64,
}

pub fn parse_stat(text: &str) -> Option<Proc> {
    // The command name is in brackets and may itself hold spaces and brackets.
    let (head, rest) = (text.split_once(' ')?.0, text.rsplit_once(')')?.1);
    let f: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    // A zombie has already ended; it only waits to be reaped. With more than one thread only its first has: the others still
    // hold its port, for a moment after a kill.
    if matches!(*f.first()?, "Z" | "X") && n(17)? <= 1 {
        return None;
    }
    Some(Proc { pid: head.parse().ok()?, group: n(2)? as u32, session: n(3)? as u32, ticks: n(19)?, cpu_ticks: n(11)? + n(12)?, rss_pages: n(21)? })
}

pub fn procs() -> Vec<Proc> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten()
        .filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit())
        .filter_map(|e| parse_stat(&std::fs::read_to_string(e.path().join("stat")).ok()?))
        .collect()
}

pub fn another_boot(r: &Record) -> bool {
    !r.boot.is_empty() && r.boot != boot_id()
}

/// What is left of a server, or nothing if its pid now belongs to something else.
fn members<'a>(r: &Record, all: &'a [Proc]) -> Vec<&'a Proc> {
    if r.pid <= 1 || another_boot(r) || all.iter().any(|p| p.pid == r.pid && p.ticks != r.ticks) {
        return Vec::new();
    }
    // The leader may be gone while its children run on; none of them can be older than it.
    all.iter().filter(|p| p.session == r.pid && p.ticks >= r.ticks).collect()
}

pub type All = Vec<Proc>;
pub fn all() -> All {
    procs()
}
pub fn left(r: &Record, all: &All) -> Left {
    let left = members(r, all);
    let sys = |what| unsafe { libc::sysconf(what) }.max(1) as u64;
    let page_kb = (sys(libc::_SC_PAGESIZE) / 1024).max(1);
    Left {
        alive: !left.is_empty(),
        memory_kb: left.iter().map(|p| p.rss_pages * page_kb).sum(),
        cpu_ms: left.iter().map(|p| p.cpu_ticks).sum::<u64>() * 1000 / sys(libc::_SC_CLK_TCK),
    }
}

fn signal(r: &Record, sig: i32) {
    let all = procs();
    let left = members(r, &all);
    unsafe {
        if left.iter().any(|p| p.group == r.pid) {
            libc::kill(-(r.pid as i32), sig);
        }
        // Children that made a group of their own are not reached by the line above.
        for p in left.iter().filter(|p| p.group != r.pid) {
            libc::kill(p.pid as i32, sig);
        }
    }
}

/// Lets it end by itself.
pub fn ask(r: &Record) {
    signal(r, libc::SIGTERM);
}
pub fn force(r: &Record) {
    signal(r, libc::SIGKILL);
}

/// Starts it, and says what it is known by later. `command` has given it a session of its own.
pub fn launch(cmd: &mut Command, r: &mut Record) -> std::io::Result<Child> {
    let child = cmd.spawn()?;
    r.pid = child.id();
    r.ticks = std::fs::read_to_string(format!("/proc/{}/stat", r.pid)).ok().and_then(|t| parse_stat(&t)).map_or(0, |p| p.ticks);
    Ok(child)
}

pub fn private(o: &mut std::fs::OpenOptions) {
    std::os::unix::fs::OpenOptionsExt::mode(o, 0o600);
}
pub fn private_folder(b: &mut std::fs::DirBuilder) {
    std::os::unix::fs::DirBuilderExt::mode(b, 0o700);
}
