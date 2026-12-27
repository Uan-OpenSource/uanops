//! Adding a project from any folder, on this machine or in a WSL distro.
use crate::events::{Area, How, note};
use crate::host::files::{self, Files};
use crate::host::{Cancel, Host, Run};
use crate::hosts::Hosts;
use crate::registry::{HostId, Project, Registry};
use crate::settings::Ranges;
use crate::store::Store;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// What a folder says about itself: suggestions for the form, not decisions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub host: HostId,
    /// Complete, in the host's own form.
    pub path: String,
    pub name: String,
    pub description: String,
    pub port: u16,
    /// Commands to run, such as `pnpm run dev`. Empty when package.json has no such script.
    pub dev: String,
    pub build: String,
    pub manager: String,
    pub has_package: bool,
    /// Programs its Git settings start as soon as UanOps looks at it. Then the person has to say that they trust it.
    pub starts: Vec<String>,
    /// It has packages already. UanOps runs tools from them, so the person has to say that nobody else put them there.
    pub packages: bool,
}
impl Found {
    /// Whether the person is asked about it before it is added.
    pub fn asks(&self) -> bool {
        self.packages || !self.starts.is_empty()
    }
}

/// Where a typed or picked folder is. A `\\wsl.localhost\<distro>\...` folder is in that distro, whatever was chosen.
pub fn place(host: &HostId, typed: &str) -> Result<(HostId, String), String> {
    let typed = typed.trim().trim_matches('"').trim();
    if typed.is_empty() {
        return Err("Enter the project's folder.".into());
    }
    let slashes = typed.replace('\\', "/");
    let lower = slashes.to_ascii_lowercase();
    if let Some(start) = ["//wsl.localhost/", "//wsl$/"].iter().find(|s| lower.starts_with(**s)) {
        let (distro, path) = slashes[start.len()..].split_once('/').unwrap_or((&slashes[start.len()..], ""));
        if distro.is_empty() {
            return Err("That folder is above the WSL distros. Choose one inside a distro.".into());
        }
        return Ok((HostId::Wsl(distro.into()), format!("/{}", path.trim_end_matches('/'))));
    }
    let drive = lower.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && lower[1..].starts_with(":/");
    let linux = matches!(host, HostId::Wsl(_)) || cfg!(unix);
    match (linux, drive || slashes.starts_with("//")) {
        (true, true) if *host == HostId::Local => Err("That is a Windows folder. In WSL, drives are under /mnt, such as /mnt/c.".into()),
        (true, true) => Err("That is a Windows folder. Choose This computer as its location.".into()),
        (true, false) if slashes.starts_with('/') || typed == "~" || typed.starts_with("~/") => Ok((host.clone(), typed.into())),
        (false, true) => Ok((host.clone(), if typed.len() > 3 { typed.trim_end_matches(['\\', '/']).into() } else { typed.into() })),
        (false, false) if typed.starts_with(['/', '~']) => Err("That is a Linux folder. Choose the WSL distro it is in.".into()),
        (true, false) => Err("Enter the whole path, starting with / or ~.".into()),
        (false, false) => Err("Enter the whole path, such as C:\\Projects\\shop.".into()),
    }
}

/// The projects in a folder that is not one itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Many {
    pub host: HostId,
    pub folder: String,
    pub found: Vec<Found>,
    /// How many more there are that UanOps already has.
    pub here: usize,
    /// Folders whose package.json cannot be read.
    pub broken: Vec<String>,
    /// There may be more: the search stopped early.
    pub more: bool,
    /// Package managers these projects use and that are not installed.
    pub lacking: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Looked {
    One(Found),
    Many(Many),
}

/// Reads the folder: a project, or else the projects in it. Changes nothing.
pub fn look_over(hosts: &Hosts, registry: &Registry, ranges: &Ranges, host: &HostId, typed: &str) -> Result<Looked, String> {
    let (host, typed) = at_home(host, typed)?;
    let h = hosts.get(&host)?;
    over(&*h, registry, ranges, host, &typed)
}

