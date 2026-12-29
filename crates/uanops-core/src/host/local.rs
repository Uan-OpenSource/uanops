//! The machine this process runs on. The WSL agent serves this same type over a pipe.
use super::{Cancel, End, Host, Output, Run, Service, ServiceState, Stopped};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(10);

#[derive(Default)]
pub struct LocalHost {
    /// Servers started here, held so they can be reaped, and how the finished ones ended.
    children: Mutex<HashMap<u32, Child>>,
    exits: Mutex<HashMap<u32, i32>>,
    /// Where server records and logs go; the UanOps data folder unless set.
    dir: Option<PathBuf>,
}

impl LocalHost {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: Some(dir.into()), ..Self::default() }
    }
}

impl LocalHost {
    pub(super) fn dir(&self) -> Result<PathBuf, String> {
        self.dir.clone().map_or_else(crate::store::data_dir, Ok)
    }
    pub(super) fn adopt(&self, child: Child) {
        self.exits.lock().unwrap().remove(&child.id());
        self.children.lock().unwrap().insert(child.id(), child);
    }
    pub(super) fn reap(&self, pid: u32) {
        let mut children = self.children.lock().unwrap();
        if let Some(Ok(Some(status))) = children.get_mut(&pid).map(Child::try_wait) {
            children.remove(&pid);
            if let Some(code) = status.code() {
                self.exits.lock().unwrap().insert(pid, code);
            }
        }
    }
    /// The same for one that is ending: its last process can be gone a moment before the system has the exit code.
    pub(super) fn reaped(&self, pid: u32) {
        let end = Instant::now() + Duration::from_millis(500);
        loop {
            self.reap(pid);
            if !self.children.lock().unwrap().contains_key(&pid) || Instant::now() >= end {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    pub(super) fn exit_code(&self, pid: u32) -> Option<i32> {
        self.exits.lock().unwrap().get(&pid).copied()
    }
}

/// The last `max` bytes, starting at a line.
pub(super) fn tail(path: &std::path::Path, max: u64) -> std::io::Result<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let from = f.metadata()?.len().saturating_sub(max);
    f.seek(SeekFrom::Start(from))?;
    let mut buf = Vec::new();
    f.take(max).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    Ok(if from > 0 { text.split_once('\n').map_or("", |(_, rest)| rest).into() } else { text.into_owned() })
}

pub(super) const PATHS: char = if cfg!(windows) { ';' } else { ':' };

/// Windows writes it `Path`, and there the case does not matter.
fn is_path(key: &str) -> bool {
    if cfg!(windows) { key.eq_ignore_ascii_case("PATH") } else { key == "PATH" }
}
pub(super) fn login_path() -> String {
    login_env().iter().find(|(k, _)| is_path(k)).map(|(_, v)| v.clone()).unwrap_or_default()
}

/// A program's complete path. One given by path is only looked at.
pub(super) fn find(name: &str, path: &str) -> Option<PathBuf> {
    #[cfg(unix)]
    let there = |p: PathBuf| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(p)
    };
    // npm puts `next`, a script for Unix, beside `next.cmd`. Only the second can be run.
    #[cfg(windows)]
    let there = |p: PathBuf| {
        const RUNS: [&str; 4] = ["com", "exe", "bat", "cmd"];
        if p.extension().is_some_and(|x| RUNS.iter().any(|r| x.eq_ignore_ascii_case(r))) && p.is_file() {
            return Some(p);
        }
        RUNS.iter().map(|r| PathBuf::from(format!("{}.{r}", p.display()))).find(|p| p.is_file())
    };
    if name.contains('/') || (cfg!(windows) && name.contains('\\')) {
        return there(name.into());
    }
    std::env::split_paths(path).filter(|d| d.is_absolute()).find_map(|d| there(d.join(name)))
}

/// What to do about a program that is not there.
pub(super) fn missing(name: &str) -> String {
    let (what, site) = match name {
        "node" | "npm" | "npx" => ("Node.js", "nodejs.org"),
        "git" => ("Git", "git-scm.com"),
        "pnpm" => ("pnpm", "pnpm.io"),
        "yarn" => ("Yarn", "yarnpkg.com"),
        "bun" => ("Bun", "bun.sh"),
        "gh" => ("GitHub's gh", "cli.github.com"),
        _ if cfg!(windows) => return "it is not installed in Windows".into(),
        _ => return "it is not installed there".into(),
    };
    if cfg!(windows) {
        format!("{what} is not installed in Windows. Get it from {site}, then press Check again in UanOps, under Settings.")
    } else {
        format!("{what} is not installed where this project lives, or not on the PATH there. Get it from {site}, then press Check again in UanOps, under Settings.")
    }
}

/// Git obeys the settings of whatever folder it is in, and some of them name a program to run. A clone cannot bring its own
/// `.git/config`, but it can hold a folder that looks like a repository without one. What only looks starts no hooks either:
/// `git diff` updates the index on the way, and that has one.
fn settings(program: &str, args: &[String]) -> &'static [&'static str] {
    const ALL: [&str; 8] = ["-c", "core.fsmonitor=false", "-c", "safe.bareRepository=explicit", "-c", "log.showSignature=false", "-c", "core.hooksPath=/dev/null"];
    match args.first().map(String::as_str) {
        _ if program != "git" => &[],
        Some("diff" | "status" | "--no-optional-locks") => &ALL,
        _ => &ALL[..6],
    }
}
/// Variables programs need to find their way, none of which should hold a secret.
fn harmless(name: &str) -> bool {
    const NAMES: [&str; 44] = ["PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LANGUAGE", "TERM", "TZ", "TMPDIR", "TEMP", "TMP", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS",
        "NVM_DIR", "NVM_BIN", "FNM_DIR", "FNM_MULTISHELL_PATH", "VOLTA_HOME", "PNPM_HOME", "BUN_INSTALL", "COREPACK_HOME", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "PATHEXT", "APPDATA", "LOCALAPPDATA", "USERPROFILE", "USERNAME", "HOMEDRIVE", "HOMEPATH", "PROGRAMDATA",
        "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "NPM_CONFIG_CACHE", "NPM_CONFIG_USERCONFIG"];
    let name = name.to_ascii_uppercase();
    NAMES.contains(&name.as_str()) || name.starts_with("LC_") || name.starts_with("XDG_")
}

/// `session` puts the command in a session of its own, out of reach of the terminal UanOps was started from.
pub(super) fn command(run: &Run, session: bool) -> Result<Command, String> {
    let (program, args) = run.argv.split_first().ok_or("empty argv")?;
    let mut path = run.env.iter().find(|(k, _)| is_path(k)).map_or_else(login_path, |(_, v)| v.clone());
    #[cfg(unix)]
    let mut cmd = if run.shell {
        let mut c = Command::new("sh");
        c.args(["-c", program]);
        c
    } else {
        let mut c = Command::new(program);
        c.args(settings(program, args)).args(args);
        c
    };
    #[cfg(windows)]
    let mut cmd = if run.shell {
        // As npm does. The shell reads the line itself, so it gets it as it is.
        let mut c = Command::new(std::env::var_os("ComSpec").unwrap_or("cmd.exe".into()));
        std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/d /s /c \"{program}\""));
        c
    } else {
        let mut c = Command::new(find(program, &path).ok_or_else(|| format!("could not start {program}: {}", missing(program)))?);
        c.args(settings(program, args)).args(args);
        c
    };
    if let (true, Some(cwd)) = (run.shell, &run.cwd) {
        // As npm and pnpm do for scripts.
        path = format!("{}{PATHS}{path}", std::path::Path::new(cwd).join("node_modules").join(".bin").display());
    }
    cmd.stdin(Stdio::null()).env_clear().envs(login_env().iter().filter(|(k, _)| !run.bare || harmless(k)).map(|(k, v)| (k, v))).envs(&run.env).env("PATH", path);
    // Otherwise it would obey the settings of whatever folder UanOps was started from, such as a project's `.npmrc`.
    if let Some(cwd) = run.cwd.as_ref().map(PathBuf::from).or_else(|| std::env::home_dir().filter(|h| h.is_dir())) {
        cmd.current_dir(cwd);
    }
    // Its own group, so a timeout or Stop reaches the whole tree and not just a wrapper such as pnpm.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if session {
            unsafe {
                cmd.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
            }
        } else {
            cmd.process_group(0);
        }
    }
    #[cfg(windows)]
    let _ = session;
    Ok(cmd)
}

