//! Reaching a WSL distro: which ones exist, and putting the matching agent into one.
use super::AgentHost;
use super::local::collect;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn wsl(args: &[&str]) -> Command {
    // A shell started without Windows folders on its PATH still has the file.
    const FROM_LINUX: &str = "/mnt/c/Windows/System32/wsl.exe";
    let mut cmd = Command::new(if cfg!(unix) && std::path::Path::new(FROM_LINUX).exists() { FROM_LINUX } else { "wsl.exe" });
    // wsl.exe writes its own messages as UTF-16 unless told otherwise.
    cmd.args(args).env("WSL_UTF8", "1");
    // WSLENV can hand this on, and our data folder means nothing inside the distro.
    cmd.env_remove("UANOPS_DATA_DIR");
    #[cfg(unix)]
    cmd.env("WSLENV", "WSL_UTF8");
    // Without this a console window flashes up when the desktop app connects.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd
}

/// Runs a program inside a distro. The tests give it a home folder of its own, so that they never touch the helper, the
/// servers or the settings of the person who runs them. Not in a release: there nothing can point UanOps elsewhere.
pub(super) fn exec(distro: &str, argv: &[&str]) -> Command {
    let home = cfg!(debug_assertions).then(|| std::env::var("UANOPS_WSL_HOME").ok()).flatten().filter(|h| h.starts_with('/')).map(|h| format!("HOME={h}"));
    let mut all = vec!["-d", distro, "--exec"];
    all.extend(home.iter().flat_map(|h| ["env", h.as_str()]));
    all.extend(argv);
    wsl(&all)
}

fn finish(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if let Ok(Some(s)) = child.try_wait() {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn output(mut cmd: Command, input: &'static [u8], limit: Duration) -> Result<String, String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start wsl.exe: {e}"))?;
    let (out, out_done) = collect(child.stdout.take().unwrap());
    let (err, err_done) = collect(child.stderr.take().unwrap());
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || stdin.write_all(input));
    let status = finish(&mut child, limit).ok_or_else(|| format!("WSL did not answer in {} s", limit.as_secs()))?;
    for done in [out_done, err_done] {
        let _ = done.recv_timeout(Duration::from_secs(1));
    }
    let text = |b: &std::sync::Mutex<Vec<u8>>| String::from_utf8_lossy(&b.lock().unwrap()).replace(['\r', '\0'], "").trim().to_string();
    if status.success() {
        return Ok(text(&out));
    }
    // wsl.exe reports its own failures, such as an unknown distro, on stdout.
    let why = [text(&err), text(&out)].into_iter().find(|t| !t.is_empty()).unwrap_or_else(|| format!("{status}"));
    Err(format!("WSL: {}", why.lines().next().unwrap_or_default()))
}

/// Where WSL is not set up, some versions of `wsl.exe` print advice instead of a list.
fn is_name(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| c.is_alphanumeric() || "._-".contains(c))
}

/// Distros a person would keep projects in.
pub fn distros() -> Result<Vec<String>, String> {
    let list = output(wsl(&["-l", "-q"]), b"", Duration::from_secs(15))?;
    Ok(list.lines().map(str::trim).filter(|d| is_name(d) && !d.starts_with("docker-desktop")).map(String::from).collect())
}

/// Names the agent file after its content (FNV-1a), so a new build never runs an older agent by mistake.
fn tag(agent: &[u8]) -> String {
    let h = agent.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("agent-{h:016x}")
}

/// `@NOW` and `@FORMER` are the names of the data folder: see [`script`].
const FIND: &str = r#"f="$HOME/.local/share/@NOW/agent/$1"; if [ -x "$f" ]; then echo "$f"; fi"#;
/// Written beside its final name and moved, so a broken transfer never leaves a half agent. Older agents go; one still
/// running keeps working without its file. This makes the data folder, so one from before the new name has to be moved here first.
const INSTALL: &str = r#"set -e; new="$HOME/.local/share/@NOW"; old="$HOME/.local/share/@FORMER"
if [ ! -e "$new" ] && [ -d "$old" ]; then mv "$old" "$new" || [ -e "$new" ]; fi
d="$new/agent"; mkdir -p "$d"; t="$d/.new-$$"; cat > "$t"
if [ "$(wc -c < "$t")" -ne "$2" ]; then rm -f "$t"; echo "the agent arrived incomplete" >&2; exit 1; fi
chmod 700 "$t"; mv "$t" "$d/$1"
for f in "$d"/agent-*; do if [ "$f" != "$d/$1" ]; then rm -f "$f"; fi; done
echo "$d/$1""#;

