//! Opens a project in the programs a person already uses. What appears belongs to them, so nothing here is waited for.
use uanops_core::registry::{HostId, Project};
use uanops_core::settings::{Companion, Editor, Terminal};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Browser,
    Editor,
    Terminal,
    Files,
    Companion(Companion),
}

/// Returns what there is to say when what happened is not plain to see.
pub fn open(p: &Project, with: With, chosen: (Editor, Terminal)) -> Result<Option<String>, String> {
    let distro = match &p.host {
        HostId::Wsl(d) => Some(d.clone()),
        // This program itself may be running inside a distro.
        HostId::Local => std::env::var("WSL_DISTRO_NAME").ok(),
    };
    if let With::Companion(x) = with {
        return companion(p, x, distro.as_deref());
    }
    let argv = command(p, with, chosen, distro.as_deref(), cfg!(windows))?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NEW_CONSOLE: u32 = 0x10;
        const NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(if with == With::Terminal { NEW_CONSOLE } else { NO_WINDOW });
        if with == With::Terminal {
            // A console program with no input would close at once.
            cmd.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
        }
    }
    // cmd.exe looks for the editor in the folder it is in first, where a project could have put its own.
    if distro.is_none() && cfg!(windows) && with == With::Editor {
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    } else if distro.is_none() {
        cmd.current_dir(&p.path);
    } else if !cfg!(windows) {
        // cmd.exe complains about a Linux folder.
        cmd.current_dir("/mnt/c");
    }
    let says = |e: String| format!("{} did not open{e}. Is its `{}` command installed?", chosen.0.name(), chosen.0.command());
    let mut child = cmd.spawn().map_err(|e| if with == With::Editor { says(format!(": {e}")) } else { format!("could not open {}: {e}", argv[0]) })?;
    // An editor's command hands the folder over and ends; one that is not there ends with an error, from cmd.exe.
    if with == With::Editor && child.wait().is_ok_and(|s| !s.success()) {
        return Err(says(String::new()));
    }
    std::thread::spawn(move || child.wait());
    Ok(None)
}

/// Opens a web page, a link or a folder with what the person uses for it.
const OPENS: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };

fn companion(p: &Project, x: Companion, distro: Option<&str>) -> Result<Option<String>, String> {
    let windows = cfg!(windows);
    let folder = folder(p, distro);
    let missing = |e: String| if e.is_empty() { format!("{} did not open. Is it installed?", x.name()) } else { format!("{} did not open: {e}", x.name()) };
    match x {
        Companion::Claude => {
            // A desktop asks by itself what to do with a link nothing is installed for.
            let mut child = quiet(&opens_link(claude_link(distro.is_none().then_some(&folder)), windows || distro.is_some())).spawn().map_err(|e| missing(why(&e)))?;
            std::thread::spawn(move || child.wait());
            Ok(distro.map(|d| format!("Claude Desktop does not take a WSL folder from another program. Pick {d} under Runs on, then the folder {}", p.path)))
        }
        Companion::Hermes => {
            // One that was built from source stays in the foreground, so no answer is a good one.
            match finish(&hermes(&folder, windows || distro.is_some())?, Duration::from_secs(20)) {
                Ok(Some(false)) => Err("Hermes did not open. Are its desktop app and its `hermes` command installed?".into()),
                Ok(_) => Ok(None),
                Err(e) => Err(missing(e)),
            }
        }
        Companion::Orca => {
            let orca = |args: &[&str]| {
                let argv: Vec<String> = orca_program(windows, distro.is_some()).into_iter().chain(args.iter().map(|a| a.to_string())).collect();
                finish(&argv, Duration::from_secs(45)).map_err(missing)
            };
            if distro.is_some() && !windows {
                plain(&folder)?;
            }
            // Does nothing when it is open already.
            if orca(&["open", "--json"])? == Some(false) {
                return Err("Orca did not open. Is its `orca` command installed? Orca adds it under Settings > General > Orca CLI.".into());
            }
            let show = || orca(&["open", "--new-window", &format!("path:{folder}"), "--json"]);
            // Refused for a folder that is not one of its projects.
            if show()? == Some(true) {
                return Ok(None);
            }
            let kind = if Path::new(&local(p, distro)).join(".git").exists() { "git" } else { "folder" };
            if orca(&["repo", "add", "--path", &folder, "--kind", kind, "--json"])? != Some(true) {
                return Err(format!("Orca is open but did not take {}", p.name));
            }
            // One that cannot open a project by itself still has it in its list.
            Ok((show()? != Some(true)).then(|| format!("{} is in Orca's list of projects. Pick it there.", p.name)))
        }
    }
}

