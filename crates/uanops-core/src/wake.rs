//! Has the system's own scheduler start UanOps for a moment every hour. What is due is decided in [`crate::schedule`], so
//! the entry in the system never has to change, and a missed hour is made up for by the next one.
use crate::settings::{self, Change, Settings};
use crate::store::{JsonStore, Store, other_dir};
#[cfg(any(not(target_os = "macos"), test))]
use crate::NAME;
use crate::SLUG;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Its own name for another data folder, so that two never take each other's place.
fn suffix(dir: Option<&Path>) -> String {
    let hash = |d: &Path| d.to_string_lossy().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    dir.map_or(String::new(), |d| format!("-{:08x}", hash(d)))
}

fn run(program: &str, args: &[&str]) -> Result<Output, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(NO_WINDOW);
    }
    cmd.output().map_err(|e| format!("{program}: {e}"))
}
fn must(program: &str, args: &[&str]) -> Result<(), String> {
    let out = run(program, args)?;
    if out.status.success() {
        return Ok(());
    }
    let text = [out.stderr, out.stdout].map(|t| String::from_utf8_lossy(&t).trim().to_string()).into_iter().find(|t| !t.is_empty());
    Err(format!("{program}: {}", text.unwrap_or("failed".into())))
}

/// `dir` is the data folder when it is not the usual one.
fn arguments(dir: Option<&Path>) -> Vec<String> {
    let mut all = vec!["schedule".to_string(), "tick".into()];
    all.extend(dir.iter().flat_map(|d| ["--data".to_string(), d.display().to_string()]));
    all
}

#[cfg(windows)]
mod os {
    use super::*;

    fn task(name: &str, dir: Option<&Path>) -> String {
        format!("{name} schedule{}", suffix(dir))
    }
    fn there(task: &str) -> bool {
        run("schtasks.exe", &["/Query", "/TN", task]).is_ok_and(|o| o.status.success())
    }
    pub fn is_on(dir: Option<&Path>) -> bool {
        there(&task(NAME, dir))
    }
    fn remove(task: &str) -> Result<(), String> {
        if there(task) { must("schtasks.exe", &["/Delete", "/F", "/TN", task]) } else { Ok(()) }
    }
    pub fn off(dir: Option<&Path>) -> Result<(), String> {
        remove(&task(NAME, dir))?;
        drop_former(dir)
    }
    /// The entry of a version from before the new name.
    pub fn drop_former(dir: Option<&Path>) -> Result<(), String> {
        remove(&task(crate::FORMER_NAME, dir))
    }
    pub fn on(exe: &Path, dir: Option<&Path>) -> Result<(), String> {
        let file = std::env::temp_dir().join(format!("{SLUG}-task-{}.xml", std::process::id()));
        let text: Vec<u8> = std::iter::once(0xfeff).chain(xml(exe, dir).encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        let r = must("schtasks.exe", &["/Create", "/F", "/TN", &task(NAME, dir), "/XML", &file.to_string_lossy()]);
        let _ = std::fs::remove_file(&file);
        r
    }
    pub fn offset_ms() -> i64 {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        // SAFETY: it only fills in the struct, for which all zeros is a value.
        let (kind, z) = unsafe {
            let mut z: TIME_ZONE_INFORMATION = std::mem::zeroed();
            (GetTimeZoneInformation(&mut z), z)
        };
        let more = match kind { 1 => z.StandardBias, 2 => z.DaylightBias, _ => 0 };
        -((z.Bias + more) as i64) * 60_000
    }
}

/// What launchd reads. It makes up for an hour the Mac slept through.
#[cfg(any(target_os = "macos", test))]
fn agent(label: &str, exe: &Path, dir: Option<&Path>) -> String {
    let plain = |a: &str| a.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let line: String = std::iter::once(exe.display().to_string()).chain(arguments(dir)).map(|a| format!("    <string>{}</string>\n", plain(&a))).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{label}</string>\n  <key>ProgramArguments</key>\n  <array>\n{line}  </array>\n  <key>StartCalendarInterval</key><dict><key>Minute</key><integer>7</integer></dict>\n  <key>LowPriorityIO</key><true/>\n  <key>Nice</key><integer>10</integer>\n</dict>\n</plist>\n")
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;

    fn label(dir: Option<&Path>) -> String {
        format!("com.uansoftware.{SLUG}.schedule{}", suffix(dir))
    }
    fn file(label: &str) -> Result<PathBuf, String> {
        let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).ok_or("HOME is not set")?;
        Ok(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{label}.plist")))
    }
    /// The person's own part of launchd, there while they are logged in at the screen.
    fn domain() -> String {
        // SAFETY: it only answers a question.
        format!("gui/{}", unsafe { libc::getuid() })
    }
    fn there(label: &str) -> bool {
        run("launchctl", &["print", &format!("{}/{label}", domain())]).is_ok_and(|o| o.status.success())
    }
    pub fn is_on(dir: Option<&Path>) -> bool {
        there(&label(dir))
    }
    pub fn off(dir: Option<&Path>) -> Result<(), String> {
        let (label, file) = (label(dir), file(&label(dir))?);
        // First the file: a stop that fails must not bring it back at the next login.
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", file.display())),
            _ => {}
        }
        if there(&label) { must("launchctl", &["bootout", &format!("{}/{label}", domain())]) } else { Ok(()) }
    }
    /// There was no version for a Mac under the former name.
    pub fn drop_former(_: Option<&Path>) -> Result<(), String> {
        Ok(())
    }
    pub fn on(exe: &Path, dir: Option<&Path>) -> Result<(), String> {
        let (label, file) = (label(dir), file(&label(dir))?);
        let folder = file.parent().unwrap_or(Path::new("/"));
        std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&file, agent(&label, exe, dir))).map_err(|e| format!("{}: {e}", file.display()))?;
        if there(&label) {
            must("launchctl", &["bootout", &format!("{}/{label}", domain())])?;
        }
        must("launchctl", &["bootstrap", &domain(), &file.to_string_lossy()])
    }
    pub fn offset_ms() -> i64 {
        local_offset_ms()
    }
}