fn script(text: &str) -> String {
    text.replace("@NOW", crate::SLUG).replace("@FORMER", crate::FORMER_SLUG)
}

pub fn keep_awake(distro: &str, agent: &[u8], there: &crate::proto::Hello) {
    let Some(home) = &there.home else { return };
    let path = format!("{home}/.local/share/{}/agent/{}", crate::SLUG, tag(agent));
    #[cfg(windows)]
    super::windows::keep_own_pipes();
    // Not waited for: it outlives this program on purpose and ends by itself.
    let _ = exec(distro, &[&path, "agent", "--keep-awake"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Connects to a distro, first installing `agent` (a static Linux build of this same program) if it is not there.
/// wsl.exe itself sometimes fails on a busy computer. Nothing has been asked of the agent by then, so it is tried again.
pub fn connect(distro: &str, agent: &'static [u8]) -> Result<AgentHost, String> {
    again(3, Duration::from_secs(1), || connect_once(distro, agent)).map_err(|e| format!("could not connect to {distro}: {e}"))
}

/// Up to `tries` times, but not after one that took long: that one has had its chance.
fn again<T>(tries: u32, pause: Duration, mut f: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for _ in 1..tries {
        let begun = Instant::now();
        match f() {
            Err(_) if begun.elapsed() < Duration::from_secs(30) => std::thread::sleep(pause),
            r => return r,
        }
    }
    f()
}

fn connect_once(distro: &str, agent: &'static [u8]) -> Result<AgentHost, String> {
    let name = tag(agent);
    // The first call may have to boot the distro.
    let sh = |text, size: &str, input, secs| {
        output(exec(distro, &["sh", "-c", &script(text), "sh", &name, size]), input, Duration::from_secs(secs))
    };
    let install = || sh(INSTALL, &agent.len().to_string(), agent, 60);
    let path = sh(FIND, "", b"", 60)?;
    if path.is_empty() {
        return AgentHost::wsl(distro, &install()?);
    }
    let begun = Instant::now();
    match AgentHost::wsl(distro, &path) {
        // It is found by its name, so a damaged one looks right until it is run. One that hangs is not the file's fault.
        Err(_) if begun.elapsed() < Duration::from_secs(30) => AgentHost::wsl(distro, &install()?),
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_agent_takes_over_the_folder_of_the_former_name() {
        let home = std::env::temp_dir().join(format!("uanops-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let share = home.join(".local/share");
        std::fs::create_dir_all(share.join("hexops/agent")).unwrap();
        std::fs::write(share.join("hexops/registry.json"), "kept").unwrap();
        std::fs::write(share.join("hexops/agent/agent-old"), "old").unwrap();
        let install = |name: &str| {
            let mut child = Command::new("sh").args(["-c", &script(INSTALL), "sh", name, "3"]).env("HOME", &home).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(b"new").unwrap();
            String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap().trim().to_string()
        };
        assert_eq!(install("agent-1"), share.join("uanops/agent/agent-1").display().to_string());
        assert_eq!(std::fs::read_to_string(share.join("uanops/registry.json")).unwrap(), "kept");
        assert!(!share.join("hexops").exists() && !share.join("uanops/agent/agent-old").exists());
        // Someone else's folder by the old name is left alone once there is a new one.
        std::fs::create_dir_all(share.join("hexops")).unwrap();
        install("agent-2");
        assert!(share.join("hexops").exists() && !share.join("uanops/hexops").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_failed_connection_is_tried_again() {
        let run = |fails: u32| {
            let mut n = 0;
            let r = again(3, Duration::ZERO, || { n += 1; if n <= fails { Err(format!("no {n}")) } else { Ok(n) } });
            (r, n)
        };
        assert_eq!([run(0), run(2), run(9)], [(Ok(1), 1), (Ok(3), 3), (Err("no 3".into()), 3)]);
    }
}