/// The project's folder as a program on the desktop finds it.
fn folder(p: &Project, distro: Option<&str>) -> String {
    distro.map_or(p.path.clone(), |d| format!(r"\\wsl.localhost\{d}{}", p.path.replace('/', r"\")))
}
/// The same as this program finds it.
fn local(p: &Project, distro: Option<&str>) -> String {
    if cfg!(windows) { folder(p, distro) } else { p.path.clone() }
}

/// explorer.exe passes on web addresses but drops the links of other programs without a word.
fn opens_link(link: String, windows: bool) -> Vec<String> {
    if windows { vec!["rundll32.exe".into(), "url.dll,FileProtocolHandler".into(), link] } else { vec![OPENS.into(), link] }
}

/// Without a folder in WSL: Claude Desktop ignores one in a link, in any spelling, and its own picker takes it.
fn claude_link(folder: Option<&String>) -> String {
    let Some(folder) = folder else { return "claude://code/new".into() };
    let safe = folder.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") }
        out
    });
    format!("claude://code/new?folder={safe}")
}

/// Never without `--skip-build`: it would build the whole app first where that was installed from source.
fn hermes(folder: &str, windows: bool) -> Result<Vec<String>, String> {
    let mut argv: Vec<String> = if windows { vec!["cmd.exe".into(), "/C".into()] } else { Vec::new() };
    let folder = if windows { plain(folder)? } else { folder.to_string() };
    argv.extend(["hermes".into(), "desktop".into(), "--skip-build".into(), "--cwd".into(), folder]);
    Ok(argv)
}

/// On Linux `orca` is the screen reader. On Windows the command is only on the PATH when Orca was told to put it there.
fn orca_program(windows: bool, distro: bool) -> Vec<String> {
    if !windows {
        return if distro { vec!["cmd.exe".into(), "/C".into(), "orca".into()] } else { vec!["orca-ide".into()] };
    }
    let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("orca.exe").is_file()));
    let own = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Programs\orca\resources\bin\orca.exe")).filter(|f| !on_path && f.is_file());
    vec![own.map_or("orca.exe".into(), |f| f.to_string_lossy().into_owned())]
}

/// Empty when there is no such program, which is better said in other words.
fn why(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound { String::new() } else { e.to_string() }
}

fn quiet(argv: &[String]) -> Command {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    if !cfg!(windows) && argv[0].ends_with(".exe") {
        cmd.current_dir("/mnt/c");
    }
    cmd
}

