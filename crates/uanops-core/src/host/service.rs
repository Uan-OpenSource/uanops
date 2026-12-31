//! Dev servers on this machine: start, stop, state and log. The host keeps the record of what it started, beside the
//! log, so any UanOps that connects later sees the same servers and can stop them.
use super::local::{LocalHost, command, tail};
use super::{Host, Run, Service, ServiceState, Stopped};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg_attr(unix, path = "service_unix.rs")]
#[cfg_attr(windows, path = "service_windows.rs")]
mod os;

/// What still runs of a server.
#[derive(Default)]
struct Left {
    alive: bool,
    memory_kb: u64,
    cpu_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Record {
    id: String,
    cwd: String,
    port: u16,
    /// Leader of the server's session; everything it starts stays in that session unless it asks to leave.
    pid: u32,
    /// The leader's start time, in the system's own count. Pids are reused, so a pid alone proves nothing.
    ticks: u64,
    started_ms: u64,
    /// Stop was asked for, so being gone is not a crash.
    stopped: bool,
    #[serde(default)]
    production: bool,
    /// On Windows, the name of the job object that holds its processes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    job: String,
    /// The boot it was started in. Being gone after a restart of the machine is not a crash either.
    #[serde(default)]
    boot: String,
}

/// A log past this size is cut down to its last part.
const LOG_MAX: u64 = 10 << 20;
const LOG_KEEP: u64 = 1 << 20;

/// The server writes the file itself in append mode, so it carries on at the new end.
fn trim_log(path: &std::path::Path) -> std::io::Result<()> {
    let kept = tail(path, LOG_KEEP)?;
    // Windows does not let a file opened for adding be cut.
    OpenOptions::new().write(true).open(path)?.set_len(0)?;
    let mut f = OpenOptions::new().append(true).open(path)?;
    f.write_all(format!("[UanOps removed older output to save space]\n{kept}").as_bytes())
}

fn alive(r: &Record) -> bool {
    os::left(r, &os::all()).alive
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn private_file() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.create(true);
    os::private(&mut o);
    o
}

impl LocalHost {
    fn service_file(&self, folder: &str, id: &str, ext: &str) -> Result<PathBuf, String> {
        // Ids become file names here and may come from another machine.
        if id.is_empty() || id.starts_with('.') || !id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
            return Err(format!("`{id}` cannot be used as a project id; use letters, digits, `.`, `_` and `-`"));
        }
        let dir = self.dir()?.join(folder);
        let mut new = std::fs::DirBuilder::new();
        os::private_folder(new.recursive(true));
        new.create(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(dir.join(format!("{id}.{ext}")))
    }

