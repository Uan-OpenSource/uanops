//! The processes of a server on Unix: everything in the session its shell leads.
pub use super::super::procs::boot_id;
use super::super::procs::{self, Proc};
use super::{Left, Record};
use std::process::{Child, Command};

pub fn another_boot(r: &Record) -> bool {
    !r.boot.is_empty() && r.boot != boot_id()
}

/// What is left of a server, or nothing if its pid now belongs to something else.
fn members<'a>(r: &Record, all: &'a [Proc]) -> Vec<&'a Proc> {
    if r.pid <= 1 || another_boot(r) || all.iter().any(|p| p.pid == r.pid && p.began != r.ticks) {
        return Vec::new();
    }
    // The leader may be gone while its children run on; none of them can be older than it.
    all.iter().filter(|p| p.session == r.pid && p.began >= r.ticks).collect()
}

pub type All = Vec<Proc>;
pub fn all() -> All {
    procs::all()
}
pub fn left(r: &Record, all: &All) -> Left {
    let left = members(r, all);
    Left {
        alive: !left.is_empty(),
        memory_kb: left.iter().map(|p| p.memory_kb).sum(),
        cpu_ms: left.iter().map(|p| p.cpu_ms).sum(),
    }
}

fn signal(r: &Record, sig: i32) {
    let all = procs::all();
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
    r.ticks = procs::one(r.pid).map_or(0, |p| p.began);
    Ok(child)
}

pub fn private(o: &mut std::fs::OpenOptions) {
    std::os::unix::fs::OpenOptionsExt::mode(o, 0o600);
}
pub fn private_folder(b: &mut std::fs::DirBuilder) {
    std::os::unix::fs::DirBuilderExt::mode(b, 0o700);
}