fn over(h: &dyn Host, registry: &Registry, ranges: &Ranges, host: HostId, typed: &str) -> Result<Looked, String> {
    let path = resolve(h, &host, typed)?;
    if read(h, &path, "package.json").is_some() {
        return look_in(h, registry, ranges, host, &path).map(Looked::One);
    }
    let (folders, more): (Vec<String>, bool) = files::ask(h, &Files::Projects { path: path.clone() })?;
    if folders.is_empty() {
        // Perhaps something else than a Node.js project, which UanOps can start all the same.
        return look_in(h, registry, ranges, host, &path).map(Looked::One);
    }
    let mut many = Many { host: host.clone(), folder: path, found: Vec::new(), here: 0, broken: Vec::new(), more, lacking: Vec::new() };
    let mut all = Vec::new();
    for f in folders {
        if registry.projects.iter().any(|p| p.host == host && same(&host, &p.path, &f)) {
            many.here += 1;
            continue;
        }
        match package(h, &f) {
            Ok(pkg) => all.push((f, pkg)),
            Err(_) => many.broken.push(f),
        }
    }
    // Those that name a port choose first.
    all.sort_by_key(|(_, pkg)| starter(pkg).and_then(|(_, s)| port_in(s)).is_none());
    let mut ports = Ports::of(registry, ranges);
    many.found = all.into_iter().map(|(f, pkg)| suggest(h, &mut ports, host.clone(), f, &pkg)).collect();
    many.found.sort_by(|a, b| a.path.cmp(&b.path));
    // Projects made from the same template have the same name; their folders tell them apart.
    let names = |f: &[Found]| f.iter().map(|f| &f.name).chain(registry.projects.iter().map(|p| &p.name)).map(|n| n.to_lowercase()).collect::<Vec<_>>();
    for better in [|p: &str| folder(p).to_string(), |p: &str| format!("{} {}", folder(p.strip_suffix(folder(p)).unwrap_or_default().trim_end_matches(['/', '\\'])), folder(p))] {
        let all = names(&many.found);
        for f in &mut many.found {
            if all.iter().filter(|n| **n == f.name.to_lowercase()).count() > 1 {
                f.name = better(&f.path);
            }
        }
    }
    let used: BTreeSet<&str> = many.found.iter().map(|f| f.manager.as_str()).collect();
    for m in used {
        if files::which(h, m)?.is_none() {
            many.lacking.push(m.into());
        }
    }
    Ok(Looked::Many(many))
}

/// Something UanOps needs from the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: &'static str,
    /// None when it is not installed.
    pub version: Option<String>,
    pub site: &'static str,
    pub what_for: &'static str,
}

/// What a machine has to offer before there are any projects on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ready {
    pub programs: Vec<Program>,
    /// Folders that probably have projects in them.
    pub folders: Vec<String>,
}

pub fn ready(hosts: &Hosts, host: &HostId) -> Result<Ready, String> {
    let h = hosts.get(host)?;
    ready_on(&*h)
}

fn ready_on(h: &dyn Host) -> Result<Ready, String> {
    let ask = |bin: &str, name, site, what_for| -> Result<Program, String> {
        // When it is there but does not say its version, that is left empty.
        let version = files::which(h, bin)?.map(|_| {
            let said = h.run(&Run::new([bin, "--version"]).timeout(Duration::from_secs(20)), &Cancel::default()).ok().filter(|o| o.ok()).map_or(String::new(), |o| o.stdout);
            said.split_whitespace().map(|w| w.trim_start_matches('v')).find(|w| w.starts_with(|c: char| c.is_ascii_digit())).unwrap_or_default().to_string()
        });
        Ok(Program { name, version, site, what_for })
    };
    let mut programs = vec![
        ask("node", "Node.js", "https://nodejs.org", "Starts, scans and updates projects.")?,
        ask("git", "Git", "https://git-scm.com", "Shows what changed, and lets you undo an update.")?,
    ];
    // They come together, except in some Linux distros.
    if programs[0].version.is_some() && files::which(h, "npm")?.is_none() {
        programs.insert(1, Program { name: "npm", version: None, site: "https://docs.npmjs.com/downloading-and-installing-node-js-and-npm", what_for: "Looks up updates and vulnerabilities." });
    }
    Ok(Ready { programs, folders: files::ask(h, &Files::Usual)? })
}

