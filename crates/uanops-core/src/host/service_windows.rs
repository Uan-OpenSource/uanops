//! The processes of a server on Windows: everything in its job object.
use super::{Left, Record};
use crate::host::windows::{self, Job};
use std::process::{Child, Command};

pub fn boot_id() -> String {
    windows::session()
}
pub fn another_boot(r: &Record) -> bool {
    !r.boot.is_empty() && r.boot != boot_id()
}

/// Nothing has to be read beforehand here.
pub struct All;
pub fn all() -> All {
    All
}

pub fn left(r: &Record, _: &All) -> Left {
    if r.job.is_empty() {
        return Left::default();
    }
    match Job::open(&r.job) {
        Ok(None) => Left::default(),
        Ok(Some(job)) => {
            let (running, cpu_ms) = job.activity();
            if running == 0 { Left::default() } else { Left { alive: true, memory_kb: job.memory_kb(), cpu_ms } }
        }
        // It is there, but was started by a UanOps with more rights.
        Err(_) => Left { alive: true, ..Left::default() },
    }
}

/// Lets it end by itself, as Ctrl+C in its window would.
pub fn ask(r: &Record) {
    if let Ok(Some(job)) = Job::open(&r.job) {
        windows::ask_to_end(&job.pids());
    }
}
pub fn force(r: &Record) {
    if let Ok(Some(job)) = Job::open(&r.job) {
        job.kill();
    }
}

/// Starts it, and says what it is known by later.
pub fn launch(cmd: &mut Command, r: &mut Record) -> std::io::Result<Child> {
    // New for every start: another program may still hold the last one open.
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    r.job = format!("Local\\{}-{}-{}-{n}-{}", crate::NAME, r.id, std::process::id(), r.started_ms);
    let job = Job::create(Some(&r.job))?;
    let child = windows::spawn_server(cmd, &job)?;
    r.pid = child.id();
    r.ticks = windows::started(&child);
    Ok(child)
}

// The data folder is in the person's own profile, which others cannot open.
pub fn private(_: &mut std::fs::OpenOptions) {}
pub fn private_folder(_: &mut std::fs::DirBuilder) {}

/// Run them with `cargo xwin test -p uanops-core --lib --no-run --target x86_64-pc-windows-msvc`, then start the exe.
#[cfg(test)]
mod tests {
    use crate::host::{Cancel, End, Host, LocalHost, Run, Service};
    use crate::store::TempDir;
    use std::time::{Duration, Instant};

    fn service(tmp: &TempDir, command: &str) -> Service {
        let port = crate::store::free_port();
        Service { id: "app".into(), command: command.into(), cwd: tmp.0.to_str().unwrap().into(), port, env: Default::default(), build: None, production: false }
    }
    fn wait(f: impl Fn() -> bool) -> bool {
        (0..100).any(|_| f() || { std::thread::sleep(Duration::from_millis(50)); false })
    }

    #[test]
    fn a_server_stops_with_its_children_and_another_uanops_can_do_it() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let s = service(&tmp, "echo port %PORT% & start /b ping -n 60 127.0.0.1 & ping -n 60 127.0.0.1");
        let st = host.start(&s).unwrap();
        assert!(st.alive);
        assert!(host.start(&s).unwrap_err().contains("already running"));
        assert!(wait(|| host.log("app", 9999).unwrap().contains(&format!("port {}", s.port))));
        let job = host.job("app");
        assert!(wait(|| job.activity().0 >= 3), "{:?}", job.activity());
        drop((job, host));
        let other = LocalHost::at(&tmp.0);
        let seen = other.services().unwrap();
        assert!(seen[0].alive && seen[0].memory_kb > 1000, "{seen:?}");
        // The test program has no `agent --interrupt`, so it always comes to this.
        assert!(other.stop("app", Duration::from_millis(100)).unwrap().forced);
        let seen = other.services().unwrap();
        assert!(!seen[0].alive && seen[0].stopped);
    }

    #[test]
    fn a_crash_and_a_missing_tool_are_told() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        host.start(&service(&tmp, "ping -n 3 127.0.0.1 >nul & exit 7")).unwrap();
        assert!(wait(|| !host.services().unwrap()[0].alive));
        let st = host.services().unwrap().remove(0);
        assert_eq!((st.stopped, st.exit), (false, Some(7)));
        let e = host.start(&service(&tmp, "uanops-no-such-tool")).unwrap_err();
        assert!(e.contains("uanops-no-such-tool"), "{e}");
    }

    #[test]
    fn a_timeout_ends_what_the_command_started() {
        let t = Instant::now();
        let out = LocalHost::new().run(&Run::script("echo begun & ping -n 30 127.0.0.1 >nul").timeout(Duration::from_millis(700)), &Cancel::default()).unwrap();
        assert_eq!((out.end, out.stdout.trim()), (End::TimedOut, "begun"));
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_scripts_own_tool_is_the_cmd_file() {
        let tmp = TempDir::new();
        let bin = tmp.0.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("only-here"), "#!/bin/sh\n").unwrap();
        std::fs::write(bin.join("only-here.cmd"), "@echo own %*\r\n").unwrap();
        let (host, cwd) = (LocalHost::new(), tmp.0.to_str().unwrap());
        assert_eq!(host.run(&Run::script("only-here a").cwd(cwd), &Cancel::default()).unwrap().stdout.trim(), "own a");
        let direct = format!("{cwd}/node_modules/.bin/only-here");
        assert_eq!(host.run(&Run::new([&direct, "a b&c"]), &Cancel::default()).unwrap().stdout.trim(), "own \"a b&c\"");
        assert!(host.run(&Run::new(["npm-that-is-not-there"]), &Cancel::default()).unwrap_err().contains("not installed in Windows"));
    }
}