/// Collects a pipe on its own thread. The bytes are shared so they survive a grandchild that keeps the pipe open.
pub(super) fn collect(pipe: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    collect_into(pipe, None)
}
fn collect_into(mut pipe: impl Read + Send + 'static, mut copy: Option<std::fs::File>) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let (done, wait) = channel();
    let into = buf.clone();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 16 * 1024];
        while let Ok(n) = pipe.read(&mut chunk) {
            if n == 0 {
                break;
            }
            into.lock().unwrap().extend_from_slice(&chunk[..n]);
            if let Some(f) = &mut copy {
                let _ = f.write_all(&chunk[..n]);
            }
        }
        let _ = done.send(());
    });
    (buf, wait)
}

impl Host for LocalHost {
    fn run(&self, run: &Run, cancel: &Cancel) -> Result<Output, String> {
        let log = run.log.as_ref().map(|l| self.run_log(l)).transpose()?;
        if run.argv.is_empty() && log.is_some() {
            return Ok(Output { end: End::Exited, code: Some(0), stdout: String::new(), stderr: String::new() });
        }
        let copy = || log.as_ref().and_then(|f| f.try_clone().ok());
        let mut cmd = command(run, false)?;
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        let spawned = cmd.spawn();
        #[cfg(windows)]
        let job = super::windows::Job::create(None).map_err(|e| format!("could not start {}: {e}", run.argv[0]))?;
        #[cfg(windows)]
        job.with_us(true);
        #[cfg(windows)]
        let spawned = super::windows::spawn(&mut cmd, &job, 0);
        let mut child = spawned.map_err(|e| {
            // A folder that is gone gives the same error as a program that is.
            let gone = e.kind() == std::io::ErrorKind::NotFound && run.cwd.as_ref().is_none_or(|d| std::path::Path::new(d).is_dir());
            format!("could not start {}: {}", run.argv[0], if gone { missing(&run.argv[0]) } else { e.to_string() })
        })?;
        let (out, out_done) = collect_into(child.stdout.take().unwrap(), copy());
        let (err, err_done) = collect_into(child.stderr.take().unwrap(), copy());
        let deadline = Instant::now() + Duration::from_millis(run.timeout_ms);
        let (end, code) = loop {
            if let Some(status) = child.try_wait().map_err(|e| format!("wait: {e}"))? {
                // What it left running on purpose, such as a build daemon, goes on.
                #[cfg(windows)]
                job.with_us(false);
                break (End::Exited, status.code());
            }
            let end = if cancel.is_set() {
                End::Cancelled
            } else if Instant::now() >= deadline {
                End::TimedOut
            } else {
                std::thread::sleep(TICK);
                continue;
            };
            #[cfg(unix)]
            stop_tree(&mut child);
            #[cfg(windows)]
            {
                job.kill();
                let _ = child.wait();
            }
            break (end, None);
        };
        // A background grandchild can hold the pipes open after the command exits; do not wait on it for long.
        for done in [out_done, err_done] {
            let _ = done.recv_timeout(Duration::from_secs(1));
        }
        let text = |b: &Mutex<Vec<u8>>| String::from_utf8_lossy(&b.lock().unwrap()).into_owned();
        Ok(Output { end, code, stdout: text(&out), stderr: text(&err) })
    }