#[cfg(unix)]
fn local_offset_ms() -> i64 {
    let now = (crate::packages::now_ms() / 1000) as libc::time_t;
    // SAFETY: it only fills in the struct, for which all zeros is a value.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut t);
        t
    };
    t.tm_gmtoff as i64 * 1000
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use super::*;

    fn unit(name: &str, dir: Option<&Path>) -> String {
        format!("{name}-schedule{}", suffix(dir))
    }
    fn folder() -> Result<PathBuf, String> {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config"))).map(|d| d.join("systemd/user")).ok_or("HOME is not set".into())
    }
    pub fn is_on(dir: Option<&Path>) -> bool {
        run("systemctl", &["--user", "is-enabled", &format!("{}.timer", unit(SLUG, dir))]).is_ok_and(|o| o.status.success())
    }
    pub fn off(dir: Option<&Path>) -> Result<(), String> {
        remove(&unit(SLUG, dir))?;
        drop_former(dir)
    }
    /// The entry of a version from before the new name.
    pub fn drop_former(dir: Option<&Path>) -> Result<(), String> {
        remove(&unit(crate::FORMER_SLUG, dir))
    }
    fn remove(name: &str) -> Result<(), String> {
        let folder = folder()?;
        let files = ["timer", "service"].map(|x| folder.join(format!("{name}.{x}")));
        if !files.iter().any(|f| f.exists()) {
            return Ok(());
        }
        // Only the timer: stopping the service could cut an update short.
        must("systemctl", &["--user", "disable", "--now", &format!("{name}.timer")])?;
        for f in files {
            match std::fs::remove_file(&f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", f.display())),
                _ => {}
            }
        }
        must("systemctl", &["--user", "daemon-reload"])
    }
    pub fn on(exe: &Path, dir: Option<&Path>) -> Result<(), String> {
        let (name, folder) = (unit(SLUG, dir), folder()?);
        if let Err(e) = must("systemctl", &["--user", "show-environment"]) {
            let line: Vec<String> = std::iter::once(exe.display().to_string()).chain(arguments(dir)).map(|a| format!("'{}'", a.replace('\'', r"'\''"))).collect();
            return Err(format!("this needs systemd, which did not answer ({e}). With cron, add this line to your crontab instead:\n7 * * * * {}", line.join(" ").replace('%', r"\%")));
        }
        let (service, timer) = units(exe, dir);
        std::fs::create_dir_all(&folder)
            .and_then(|_| std::fs::write(folder.join(format!("{name}.service")), service))
            .and_then(|_| std::fs::write(folder.join(format!("{name}.timer")), timer))
            .map_err(|e| format!("{}: {e}", folder.display()))?;
        must("systemctl", &["--user", "daemon-reload"])?;
        must("systemctl", &["--user", "enable", "--now", &format!("{name}.timer")])
    }
    pub fn offset_ms() -> i64 {
        local_offset_ms()
    }
}
pub use os::{is_on, offset_ms};