    /// Held for a whole start or stop, across processes: two UanOps windows must not start one project twice.
    fn service_lock(&self, id: &str) -> Result<File, String> {
        let path = self.service_file("run", id, "lock")?;
        let f = private_file().write(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        f.lock().map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(f)
    }

    fn record(&self, id: &str) -> Result<Option<Record>, String> {
        let path = self.service_file("run", id, "json")?;
        match std::fs::read_to_string(&path) {
            Ok(t) => serde_json::from_str(&t).map(Some).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    #[cfg(all(test, windows))]
    fn job(&self, id: &str) -> super::windows::Job {
        super::windows::Job::open(&self.record(id).unwrap().unwrap().job).unwrap().unwrap()
    }

    fn save_record(&self, r: &Record) -> Result<(), String> {
        let path = self.service_file("run", &r.id, "json")?;
        crate::store::write_atomic(&path, &serde_json::to_vec(r).unwrap()).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn state(&self, r: &Record, all: &os::All) -> ServiceState {
        let left = os::left(r, all);
        if !left.alive {
            // It may have ended since it was last asked for its exit code. Without one, a normal end looks like a crash.
            self.reaped(r.pid);
        }
        ServiceState {
            id: r.id.clone(),
            cwd: r.cwd.clone(),
            port: r.port,
            pid: r.pid,
            alive: left.alive,
            uptime_ms: now_ms().saturating_sub(r.started_ms),
            memory_kb: left.memory_kb,
            cpu_ms: left.cpu_ms,
            stopped: r.stopped || os::another_boot(r),
            production: r.production,
            exit: self.exit_code(r.pid),
        }
    }

    pub(super) fn start_service(&self, s: &Service) -> Result<ServiceState, String> {
        let _lock = self.service_lock(&s.id)?;
        if self.record(&s.id)?.is_some_and(|r| alive(&r)) {
            return Err("already running".into());
        }
        if !self.is_dir(&s.cwd)? {
            return Err(format!("{} is not a folder", s.cwd));
        }
        // Many dev servers quietly move to the next free port, and UanOps would then watch the wrong one.
        if self.port_open(s.port)? {
            return Err(format!("port {} is already in use by something UanOps did not start", s.port));
        }
        #[cfg(windows)]
        if s.cwd.starts_with(r"\\") {
            return Err("Windows cannot run a project from a network folder. Move it to a drive of this computer.".into());
        }
        let mut env = env_files(&s.cwd);
        env.extend(s.env.clone());
        // Said in words, rather than by whatever the shell prints. A project with a PATH of its own knows what it does.
        if !env.keys().any(|k| k.eq_ignore_ascii_case("PATH")) {
            let own = std::path::Path::new(&s.cwd).join("node_modules").join(".bin");
            for tool in s.build.iter().chain([&s.command]).filter_map(|c| c.split_whitespace().next()) {
                let known = ["npm", "npx", "node", "pnpm", "yarn", "bun"].contains(&tool);
                if known && !own.join(tool).exists() && super::local::find(tool, &super::local::login_path()).is_none() {
                    return Err(super::local::missing(tool));
                }
            }
        }
        let log = self.service_file("logs", &s.id, "log")?;
        // The run before this one is kept: it is the one to read after a crash.
        let _ = std::fs::rename(&log, log.with_extension("previous.log"));
        // Append mode, and the server writes the file itself, so output keeps arriving after UanOps closes.
        let mut out = private_file().append(true).open(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let script = match &s.build {
            // Each in brackets of its own, so that `a; b` in either cannot change what `&&` means.
            Some(b) if cfg!(windows) => format!("({b}) && ({})", s.command),
            Some(b) => format!("(\n{b}\n) && (\n{}\n)", s.command),
            None => s.command.clone(),
        };
        for c in s.build.iter().chain([&s.command]) {
            let _ = writeln!(out, "$ {c}");
        }
        let both = out.try_clone().map_err(|e| e.to_string())?;

        let mut run = Run::script(&script).cwd(&s.cwd);
        run.env = env;
        run.env.insert("PORT".into(), s.port.to_string());
        let mut cmd = command(&run, true)?;
        cmd.stdout(Stdio::from(out)).stderr(Stdio::from(both));
        let mut record = Record { id: s.id.clone(), cwd: s.cwd.clone(), port: s.port, started_ms: now_ms(), production: s.production, boot: os::boot_id(), ..Record::default() };
        let mut child = os::launch(&mut cmd, &mut record).map_err(|e| format!("could not start: {e}"))?;
        let pid = record.pid;
        if let Err(e) = self.save_record(&record) {
            // Never leave a server running that nothing could stop again.
            os::force(&record);
            let _ = child.wait();
            return Err(e);
        }
        self.adopt(child);

        // A missing tool or a bad script ends at once; say so now rather than at the next refresh.
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(30));
            self.reap(pid);
            if !alive(&record) {
                let text = self.service_log(&s.id, 4096)?;
                let mut said = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("$ "));
                // Windows says this in two lines, and the first has the name.
                let last = said.clone().find(|l| l.contains("is not recognized")).or(said.next_back()).unwrap_or("it printed nothing");
                return Err(format!("it stopped straight away: {last}"));
            }
        }
        Ok(self.state(&record, &os::all()))
    }

    /// TERM, wait, KILL what is left. Done only when no process of the server remains and its port is closed.
    pub(super) fn stop_service(&self, id: &str, grace: Duration) -> Result<Stopped, String> {
        let _lock = self.service_lock(id)?;
        let mut r = self.record(id)?.ok_or("UanOps did not start this server, so it will not stop it")?;
        if !alive(&r) {
            if self.port_open(r.port)? {
                return Err(format!("port {} is in use by something UanOps did not start", r.port));
            }
            // Whoever stops it knows that it ended, so it is no crash to tell of any more.
            if !r.stopped {
                r.stopped = true;
                self.save_record(&r)?;
            }
            return Ok(Stopped { forced: false });
        }
        // First, so that nobody looking in between takes this for a crash.
        r.stopped = true;
        self.save_record(&r)?;
        let gone = |limit: Duration| {
            let end = Instant::now() + limit;
            loop {
                self.reap(r.pid);
                if !alive(&r) {
                    return true;
                }
                if Instant::now() >= end {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        os::ask(&r);
        let asked = gone(grace);
        if !asked {
            os::force(&r);
        }
        if asked || gone(Duration::from_secs(2)) {
            // Windows can close it a moment after the last process is gone. Whoever looks in between would take it for the
            // port of something else. If it really is, that is no reason to say that the server did not stop.
            let end = Instant::now() + Duration::from_secs(3);
            while self.port_open(r.port)? && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(50));
            }
            return Ok(Stopped { forced: !asked });
        }
        Err(format!("some of its processes would not end (session {})", r.pid))
    }

    pub(super) fn list_services(&self) -> Result<Vec<ServiceState>, String> {
        let dir = self.dir()?.join("run");
        let Ok(files) = std::fs::read_dir(dir) else { return Ok(Vec::new()) };
        let all = os::all();
        let mut out = Vec::new();
        for path in files.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
            let Some(r) = path.file_stem().and_then(|s| s.to_str()).and_then(|id| self.record(id).ok().flatten()) else { continue };
            self.reap(r.pid);
            if let Ok(log) = self.service_file("logs", &r.id, "log")
                && std::fs::metadata(&log).is_ok_and(|m| m.len() > LOG_MAX)
            {
                let _lock = self.service_lock(&r.id)?;
                let _ = trim_log(&log);
            }
            out.push(self.state(&r, &all));
        }
        Ok(out)
    }

    pub(super) fn run_log(&self, l: &super::RunLog) -> Result<File, String> {
        let path = self.service_file("logs", &l.id, "log")?;
        if l.fresh {
            let _ = std::fs::remove_file(&path);
        }
        let mut f = private_file().append(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let _ = writeln!(f, "{}$ {}", if l.fresh { "" } else { "\n" }, l.title);
        Ok(f)
    }

    pub(super) fn service_log(&self, id: &str, max: u64) -> Result<String, String> {
        let path = self.service_file("logs", id, "log")?;
        match tail(&path, max) {
            Ok(t) => Ok(plain(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

/// The project's `.env`, then `.env.local`. Some bundlers fix these values before they read the files themselves, so
/// they have to be in the environment from the start (as the old HexOps does).
fn env_files(cwd: &str) -> std::collections::BTreeMap<String, String> {
    [".env", ".env.local"].iter().filter_map(|f| std::fs::read_to_string(std::path::Path::new(cwd).join(f)).ok()).flat_map(|t| parse_env(&t)).collect()
}

fn parse_env(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((k, v)) = line.strip_prefix("export ").unwrap_or(line).split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if k.is_empty() || k.contains(char::is_whitespace) || v.contains('\0') {
            continue;
        }
        let quoted = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.split_once(*q).map(|(inside, _)| inside));
        let v = quoted.unwrap_or_else(|| v.split_once(" #").map_or(v, |(v, _)| v.trim_end()));
        out.push((k.to_string(), v.to_string()));
    }
    out
}

/// Without colour codes and other terminal control sequences.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => match it.next() {
                Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while it.next().is_some_and(|c| c != '\x07' && !(c == '\x1b' && it.next_if_eq(&'\\').is_some())) {},
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(all(test, unix))]
mod tests {
    use crate::host::procs::{all as procs, parse_stat};
    use super::*;
    use crate::store::TempDir;

    fn free_port() -> u16 {
        let port = crate::store::free_port();
        assert!(crate::host::local::tests::closes(port));
        port
    }
    fn service(tmp: &TempDir, command: &str) -> Service {
        Service { id: "app".into(), command: command.into(), cwd: tmp.0.to_str().unwrap().into(), port: free_port(), env: Default::default(), build: None, production: false }
    }
    fn wait(f: impl Fn() -> bool) -> bool {
        (0..100).any(|_| f() || { std::thread::sleep(Duration::from_millis(50)); false })
    }
    fn session(pid: u32) -> usize {
        procs().iter().filter(|p| p.session == pid).count()
    }
    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_server_starts_reports_and_stops_with_all_its_children() {
        let tmp = TempDir::new();
        std::fs::write(tmp.0.join(".env.local"), "NAME=\"from file\"\n").unwrap();
        let host = LocalHost::at(&tmp.0);
        // The second child leaves the group, which a plain group signal would miss.
        let s = service(&tmp, "echo \"$PORT $NAME\"; sleep 60 & perl -e 'setpgrp(0,0); sleep 60' & python3 -m http.server $PORT --bind 127.0.0.1");
        let st = host.start(&s).unwrap();
        assert!(st.alive && !st.stopped);
        assert!(wait(|| host.port_open(s.port).unwrap()), "the server never opened its port");
        assert!(host.start(&s).unwrap_err().contains("already running"));
        let seen = host.services().unwrap();
        assert!(seen.len() == 1 && seen[0].alive && seen[0].memory_kb > 1000, "{seen:?}");
        assert!(host.log("app", 9999).unwrap().contains(&format!("{} from file", s.port)));
        assert!(!host.stop("app", SECOND).unwrap().forced);
        assert_eq!(session(st.pid), 0);
        assert!(!host.port_open(s.port).unwrap());
        let seen = host.services().unwrap();
        assert!(!seen[0].alive && seen[0].stopped);
        assert!(host.stop("app", SECOND).is_ok(), "stopping twice is fine");
    }

    #[test]
    fn a_plain_command_is_the_projects_own_tool() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let s = service(&tmp, "only-here dev");
        let bin = std::path::Path::new(&s.cwd).join("node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("only-here"), "#!/bin/sh\necho own $1; sleep 60\n").unwrap();
        std::fs::set_permissions(bin.join("only-here"), std::fs::Permissions::from_mode(0o755)).unwrap();
        host.start(&s).unwrap();
        assert!(wait(|| host.log("app", 999).unwrap().contains("own dev")));
        host.stop("app", SECOND).unwrap();
    }

    #[test]
    fn a_server_that_ignores_term_is_forced() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let st = host.start(&service(&tmp, "trap '' TERM; while :; do sleep 0.05; done")).unwrap();
        assert!(host.stop("app", Duration::from_millis(200)).unwrap().forced);
        assert_eq!(session(st.pid), 0);
    }

    #[test]
    fn stopping_waits_until_the_port_is_closed() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let s = service(&tmp, "sleep 60");
        host.start(&s).unwrap();
        // In place of a system that closes it later than the process ends.
        let late = std::net::TcpListener::bind(("127.0.0.1", s.port)).unwrap();
        let closing = std::thread::spawn(move || { std::thread::sleep(SECOND); drop(late) });
        host.stop("app", SECOND).unwrap();
        assert!(!host.port_open(s.port).unwrap(), "it was still open");
        closing.join().unwrap();
        // Something else that keeps it does not make this fail.
        host.start(&s).unwrap();
        let _other = std::net::TcpListener::bind(("127.0.0.1", s.port)).unwrap();
        assert!(!host.stop("app", SECOND).unwrap().forced);
    }

    #[test]
    fn another_uanops_finds_and_stops_the_server() {
        let tmp = TempDir::new();
        let first = LocalHost::at(&tmp.0);
        let st = first.start(&service(&tmp, "sleep 60 & sleep 60")).unwrap();
        let second = LocalHost::at(&tmp.0);
        assert!(second.services().unwrap()[0].alive);
        second.stop("app", SECOND).unwrap();
        assert_eq!(session(st.pid), 0);
    }

    #[test]
    fn a_reused_pid_is_never_signalled() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let st = host.start(&service(&tmp, "sleep 60")).unwrap();
        let real = host.record("app").unwrap().unwrap();
        let before = session(st.pid);
        host.save_record(&Record { ticks: real.ticks - 1, ..real.clone() }).unwrap();
        assert!(!host.services().unwrap()[0].alive);
        host.stop("app", SECOND).unwrap();
        assert_eq!(session(st.pid), before, "signalled a process that only shares the pid");
        host.save_record(&real).unwrap();
        host.stop("app", SECOND).unwrap();
    }

    #[test]
    fn failures_say_why() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let e = host.start(&service(&tmp, "uanops-no-such-tool")).unwrap_err();
        assert!(e.contains("not found"), "{e}");
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut s = service(&tmp, "sleep 60");
        s.port = taken.local_addr().unwrap().port();
        assert!(host.start(&s).unwrap_err().contains("already in use"));
        assert!(host.stop("never", SECOND).is_err());
        for id in ["", "../x", ".x", "a/b"] {
            s.id = id.into();
            assert!(host.start(&s).is_err(), "{id}");
        }
    }

    #[test]
    fn a_crash_is_not_a_stop() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        host.start(&service(&tmp, "sleep 2.5; exit 7")).unwrap();
        assert!(wait(|| !host.services().unwrap()[0].alive));
        let st = host.services().unwrap().remove(0);
        assert_eq!((st.stopped, st.exit), (false, Some(7)));
        // Stopping what ended already is how a person stops being told of it.
        host.stop("app", SECOND).unwrap();
        assert!(host.services().unwrap()[0].stopped);
    }