    fn read_file(&self, path: &str) -> Result<String, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        if meta.len() > 16 << 20 {
            return Err(format!("{path}: larger than 16 MiB"));
        }
        std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
    }

    fn is_dir(&self, path: &str) -> Result<bool, String> {
        Ok(std::path::Path::new(path).is_dir())
    }

    fn port_open(&self, port: u16) -> Result<bool, String> {
        // Some dev servers bind only ::1, others only 127.0.0.1.
        let addrs = [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))];
        // A connection to a free port in the outgoing range can meet itself; that is not a server.
        let server = |s: TcpStream| s.local_addr().ok() != s.peer_addr().ok();
        let open = |a: &SocketAddr| TcpStream::connect_timeout(a, Duration::from_millis(300)).is_ok_and(server);
        // Windows does not say that a port is free, it lets the time run out. So both at once.
        Ok(std::thread::scope(|s| {
            let other = s.spawn(|| open(&addrs[1]));
            open(&addrs[0]) | other.join().unwrap_or(false)
        }))
    }

    fn files(&self, what: &super::files::Files) -> Result<serde_json::Value, String> {
        self.do_files(what)
    }
    fn pack(&self, what: &super::pack::Pack, cancel: &Cancel) -> Result<serde_json::Value, String> {
        super::pack::pack(what, cancel)
    }
    fn windows(&self) -> bool {
        cfg!(windows)
    }

    fn start(&self, s: &Service) -> Result<ServiceState, String> {
        self.start_service(s)
    }
    fn stop(&self, id: &str, grace: Duration) -> Result<Stopped, String> {
        self.stop_service(id, grace)
    }
    fn services(&self) -> Result<Vec<ServiceState>, String> {
        self.list_services()
    }
    fn log(&self, id: &str, max: u64) -> Result<String, String> {
        self.service_log(id, max)
    }
}