const EXE: &str = "schedule";

/// Turns the hourly call on or off, and the setting with it.
pub fn set(store: &JsonStore, on: bool) -> Result<Settings, String> {
    let dir = other_dir();
    if on {
        enter(store)?;
    } else {
        os::off(dir.as_deref())?;
    }
    settings::change(store, &Change::Background(on))
}
fn enter(store: &JsonStore) -> Result<(), String> {
    let exe = crate::program()?;
    os::on(&exe, other_dir().as_deref())?;
    os::drop_former(other_dir().as_deref())?;
    store.save_window(EXE, &exe)
}
/// For when this program is about to be deleted: takes the entry out of the system if it starts this very program. The
/// setting stays, so that a later installation enters it again.
pub fn leave(store: &JsonStore) -> Result<(), String> {
    let mine = crate::program()?;
    if store.load_window::<PathBuf>(EXE).is_some_and(|e| e == mine) { os::off(other_dir().as_deref()) } else { Ok(()) }
}
/// Enters it again when the program it starts was moved, or the entry is gone.
pub fn mend(store: &JsonStore) -> Result<(), String> {
    let there = || store.load_window::<PathBuf>(EXE).is_some_and(|e| e.exists()) && is_on(other_dir().as_deref());
    if store.load_settings()?.background && !there() { enter(store) } else { Ok(()) }
}

#[cfg(any(windows, test))]
fn xml(exe: &Path, dir: Option<&Path>) -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // A folder cannot have a quote in its name on Windows, but a backslash before one would keep the argument open.
    let args: Vec<String> = arguments(dir).into_iter().map(|a| if a.contains(' ') { format!("\"{}\"", a.trim_end_matches('\\')) } else { a }).collect();
    format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Does the scans and updates that are due in {NAME}, then ends. Turn it off in {NAME}, under Settings.</Description></RegistrationInfo>
  <Triggers><TimeTrigger><Repetition><Interval>PT1H</Interval></Repetition><StartBoundary>2026-01-01T00:07:00</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>
</Task>
"#, safe(&exe.to_string_lossy()), safe(&args.join(" ")))
}

#[cfg(all(unix, any(not(target_os = "macos"), test)))]
fn units(exe: &Path, dir: Option<&Path>) -> (String, String) {
    let quoted = |a: &str| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$"));
    let line: Vec<String> = std::iter::once(exe.display().to_string()).chain(arguments(dir)).map(|a| quoted(&a)).collect();
    (
        format!("[Unit]\nDescription={NAME}: scans and updates that are due\n\n[Service]\nType=oneshot\nNice=10\nExecStart={}\n", line.join(" ")),
        format!("[Unit]\nDescription={NAME}: look every hour whether something is due\n\n[Timer]\nOnCalendar=*:07\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_names_the_program_and_its_folder() {
        let x = xml(Path::new(r"C:\Tom & Jo\app.exe"), Some(Path::new(r"D:\my data\")));
        assert!(x.contains(r"<Command>C:\Tom &amp; Jo\app.exe</Command>"), "{x}");
        assert!(x.contains(r#"<Arguments>schedule tick --data "D:\my data"</Arguments>"#), "{x}");
        assert!(xml(Path::new("a"), None).contains("<Arguments>schedule tick</Arguments>"));
        assert_ne!(suffix(Some(Path::new("/a"))), suffix(Some(Path::new("/b"))));
        assert_eq!(suffix(None), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_unit_keeps_odd_names_whole() {
        let (service, _) = units(Path::new("/my 100%/$a\"b"), Some(Path::new("/d")));
        assert!(service.contains(r#"ExecStart="/my 100%%/$$a\"b" "schedule" "tick" "--data" "/d""#), "{service}");
    }

    #[test]
    fn an_agent_names_the_program_and_its_folder() {
        let x = agent("a.b", Path::new("/Tom & Jo/uanops"), Some(Path::new("/d")));
        assert!(x.contains("<string>/Tom &amp; Jo/uanops</string>\n    <string>schedule</string>\n    <string>tick</string>\n    <string>--data</string>\n    <string>/d</string>"), "{x}");
    }

    #[test]
    fn local_time_is_within_a_day_of_utc() {
        assert!(offset_ms().abs() <= 14 * 3_600_000);
    }
}