    #[test]
    fn a_production_server_builds_first() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let mut s = service(&tmp, "echo served; sleep 60");
        (s.build, s.production) = (Some("false; echo built".into()), true);
        assert!(host.start(&s).unwrap().production);
        assert!(wait(|| host.log("app", 999).unwrap().ends_with("built\nserved\n")));
        host.stop("app", SECOND).unwrap();
        s.build = Some("sleep 2.5; exit 4".into());
        host.start(&s).unwrap();
        assert!(wait(|| !host.services().unwrap()[0].alive));
        assert_eq!(host.services().unwrap()[0].exit, Some(4));
        assert!(!host.log("app", 999).unwrap().contains("\nserved"), "served without a build");
    }

    #[test]
    fn a_long_log_is_cut_while_the_server_keeps_writing() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        host.start(&service(&tmp, "yes 0123456789 | head -c 11000000; while :; do echo tick; sleep 0.05; done")).unwrap();
        let log = tmp.0.join("logs/app.log");
        let size = || std::fs::metadata(&log).unwrap().len();
        assert!(wait(|| size() >= 11_000_000));
        host.services().unwrap();
        let cut = size();
        assert!(cut < LOG_KEEP + 4096, "{cut}");
        assert!(wait(|| size() > cut), "the server stopped logging");
        let text = std::fs::read_to_string(&log).unwrap();
        // A line written just as the log is cut may land above the note.
        let above = text.split_once("[UanOps removed").expect("no note").0;
        assert!(above.replace("tick\n", "").is_empty(), "{above:?}");
        assert!(text.ends_with("tick\n") && !text.contains('\0'));
        host.stop("app", SECOND).unwrap();
    }

    #[test]
    fn a_reboot_is_not_a_crash() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let st = host.start(&service(&tmp, "sleep 60")).unwrap();
        let real = host.record("app").unwrap().unwrap();
        host.save_record(&Record { boot: "earlier".into(), ..real.clone() }).unwrap();
        let seen = host.services().unwrap().remove(0);
        assert!(!seen.alive && seen.stopped);
        host.stop("app", SECOND).unwrap();
        assert!(session(st.pid) > 0, "signalled a process from another boot");
        host.save_record(&real).unwrap();
        host.stop("app", SECOND).unwrap();
    }

    #[test]
    fn env_files_and_colours_are_read_plainly() {
        let env = parse_env("# no\nA=1 # note\nexport B='x # y'\nC=\"q\"\nD=a=b\nbad line\nE=\n");
        let env: Vec<_> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(env, [("A", "1"), ("B", "x # y"), ("C", "q"), ("D", "a=b"), ("E", "")]);
        assert_eq!(plain("\x1b[32mready\x1b[0m\r\n\x1b]0;title\x07ok\x1b]8;;u\x1b\\link"), "ready\noklink");
        assert!(parse_stat("7 (a ) b) Z 1 7 7 0", (100, 4)).is_none());
        // Its first thread has ended; the others may still hold the port.
        let ended = |threads| format!("7 (node) Z 1 7 7 0 -1 0 0 0 0 0 5 5 0 0 20 0 {threads} 0 99 0 0 0");
        assert!(parse_stat(&ended(3), (100, 4)).is_some_and(|p| p.pid == 7) && parse_stat(&ended(1), (100, 4)).is_none());
    }
}