/// Whether it ended well, or nothing if it is still at it. It is left alone then: it may be the program itself.
fn finish(argv: &[String], within: Duration) -> Result<Option<bool>, String> {
    let mut child = quiet(argv).spawn().map_err(|e| why(&e))?;
    let start = Instant::now();
    while start.elapsed() < within {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(Some(s.success()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::spawn(move || child.wait());
    Ok(None)
}

/// cmd.exe reads these even inside an argument.
fn plain(s: &str) -> Result<String, String> {
    if s.contains(['&', '|', '<', '>', '^', '%', '"', '!']) { Err(format!("{s} has characters Windows cannot pass on")) } else { Ok(s.to_string()) }
}

/// One file of a project in the editor, at a line.
pub fn at(p: &Project, file: &str, line: u32, editor: Editor) -> Result<(), String> {
    let distro = match &p.host { HostId::Wsl(d) => Some(d.clone()), HostId::Local => std::env::var("WSL_DISTRO_NAME").ok() };
    let argv = place(p, file, line, editor, distro.as_deref(), cfg!(windows))?;
    let says = || format!("{} did not open. Is its `{}` command installed?", editor.name(), editor.command());
    let mut child = quiet(&argv).spawn().map_err(|_| says())?;
    if child.wait().is_ok_and(|s| s.success()) { Ok(()) } else { Err(says()) }
}
fn place(p: &Project, file: &str, line: u32, editor: Editor, distro: Option<&str>, windows: bool) -> Result<Vec<String>, String> {
    let there = if distro.is_none() && windows { format!(r"{}\{}:{line}", p.path, file.replace('/', r"\")) } else { format!("{}/{file}:{line}", p.path) };
    let mut argv: Vec<String> = if windows || distro.is_some() { ["cmd.exe", "/C"].map(String::from).into() } else { Vec::new() };
    argv.push(editor.command().into());
    if let Some(d) = distro {
        argv.extend(["--remote".into(), format!("wsl+{}", plain(d)?)]);
    }
    argv.extend(["--goto".into(), if argv[0] == "cmd.exe" { plain(&there)? } else { there }]);
    Ok(argv)
}

/// A folder of UanOps itself, on this machine.
pub fn reveal(path: &std::path::Path) -> Result<(), String> {
    let mut path = path.to_string_lossy().into_owned();
    let mut program = if cfg!(windows) { "explorer.exe" } else { OPENS };
    if let Some(d) = std::env::var("WSL_DISTRO_NAME").ok().filter(|_| !cfg!(windows)) {
        (program, path) = ("explorer.exe", format!(r"\\wsl.localhost\{d}{}", path.replace('/', r"\")));
    }
    let mut child = Command::new(program).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("could not open {program}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A web page. The address may come from a tool's output, so it is taken only when it is plainly one.
pub fn page(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") || url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"') {
        return Err(format!("{url} is not a web address"));
    }
    let windows = cfg!(windows) || std::env::var_os("WSL_DISTRO_NAME").is_some();
    let program = if windows { "explorer.exe" } else { OPENS };
    let mut child = Command::new(program).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("could not open {program}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn command(p: &Project, with: With, (editor, terminal): (Editor, Terminal), distro: Option<&str>, windows: bool) -> Result<Vec<String>, String> {
    let v = |a: &[&str]| Ok(a.iter().map(|s| s.to_string()).collect());
    let url = format!("http://localhost:{}", p.port);
    match (with, distro) {
        (With::Browser, None) if !windows => v(&[OPENS, &url]),
        (With::Browser, _) => v(&["explorer.exe", &url]),
        (With::Files, Some(d)) => v(&["explorer.exe", &folder(p, Some(d))]),
        (With::Files, None) => v(&[if windows { "explorer.exe" } else { OPENS }, &p.path]),
        (With::Editor, Some(d)) => v(&["cmd.exe", "/C", editor.command(), "--remote", &format!("wsl+{}", plain(d)?), &plain(&p.path)?]),
        (With::Editor, None) if windows => v(&["cmd.exe", "/C", editor.command(), &plain(&p.path)?]),
        (With::Editor, None) => v(&[editor.command(), &p.path]),
        // It takes a semicolon for the start of another tab.
        (With::Terminal, _) if terminal == Terminal::WindowsTerminal && p.path.contains(';') => Err(format!("Windows Terminal cannot open {}, because of the semicolon", p.path)),
        (With::Terminal, Some(d)) if terminal == Terminal::WindowsTerminal && windows => v(&["wt.exe", "wsl.exe", "-d", d, "--cd", &p.path]),
        (With::Terminal, Some(d)) if terminal == Terminal::WindowsTerminal => v(&["cmd.exe", "/C", "start", "wt.exe", "wsl.exe", "-d", &plain(d)?, "--cd", &plain(&p.path)?]),
        (With::Terminal, None) if terminal == Terminal::WindowsTerminal && windows => v(&["wt.exe", "-d", &p.path]),
        (With::Terminal, Some(d)) if windows => v(&["wsl.exe", "-d", d, "--cd", &p.path]),
        (With::Terminal, Some(d)) => v(&["cmd.exe", "/C", "start", "wsl.exe", "-d", &plain(d)?, "--cd", &plain(&p.path)?]),
        (With::Terminal, None) if cfg!(target_os = "macos") && !windows => v(&["open", "-a", "Terminal", &p.path]),
        (With::Terminal, None) => v(&[if windows { "cmd.exe" } else { "x-terminal-emulator" }]),
        (With::Companion(x), _) => Err(format!("{} is not opened with one command", x.name())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_a_line_in_the_editor() {
        let p = |path: &str| -> Project { serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": path, "port": 1, "category": "X" })).unwrap() };
        let at = |path, file, distro, windows| place(&p(path), file, 9, Editor::Code, distro, windows);
        assert_eq!(at("/home/me/a", "app/[slug]/page.tsx", Some("Ubuntu"), true).unwrap(), ["cmd.exe", "/C", "code", "--remote", "wsl+Ubuntu", "--goto", "/home/me/a/app/[slug]/page.tsx:9"]);
        assert_eq!(at(r"C:\a", "app/x.ts", None, true).unwrap(), ["cmd.exe", "/C", "code", "--goto", r"C:\a\app\x.ts:9"]);
        assert_eq!(at("/a", "x.ts", None, false).unwrap(), ["code", "--goto", "/a/x.ts:9"]);
        assert!(at("/a", "x&calc.ts", Some("Ubuntu"), true).is_err());
    }

    #[test]
    fn only_web_pages_are_opened() {
        assert!(page("file:///etc/passwd").is_err() && page("https://a b").is_err() && page("calc.exe").is_err());
    }

    #[test]
    fn companions_get_the_folder_as_windows_names_it() {
        let mut p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": "/home/me/my app", "port": 3000, "category": "X" })).unwrap();
        let there = folder(&p, Some("Debian"));
        assert_eq!(there, r"\\wsl.localhost\Debian\home\me\my app");
        assert_eq!(claude_link(Some(&r"C:\my app".to_string())), "claude://code/new?folder=C%3A%5Cmy%20app");
        assert_eq!(claude_link(None), "claude://code/new");
        assert_eq!(claude_link(Some(&"/a&q=x#é".to_string())), "claude://code/new?folder=%2Fa%26q%3Dx%23%C3%A9", "the folder cannot add to the link");
        assert_eq!(opens_link("claude://x".into(), true), ["rundll32.exe", "url.dll,FileProtocolHandler", "claude://x"]);
        assert_eq!(hermes(&there, true).unwrap(), ["cmd.exe", "/C", "hermes", "desktop", "--skip-build", "--cwd", &there]);
        assert_eq!(folder(&p, None), "/home/me/my app");
        p.path = "/a&calc".into();
        assert!(hermes(&folder(&p, Some("Debian")), true).is_err() && hermes(&p.path, false).is_ok());
        assert_eq!(orca_program(false, false), ["orca-ide"], "orca is the screen reader");
    }

    #[test]
    fn a_distro_folder_opens_from_windows() {
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": "/home/me/my app", "port": 3000, "category": "X" })).unwrap();
        let usual = (Editor::Code, Terminal::System);
        assert_eq!(command(&p, With::Files, usual, Some("Debian"), true).unwrap()[1], r"\\wsl.localhost\Debian\home\me\my app");
        assert_eq!(command(&p, With::Editor, usual, Some("Debian"), true).unwrap()[3..], ["--remote", "wsl+Debian", "/home/me/my app"]);
        assert_eq!(command(&p, With::Browser, usual, Some("Debian"), true).unwrap()[1], "http://localhost:3000");
        let odd = Project { path: "/a&calc".into(), ..p };
        assert!(command(&odd, With::Editor, usual, Some("Debian"), true).is_err());
        let other = (Editor::Cursor, Terminal::WindowsTerminal);
        assert_eq!(command(&odd, With::Terminal, other, Some("Debian"), true).unwrap(), ["wt.exe", "wsl.exe", "-d", "Debian", "--cd", "/a&calc"]);
        assert!(command(&odd, With::Terminal, other, Some("Debian"), false).is_err(), "cmd.exe is in between");
        let odd = Project { path: "/a;calc".into(), ..odd };
        assert!(command(&odd, With::Terminal, other, Some("Debian"), true).is_err());
        assert_eq!(command(&odd, With::Editor, other, None, false).unwrap(), ["cursor", "/a;calc"]);
    }
}