/// Finds the folder and reads its package.json. Changes nothing.
pub fn look(hosts: &Hosts, registry: &Registry, ranges: &Ranges, host: &HostId, typed: &str) -> Result<Found, String> {
    let (host, typed) = at_home(host, typed)?;
    let h = hosts.get(&host)?;
    look_in(&*h, registry, ranges, host, &typed)
}

fn at_home(host: &HostId, typed: &str) -> Result<(HostId, String), String> {
    let (mut host, typed) = place(host, typed)?;
    // Seen from inside the distro itself, its folders are simply local.
    if matches!(&host, HostId::Wsl(d) if std::env::var("WSL_DISTRO_NAME").as_ref() == Ok(d)) {
        host = HostId::Local;
    }
    Ok((host, typed))
}

/// The complete path of a folder that is there.
fn resolve(h: &dyn Host, host: &HostId, typed: &str) -> Result<String, String> {
    let missing = || format!("There is no folder {typed} {}.", at(host));
    Ok(if matches!(host, HostId::Wsl(_)) || cfg!(unix) {
        const SCRIPT: &str = r#"p=$1; case $p in "~") p=$HOME;; "~/"*) p=$HOME/${p#??};; esac; cd -- "$p" 2>/dev/null && pwd"#;
        let out = h.run(&Run::new(["sh", "-c", SCRIPT, "sh", typed]).timeout(Duration::from_secs(20)), &Cancel::default())?;
        if !out.ok() {
            return Err(missing());
        }
        out.stdout.trim_end_matches('\n').to_string()
    } else if h.is_dir(typed)? {
        typed.to_string()
    } else {
        return Err(missing());
    })
}

fn look_in(h: &dyn Host, registry: &Registry, ranges: &Ranges, host: HostId, typed: &str) -> Result<Found, String> {
    let path = resolve(h, &host, typed)?;
    if let Some(p) = registry.projects.iter().find(|p| p.host == host && same(&host, &p.path, &path)) {
        return Err(format!("That folder is already here, as {}.", p.name));
    }
    let pkg = package(h, &path)?;
    Ok(suggest(h, &mut Ports::of(registry, ranges), host, path, &pkg))
}

/// Ports that belong to a project, here or on the list being made.
struct Ports(BTreeSet<u16>, Ranges);
impl Ports {
    fn of(r: &Registry, ranges: &Ranges) -> Self {
        Self(r.projects.iter().map(|p| p.port).collect(), ranges.clone())
    }
    /// A free one in the ranges the person chose, ten apart while that lasts. Without ranges, or when they are full, the next
    /// round number above the others, as in the old HexOps.
    fn next(&self) -> u16 {
        for step in [10, 1] {
            let free = self.1.iter().flat_map(|&(from, to)| (from..=to).step_by(step)).find(|p| !self.0.contains(p));
            if let Some(p) = free {
                return p;
            }
        }
        let top = self.0.last().map_or(0, |p| *p as u32).max(2990);
        let next = (top + 10).div_ceil(10) * 10;
        if next <= 65535 { next as u16 } else { (3000..=65535).find(|p| !self.0.contains(p)).unwrap_or(3000) }
    }
}