#[cfg(unix)]
fn signal(pgid: u32, sig: i32) {
    unsafe { libc::kill(-(pgid as i32), sig) };
}
#[cfg(unix)]
fn stop_tree(child: &mut Child) {
    signal(child.id(), libc::SIGTERM);
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(TICK);
    }
    signal(child.id(), libc::SIGKILL);
    let _ = child.wait();
}

/// `wsl.exe --exec` and desktop launchers skip the login shell, so PATH lacks nvm, volta and pnpm. The environment a
/// login shell would give is captured once and used for everything this host runs.
pub(super) fn login_env() -> &'static [(String, String)] {
    // Held while it is read, so that everyone waits for the one answer.
    let mut have = ENV.lock().unwrap_or_else(|e| e.into_inner());
    have.get_or_insert_with(|| Box::leak(read_env().into_boxed_slice()))
}
static ENV: std::sync::Mutex<Option<&'static [(String, String)]>> = std::sync::Mutex::new(None);

/// For what was installed since. The old one is never freed, because commands may be using it; it is small, and a person asks.
pub(super) fn read_env_again() {
    let new = read_env();
    let mut have = ENV.lock().unwrap_or_else(|e| e.into_inner());
    if have.is_none_or(|old| *old != *new) {
        *have = Some(Box::leak(new.into_boxed_slice()));
    }
}

fn read_env() -> Vec<(String, String)> {
    // nvm and friends usually hook in through interactive rc files (`.bashrc` returns early otherwise),
    // so try login+interactive first, then plain login.
    #[cfg(unix)]
    {
        let shell = std::env::var("SHELL").ok().or_else(passwd_shell).unwrap_or_else(|| "/bin/sh".into());
        if let Some(env) = ["-lic", "-lc"].iter().find_map(|flags| capture_env(&shell, flags)) {
            return env;
        }
    }
    #[allow(unused_mut)]
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    // What an installer changed reaches only programs that are started afterwards, so it is asked for.
    #[cfg(windows)]
    add_new(&mut env, super::windows::fresh_env());
    env
}

/// What is there already stays as it is: whoever started UanOps may have set it on purpose. PATH gets the folders it lacks.
#[cfg(any(windows, test))]
fn add_new(env: &mut Vec<(String, String)>, fresh: Vec<(String, String)>) {
    for (k, v) in fresh {
        match env.iter_mut().find(|(x, _)| x.eq_ignore_ascii_case(&k)) {
            None => env.push((k, v)),
            Some((_, path)) if k.eq_ignore_ascii_case("PATH") => {
                for folder in v.split(';').filter(|f| !f.is_empty()) {
                    if !path.split(';').any(|have| have.trim_end_matches('\\').eq_ignore_ascii_case(folder.trim_end_matches('\\'))) {
                        path.push_str(&format!(";{folder}"));
                    }
                }
            }
            Some(_) => {}
        }
    }
}