fn folder(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

fn package(h: &dyn Host, path: &str) -> Result<Value, String> {
    match read(h, path, "package.json") {
        None => Ok(Value::Null),
        Some(r) => serde_json::from_str(&r?).map_err(|e| format!("package.json cannot be read: {e}")),
    }
}

/// What starts it, and its text. Older tools, and Angular, call it `start`.
fn starter(pkg: &Value) -> Option<(&'static str, &str)> {
    ["dev", "start"].into_iter().find_map(|s| Some((s, pkg["scripts"][s].as_str()?)))
}

fn suggest(h: &dyn Host, ports: &mut Ports, host: HostId, path: String, pkg: &Value) -> Found {
    let manager = manager(h, &path, pkg);
    let command = |s: &str| pkg["scripts"][s].as_str().map_or(String::new(), |_| format!("{manager} run {s}"));
    let script = starter(pkg);
    let own = script.and_then(|(_, s)| port_in(s));
    let port = own.filter(|p| !ports.0.contains(p)).unwrap_or_else(|| ports.next());
    ports.0.insert(port);
    let dev = script.map_or(String::new(), |(name, text)| {
        // Written as a variable, so that it follows when the port is changed later.
        let var = if host == HostId::Local && cfg!(windows) { "%PORT%" } else { "$PORT" };
        let dashes = if manager == "npm" { " --" } else { "" };
        if own != Some(port) && wants_port(text, own.is_some()) { format!("{}{dashes} --port {var}", command(name)) } else { command(name) }
    });
    Found {
        name: pkg["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(folder(&path)).into(),
        description: pkg["description"].as_str().unwrap_or_default().into(),
        port, dev, build: command("build"), manager, has_package: !pkg.is_null(), starts: crate::trust::programs(h, &path), packages: crate::managers::unexplained(h, &path), host, path,
    }
}

/// None when there is no such file.
fn read(h: &dyn Host, path: &str, file: &str) -> Option<Result<String, String>> {
    match h.read_file(&format!("{path}/{file}")) {
        // A missing file on Linux and Windows alike, also when it comes from a distro.
        Err(e) if e.contains("os error 2)") => None,
        r => Some(r),
    }
}

/// What package.json names, or whose lockfile is there.
pub(crate) fn manager(h: &dyn Host, path: &str, pkg: &Value) -> String {
    pkg["packageManager"].as_str().and_then(|m| m.split('@').next())
        .filter(|m| ["npm", "pnpm", "yarn", "bun"].contains(m)).map(String::from)
        .unwrap_or_else(|| {
            let there: Vec<String> = files::ask(h, &Files::Names { path: path.into() }).unwrap_or_default();
            crate::packages::LOCKS.iter().find(|(f, _)| there.iter().any(|n| n == f)).map_or("npm", |l| l.1).into()
        })
}

fn at(host: &HostId) -> String {
    match host {
        HostId::Local => "on this computer".into(),
        HostId::Wsl(d) => format!("in {d}"),
    }
}

/// Whether one of two folders on a machine is the other, or in it.
pub(crate) fn overlap(host: &HostId, a: &str, b: &str) -> bool {
    let plain = |s: &str| {
        let s = if *host == HostId::Local && cfg!(windows) { s.replace('\\', "/").to_lowercase() } else { s.to_string() };
        format!("{}/", s.trim_end_matches('/'))
    };
    let (a, b) = (plain(a), plain(b));
    a.starts_with(&b) || b.starts_with(&a)
}

/// Windows paths ignore case and the kind of slash.
fn same(host: &HostId, a: &str, b: &str) -> bool {
    let plain = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    if *host == HostId::Local && cfg!(windows) { plain(a) == plain(b) } else { a.trim_end_matches('/') == b.trim_end_matches('/') }
}

/// The port a dev script asks for: `-p 4000`, `--port 4000`, `--port=4000` or `PORT=4000`.
fn port_in(script: &str) -> Option<u16> {
    let mut words = script.split_whitespace();
    while let Some(w) = words.next() {
        let value = match w {
            "-p" | "--port" => words.next(),
            _ => w.strip_prefix("--port=").or_else(|| w.strip_prefix("PORT=")),
        };
        if let Some(port) = value.and_then(|v| v.parse().ok()).filter(|p| *p >= 1024) {
            return Some(port);
        }
    }
    None
}

/// Whether the script has to be told its port: these do not look at `PORT`. Next.js does, unless its script names one.
fn wants_port(script: &str, names_one: bool) -> bool {
    // What is added goes to the last command.
    let last = script.rsplit(['&', '|', ';']).next().unwrap_or_default();
    let mut words = last.split_whitespace().skip_while(|w| w.contains('=') || ["npx", "cross-env"].contains(w));
    let program = words.next().unwrap_or_default();
    let verb = words.next().filter(|w| !w.starts_with('-'));
    match (program, verb) {
        ("vite", None | Some("dev" | "serve")) | ("astro" | "react-router" | "vinxi", Some("dev")) | ("remix", Some("vite:dev")) | ("ng", Some("serve")) => true,
        ("next", Some("dev")) => names_one,
        _ => false,
    }
}

/// The form as confirmed.
#[derive(Clone, Debug, Default)]
pub struct New {
    pub host: HostId,
    pub path: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub port: String,
    pub dev: String,
    pub build: String,
}

/// Saves the project and returns its id.
pub fn add(store: &dyn Store, new: &New) -> Result<String, String> {
    let mut id = String::new();
    let gates = store.load_settings()?.new_gates;
    store.change_registry(&mut |r| {
        id = insert(r, new)?;
        r.gate(std::slice::from_ref(&id), &gates);
        Ok(())
    })?;
    note(store, Area::Projects, Some(&id), How::Done, &format!("Added {}", new.name.trim()), &new.path);
    Ok(id)
}

/// Saves several at once, or none when something is wrong with one of them.
pub fn add_all(store: &dyn Store, all: &[New]) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    let gates = store.load_settings()?.new_gates;
    store.change_registry(&mut |r| {
        ids = all.iter().map(|n| insert(r, n).map_err(|e| format!("{}: {e}", n.name))).collect::<Result<_, _>>()?;
        r.gate(&ids, &gates);
        Ok(())
    })?;
    let names = all.iter().map(|n| n.name.trim()).collect::<Vec<_>>().join(", ");
    let what = if all.len() == 1 { "Added 1 project".into() } else { format!("Added {} projects", all.len()) };
    note(store, Area::Projects, None, How::Done, &what, &names);
    Ok(ids)
}

impl Found {
    pub fn into_new(self, category: &str) -> New {
        New { host: self.host, path: self.path, name: self.name, description: self.description, category: category.into(), port: self.port.to_string(), dev: self.dev, build: self.build }
    }
}

/// Name, category, port and commands, checked; `own` is the project being changed, if it exists.
struct Checked { name: String, category: String, port: u16, scripts: [(&'static str, String); 2] }
fn check(r: &Registry, new: &New, own: Option<&str>) -> Result<Checked, String> {
    let (name, category) = (new.name.trim(), new.category.trim());
    if name.is_empty() {
        return Err("Enter a name.".into());
    }
    if category.is_empty() {
        return Err("Choose or enter a category.".into());
    }
    let port: u16 = new.port.trim().parse().ok().filter(|p| *p >= 1024).ok_or("The port is a number from 1024 to 65535.")?;
    if let Some(p) = r.projects.iter().find(|p| p.port == port && Some(p.id.as_str()) != own) {
        return Err(format!("Port {port} belongs to {}.", p.name));
    }
    let category = r.categories.iter().find(|c| c.eq_ignore_ascii_case(category)).cloned().unwrap_or(category.into());
    Ok(Checked { name: name.into(), category, port, scripts: [("dev", new.dev.trim().into()), ("build", new.build.trim().into())] })
}

/// Changes a project's details. Its id, folder and host stay.
pub fn edit(store: &dyn Store, id: &str, new: &New) -> Result<(), String> {
    store.change_registry(&mut |r| {
        let c = check(r, new, Some(id))?;
        if !r.categories.contains(&c.category) {
            r.categories.push(c.category.clone());
        }
        let p = r.projects.iter_mut().find(|p| p.id == id).ok_or("It is no longer in the list.")?;
        (p.name, p.category, p.port, p.description) = (c.name, c.category, c.port, new.description.trim().into());
        for (k, s) in c.scripts {
            if s.is_empty() { p.scripts.remove(k); } else { p.scripts.insert(k.into(), s); }
        }
        Ok(())
    })?;
    note(store, Area::Projects, Some(id), How::Done, "Changed its details", "");
    Ok(())
}

/// Takes it off the list. The folder is not touched.
pub fn remove(store: &dyn Store, id: &str) -> Result<(), String> {
    let mut name = String::new();
    store.change_registry(&mut |r| {
        let i = r.projects.iter().position(|p| p.id == id).ok_or(format!("no project `{id}`"))?;
        name = r.projects.remove(i).name;
        Ok(())
    })?;
    note(store, Area::Projects, Some(id), How::Done, &format!("Removed {name}"), "The folder and its files are still there");
    Ok(())
}

fn insert(r: &mut Registry, new: &New) -> Result<String, String> {
    let c = check(r, new, None)?;
    if let Some(p) = r.projects.iter().find(|p| p.host == new.host && same(&new.host, &p.path, &new.path)) {
        return Err(format!("That folder is already here, as {}.", p.name));
    }
    let base = id_from(&c.name);
    let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| r.get(id).is_none()).unwrap();
    let scripts = c.scripts.into_iter().filter(|(_, s)| !s.is_empty()).map(|(k, s)| (k.to_string(), s)).collect::<BTreeMap<_, _>>();
    r.push(Project {
        id: id.clone(), name: c.name, description: new.description.trim().into(), host: new.host.clone(), path: new.path.clone(), port: c.port, category: c.category, scripts,
        holds: BTreeSet::new(), gates: BTreeSet::new(), rules: Default::default(), github: None, autostart: false, restart_on_crash: false, pull_on_start: false, health_url: None, prepare: Default::default(), checking: Default::default(), env: BTreeMap::new(),
    });
    Ok(id)
}

fn id_from(name: &str) -> String {
    let dashed: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let id = dashed.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    if id.is_empty() { "project".into() } else { id }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wsl() -> HostId { HostId::Wsl("Debian".into()) }

    #[test]
    fn explorer_paths_into_a_distro_name_their_distro() {
        for typed in [r"\\wsl.localhost\Debian\home\me\shop\", r"\\wsl$\Debian\home\me\shop", "\"//wsl.localhost/Debian/home/me/shop\""] {
            assert_eq!(place(&HostId::Local, typed).unwrap(), (wsl(), "/home/me/shop".into()), "{typed}");
        }
        assert!(place(&HostId::Local, r"\\wsl.localhost\").is_err());
    }

    #[test]
    fn a_folder_of_the_other_kind_says_where_to_look() {
        assert!(place(&wsl(), r"C:\Projects\shop").unwrap_err().contains("This computer"));
        assert!(place(&wsl(), "shop").unwrap_err().contains("whole path"));
        assert_eq!(place(&wsl(), " ~/shop ").unwrap().1, "~/shop");
        assert!(place(&wsl(), " ").is_err() && place(&wsl(), "é").is_err());
    }

    #[test]
    fn ports_in_scripts() {
        for (s, p) in [("next dev -p 3105", Some(3105)), ("vite --port=5180", Some(5180)), ("PORT=4100 node .", Some(4100)), ("next dev", None), ("x -p 80", None)] {
            assert_eq!(port_in(s), p, "{s}");
        }
    }

    #[test]
    fn tells_the_port_to_tools_that_ignore_the_variable() {
        for s in ["vite", "vite --host", "vite dev", "tsc -b && vite", "NODE_ENV=x astro dev", "ng serve"] {
            assert!(wants_port(s, false), "{s}");
        }
        for s in ["vite build --watch", "vite && echo done", "concurrently \"vite\" \"node api\"", "next dev", "node server.js", ""] {
            assert!(!wants_port(s, false), "{s}");
        }
        assert!(wants_port("next dev -p 3000", true));
    }

    #[test]
    fn new_ports_come_from_the_chosen_ranges() {
        let next = |have: &[u16], ranges: &[(u16, u16)]| Ports(have.iter().copied().collect(), ranges.iter().copied().collect()).next();
        assert_eq!(next(&[3000, 5180], &[]), 5190);
        assert_eq!(next(&[3000, 5180], &[(4100, 4120)]), 4100);
        assert_eq!(next(&[4100, 4110], &[(4100, 4120)]), 4120);
        assert_eq!(next(&[4100, 4110, 4120], &[(4100, 4120), (4300, 4310)]), 4300);
        assert_eq!(next(&[4100, 4110, 4120], &[(4100, 4120)]), 4101, "the numbers in between, once the round ones are taken");
        assert_eq!(next(&[4100, 4101], &[(4100, 4101)]), 4120, "full, so above the others");
        assert_eq!(next(&[65535], &[(65535, 65535)]), 3000);
    }

    #[cfg(unix)]
    #[test]
    fn finds_all_projects_in_a_folder() {
        let tmp = crate::store::TempDir::new();
        let h = crate::host::LocalHost::at(&tmp.0);
        let put = |f: &str, text: &str| files::write(&h, tmp.0.join(f).display().to_string(), text).unwrap();
        put("all/one/package.json", r#"{"name":"app","scripts":{"dev":"next dev -p 3000"}}"#);
        put("all/two/package.json", r#"{"name":"app","scripts":{"dev":"next dev -p 3000"}}"#);
        put("all/x/three/package.json", r#"{"name":"three","scripts":{"start":"vite"},"packageManager":"pnpm@9.0.0"}"#);
        put("all/y/two/package.json", r#"{"name":"app"}"#);
        put("all/bad/package.json", "{");
        put("all/lib/package.json", r#"{"name":"lib"}"#);
        let folder = tmp.0.join("all").display().to_string();
        let mut r = Registry::default();
        let look = |r: &Registry| match over(&h, r, &Ranges::new(), HostId::Local, &folder).unwrap() { Looked::Many(m) => m, x => panic!("{x:?}") };
        let m = look(&r);
        let got: Vec<_> = m.found.iter().map(|f| (f.name.as_str(), f.port, f.dev.as_str())).collect();
        assert_eq!(got, [("lib", 3020, ""), ("one", 3000, "npm run dev"), ("all two", 3010, "npm run dev -- --port $PORT"), ("three", 3030, "pnpm run start --port $PORT"), ("y two", 3040, "")]);
        assert_eq!((m.here, m.broken.len(), m.more), (0, 1, false));
        insert(&mut r, &m.found[1].clone().into_new("Mine")).unwrap();
        let m = look(&r);
        assert_eq!((m.here, m.found.len()), (1, 4));
        // One project, and a folder with nothing in it, give the form for one.
        assert!(matches!(over(&h, &r, &Ranges::new(), HostId::Local, &format!("{folder}/two")), Ok(Looked::One(f)) if f.has_package));
        put("none/readme", "");
        assert!(matches!(over(&h, &r, &Ranges::new(), HostId::Local, tmp.0.join("none").to_str().unwrap()), Ok(Looked::One(f)) if !f.has_package));
        let store = crate::store::JsonStore::new(tmp.0.join("data"));
        let all: Vec<New> = m.found.iter().map(|f| f.clone().into_new("Projects")).collect();
        assert_eq!(add_all(&store, &all).unwrap(), ["lib", "all-two", "three", "y-two"]);
        assert!(add_all(&store, &all).is_err());
        assert_eq!(store.load_registry().unwrap().projects.len(), 4);
        assert!(ready_on(&h).unwrap().programs.iter().any(|p| p.name == "Git"));
    }

    fn new(name: &str, path: &str, port: &str) -> New {
        New { path: path.into(), name: name.into(), category: "client".into(), port: port.into(), dev: "npm run dev".into(), ..New::default() }
    }

    #[test]
    fn adds_once_with_its_own_id_and_port() {
        let mut r = Registry { categories: vec!["Client".into()], projects: vec![] };
        assert_eq!(insert(&mut r, &new("My Shop!", "/a", "3000")).unwrap(), "my-shop");
        assert_eq!(insert(&mut r, &new("my shop", "/b", "3010")).unwrap(), "my-shop-2");
        assert_eq!((r.categories.len(), r.projects[0].category.as_str(), r.projects[0].scripts.len()), (1, "Client", 1));
        let before = r.clone();
        for (bad, why) in [(new("C", "/c", "3000"), "My Shop!"), (new("C", "/a/", "3020"), "already"), (new("C", "/c", "80"), "1024"), (new(" ", "/c", "3020"), "name")] {
            assert!(insert(&mut r, &bad).unwrap_err().contains(why));
        }
        assert_eq!(r, before);
        let own = r.projects[0].id.clone();
        assert!(check(&r, &new("My Shop", "/a", "3000"), Some(&own)).is_ok() && check(&r, &new("My Shop", "/a", "3010"), Some(&own)).is_err());
        // The same path in a distro is another folder.
        insert(&mut r, &New { host: wsl(), ..new("C", "/a", "3020") }).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn reads_what_the_folder_says() {
        let dir = std::env::temp_dir().join(format!("uanops-add-{}", std::process::id())).join("it's a shop");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_str().unwrap().to_string();
        let h = crate::host::LocalHost::new();
        let mut r = Registry::default();
        let plain = look_in(&h, &r, &Ranges::new(), HostId::Local, &path).unwrap();
        assert_eq!((plain.name.as_str(), plain.has_package, plain.port, plain.dev.as_str()), ("it's a shop", false, 3000, ""));
        std::fs::write(dir.join("package.json"), r#"{"name":"shop","scripts":{"dev":"next dev -p 3105"}}"#).unwrap();
        std::fs::write(dir.join("bun.lockb"), [0xff, 0xfe, 0]).unwrap();
        let f = look_in(&h, &r, &Ranges::new(), HostId::Local, &format!("{path}/")).unwrap();
        assert_eq!((f.path.as_str(), f.name.as_str(), f.port, f.dev.as_str(), f.build.as_str()), (path.as_str(), "shop", 3105, "bun run dev", ""));
        // Packages that Git does not have can be somebody else's; those it has are never taken for installed here.
        let asks = || look_in(&h, &r, &Ranges::new(), HostId::Local, &path).unwrap().asks();
        assert!(!asks());
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("node_modules/x/index.js"), "").unwrap();
        assert!(asks(), "an archive");
        let git = |argv: &[&str]| assert!(h.run(&Run::new([&["git"], argv].concat()).cwd(&path), &Cancel::default()).unwrap().ok());
        git(&["init", "-q"]);
        assert!(asks(), "with a repository in it");
        git(&["add", "-f", "node_modules"]);
        assert!(!asks());
        std::fs::write(dir.join(".git/config"), "[").unwrap();
        assert!(asks(), "Git cannot say");
        insert(&mut r, &new("Shop", &path, "3105")).unwrap();
        assert!(look_in(&h, &r, &Ranges::new(), HostId::Local, &path).unwrap_err().contains("Shop"));
        assert!(look_in(&h, &r, &Ranges::new(), HostId::Local, "/no/such/folder").unwrap_err().contains("no folder"));
        std::fs::write(dir.join("package.json"), "{").unwrap();
        assert!(look_in(&h, &Registry::default(), &Ranges::new(), HostId::Local, &path).unwrap_err().contains("package.json"));
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