/// The account's login shell; `SHELL` may be unset under `wsl.exe --exec` or a service.
#[cfg(unix)]
fn passwd_shell() -> Option<String> {
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_shell.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr((*pw).pw_shell).to_str().ok().map(String::from)
    }
}

#[cfg(unix)]
fn capture_env(shell: &str, flags: &str) -> Option<Vec<(String, String)>> {
    use std::os::unix::process::CommandExt;
    // The marker skips anything the rc files print.
    const MARKER: &[u8] = b"\n__UANOPS_ENV__\n";
    let mut cmd = Command::new(shell);
    cmd.args([flags, "printf '\\n__UANOPS_ENV__\\n'; env -0"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // A new session: an interactive shell would otherwise take over the terminal the CLI was started from.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().ok()?;
    let (buf, done) = collect(child.stdout.take()?);
    let end = Instant::now() + Duration::from_secs(8);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(TICK),
            _ => {
                stop_tree(&mut child);
                break false;
            }
        }
    };
    let _ = done.recv_timeout(Duration::from_secs(1));
    let buf = buf.lock().unwrap();
    let at = buf.windows(MARKER.len()).position(|w| w == MARKER)? + MARKER.len();
    let env: Vec<(String, String)> = buf[at..]
        .split(|b| *b == 0)
        .filter_map(|kv| String::from_utf8_lossy(kv).split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .filter(|(k, _)| !k.is_empty() && k != "_")
        .collect();
    (ok && env.iter().any(|(k, _)| k == "PATH")).then_some(env)
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_says_what_a_new_program_would_get() {
        let env = super::super::windows::fresh_env();
        let of = |k: &str| env.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.to_lowercase()).unwrap();
        assert!(of("PATH").contains(r"\system32") && !of("PATH").contains('%'), "{}", of("PATH"));
        assert!(!of("USERPROFILE").is_empty());
    }

    #[test]
    fn a_fresh_environment_only_adds() {
        let e = |all: &[(&str, &str)]| all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let mut env = e(&[("Path", r"C:\Windows;C:\Own\"), ("PORT", "1")]);
        add_new(&mut env, e(&[("PATH", r"C:\windows\;C:\Program Files\nodejs;C:\own"), ("PORT", "2"), ("NVM_HOME", r"C:\nvm")]));
        assert_eq!(env, e(&[("Path", r"C:\Windows;C:\Own\;C:\Program Files\nodejs"), ("PORT", "1"), ("NVM_HOME", r"C:\nvm")]));
    }

    fn group_alive(pgid: u32) -> bool {
        unsafe { libc::kill(-(pgid as i32), 0) == 0 }
    }

    #[test]
    fn a_bare_one_does_not_see_other_variables() {
        assert!(harmless("Path") && harmless("lc_all") && !harmless("GITHUB_TOKEN") && !harmless("NPM_TOKEN"));
        let run = Run { bare: true, ..sh("env").env("MINE", "1") };
        let out = LocalHost::new().run(&run, &Cancel::default()).unwrap().stdout;
        assert!(out.lines().any(|l| l == "MINE=1") && out.lines().any(|l| l.starts_with("PATH=")));
        assert!(out.lines().filter_map(|l| l.split_once('=')).all(|(k, _)| harmless(k) || ["MINE", "PWD", "OLDPWD", "SHLVL", "_"].contains(&k)), "{out}");
    }

    #[test]
    fn git_does_not_run_what_a_folder_names() {
        let dir = std::env::temp_dir().join(format!("uanops-bare-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("objects")).unwrap();
        std::fs::create_dir_all(dir.join("refs")).unwrap();
        std::fs::write(dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(dir.join("config"), format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n\tfsmonitor = \"touch {}/ran; false\"\n", dir.display())).unwrap();
        let out = LocalHost::new().run(&Run::new(["git", "status", "--porcelain"]).cwd(dir.display().to_string()), &Cancel::default()).unwrap();
        let ran = dir.join("ran").exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!ran && !out.ok(), "{out:?}");
    }

    #[test]
    fn looking_at_a_repository_starts_none_of_its_hooks() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("uanops-hooks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&dir).output().unwrap().status.success(), "{args:?}");
        plain(&["init", "-q"]);
        std::fs::write(dir.join("a"), "one").unwrap();
        plain(&["add", "a"]);
        plain(&["-c", "user.name=Me", "-c", "user.email=me@example.com", "commit", "-qm", "one"]);
        let hook = dir.join(".git/hooks/post-index-change");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}/ran'\n", dir.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Git updates its index when a file only looks changed.
        let touch = |secs| std::fs::File::options().write(true).open(dir.join("a")).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
        touch(1_000_000_000);
        for args in [&["git", "status", "--porcelain"][..], &["git", "diff", "--name-only", "HEAD"]] {
            assert!(LocalHost::new().run(&Run::new(args.iter().copied()).cwd(dir.display().to_string()), &Cancel::default()).unwrap().ok());
        }
        let ran = dir.join("ran").exists();
        touch(1_100_000_000);
        plain(&["status"]);
        let would = dir.join("ran").exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!ran && would, "ran: {ran}, the test works: {would}");
    }

    fn sh(script: &str) -> Run {
        Run::new(["sh", "-c", script])
    }

    #[test]
    fn without_a_folder_it_runs_in_the_persons_own() {
        let out = LocalHost::new().run(&sh("pwd -P"), &Cancel::default()).unwrap();
        assert_eq!(std::fs::canonicalize(out.stdout.trim()).unwrap(), std::fs::canonicalize(std::env::home_dir().unwrap()).unwrap());
    }

    #[test]
    fn reports_exit_code_and_both_streams() {
        let out = LocalHost::new().run(&sh("echo out; echo err >&2; exit 3"), &Cancel::default()).unwrap();
        assert_eq!((out.end, out.code), (End::Exited, Some(3)));
        assert_eq!((out.stdout.as_str(), out.stderr.as_str()), ("out\n", "err\n"));
        assert!(!out.ok());
    }

    #[test]
    fn missing_program_is_an_error() {
        let e = LocalHost::new().run(&Run::new(["uanops-no-such-tool"]), &Cancel::default()).unwrap_err();
        assert!(e.contains("uanops-no-such-tool") && e.contains("not installed"), "{e}");
    }

    #[test]
    fn timeout_kills_the_tree_and_keeps_output() {
        let start = Instant::now();
        let run = sh("trap '' TERM; echo $$; sleep 30 & sleep 30").timeout(Duration::from_millis(300));
        let out = LocalHost::new().run(&run, &Cancel::default()).unwrap();
        assert_eq!(out.end, End::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
        let pgid: u32 = out.stdout.trim().parse().unwrap();
        let end = Instant::now() + Duration::from_secs(2);
        while group_alive(pgid) && Instant::now() < end {
            std::thread::sleep(TICK);
        }
        assert!(!group_alive(pgid), "a process outlived the timeout");
    }

    #[test]
    fn a_background_child_holding_the_pipe_does_not_hang_the_run() {
        let start = Instant::now();
        let out = LocalHost::new().run(&sh("echo done; sleep 15 &"), &Cancel::default()).unwrap();
        assert_eq!(out.stdout, "done\n");
        assert!(start.elapsed() < Duration::from_secs(12));
    }

    #[test]
    fn large_output_is_not_truncated_or_deadlocked() {
        let out = LocalHost::new().run(&sh("head -c 3000000 /dev/zero | tr '\\0' x"), &Cancel::default()).unwrap();
        assert_eq!(out.stdout.len(), 3_000_000);
    }

    /// A process that another test is just starting holds a copy of every open socket until its program is loaded.
    pub(in crate::host) fn closes(port: u16) -> bool {
        (0..100).any(|_| !LocalHost::new().port_open(port).unwrap() || { std::thread::sleep(TICK); false })
    }

    #[test]
    fn sees_servers_on_either_loopback() {
        let host = LocalHost::new();
        for addr in ["127.0.0.1:0", "[::1]:0"] {
            let Ok(l) = std::net::TcpListener::bind(addr) else { continue };
            let port = l.local_addr().unwrap().port();
            assert!(host.port_open(port).unwrap(), "{addr}");
            drop(l);
            assert!(closes(port), "{addr}");
        }
    }
}
