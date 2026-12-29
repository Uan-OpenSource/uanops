//! File work a host does itself, so that nothing here depends on the shell or the tools of one system.
use super::Host;
use crate::builds::Built;
use super::local::LocalHost;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Paths are complete, in the host's own form.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Files {
    /// Of those that exist: name, time of the last change in seconds, and SHA-1. `Vec<(String, u64, String)>`
    Look { folder: String, names: Vec<String> },
    /// Creates the folder it goes into, if needed.
    Write { path: String, text: String },
    /// Of a file. `String`
    Sha256 { path: String },
    /// A file, a link, or a folder with all that is in it. One that is not there is fine.
    Remove { path: String },
    /// The same for something below a folder. Refused when one of the folders on the way is a link: what it leads to is not
    /// the folder's own. A link at the end is removed itself.
    RemoveIn { folder: String, path: String },
    /// Of these paths below a folder, those that are really in it: no folder on the way is a link. `Vec<String>`
    Own { folder: String, paths: Vec<String> },
    /// Everything in a folder but `keep`.
    Empty { path: String, keep: String },
    /// A folder, only if nothing is in it.
    Prune { path: String },
    CreateFolder { path: String },
    /// In kB; None when it is not there. `Option<u64>`
    Size { path: String },
    /// The end of a text file, at most `max` bytes. `Option<String>`
    Tail { path: String, max: u64 },
    /// What is in a folder. `Vec<String>`
    Names { path: String },
    /// A new empty folder, for the caller to remove. `String`
    Temp,
    /// Where UanOps keeps its data there. `String`
    Data,
    /// The complete path of a program, given by name or by path. `Option<String>`
    Which { name: String },
    /// The folders below this one that have a package.json, and whether there may be more. A project's own folders are not
    /// looked into: what is in there is part of it. `(Vec<String>, bool)`
    Projects { path: String },
    /// The packages of a workspace: the folders below this one that its package.json or pnpm-workspace.yaml names and that have
    /// a package.json, with forward slashes. `Vec<String>`
    Members { path: String },
    /// Every package below the node_modules of this folder: its name, version, and whether it runs something of its own when
    /// it is installed. Links are not followed. `Vec<(String, String, bool)>`
    Installed { path: String },
    /// The packages below this folder that run something of their own when they are installed, however the package manager
    /// keeps them, and what they run. Links are not followed. `Vec<Built>`
    Builds { path: String },
    /// Reads the environment anew, to find programs that were installed since. Answers nothing.
    Again,
    /// Folders where people keep their projects and that have some, most likely first. `Vec<String>`
    Usual,
    /// Ends everything that was started with this mark in its environment. For what a UanOps that was killed left running.
    EndMarked { mark: String },
    /// How busy the machine is. `Load`
    Load,
}

pub fn ask<T: DeserializeOwned>(host: &dyn Host, what: &Files) -> Result<T, String> {
    serde_json::from_value(host.files(what)?).map_err(|e| format!("unexpected answer about files: {e}"))
}
pub fn which(host: &dyn Host, name: impl Into<String>) -> Result<Option<String>, String> {
    ask(host, &Files::Which { name: name.into() })
}
pub fn remove(host: &dyn Host, path: impl Into<String>) -> Result<(), String> {
    ask(host, &Files::Remove { path: path.into() })
}
/// `path` is below `folder`, with forward slashes.
pub fn remove_in(host: &dyn Host, folder: impl Into<String>, path: impl Into<String>) -> Result<(), String> {
    ask(host, &Files::RemoveIn { folder: folder.into(), path: path.into() })
}
pub fn write(host: &dyn Host, path: impl Into<String>, text: impl Into<String>) -> Result<(), String> {
    ask(host, &Files::Write { path: path.into(), text: text.into() })
}

/// Children inherit it, also those that made a group of their own.
#[cfg(unix)]
fn end_marked(mark: &str) -> Result<(), String> {
    let us = std::process::id();
    for _ in 0..100 {
        let has = |pid: &u32| *pid != us && super::procs::has_in_environment(*pid, mark);
        let left: Vec<u32> = super::procs::pids().into_iter().filter(has).collect();
        if left.is_empty() {
            return Ok(());
        }
        for pid in left {
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    Err("what the interrupted update had started would not end".into())
}

impl LocalHost {
    pub(super) fn do_files(&self, what: &Files) -> Result<Value, String> {
        let told = |path: &str, r: std::io::Result<()>| r.map(|_| Value::Null).map_err(|e| format!("{path}: {e}"));
        match what {
            Files::Look { folder, names } => {
                let mut seen = Vec::new();
                for name in names {
                    let path = Path::new(folder).join(name);
                    let Ok(meta) = std::fs::metadata(&path) else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                    seen.push((name, at, sha1(&bytes)));
                }
                Ok(json!(seen))
            }
            Files::Write { path, text } => told(path, Path::new(path).parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(path, text))),
            Files::Sha256 { path } => std::fs::read(path).map(|b| json!(sha256(&b))).map_err(|e| format!("{path}: {e}")),
            Files::Remove { path } => told(path, gone(Path::new(path))),
            Files::RemoveIn { folder, path } => {
                let at = own(Path::new(folder), path).map_err(|e| format!("{e}, so nothing in it was removed"))?;
                told(path, gone(&at))
            }
            Files::Own { folder, paths } => Ok(json!(paths.iter().filter(|p| own(Path::new(folder), p).is_ok()).collect::<Vec<_>>())),
            Files::Empty { path, keep } => told(path, std::fs::read_dir(path).and_then(|all| {
                all.filter(|e| !e.as_ref().is_ok_and(|e| e.file_name() == keep.as_str())).try_for_each(|e| gone(&e?.path()))
            })),
            Files::Prune { path } => {
                // Refused when something is in it, which is the point.
                let _ = std::fs::remove_dir(path);
                Ok(Value::Null)
            }
            Files::CreateFolder { path } => told(path, std::fs::create_dir_all(path)),
            Files::Size { path } => Ok(json!(std::fs::symlink_metadata(path).ok().map(|_| size(Path::new(path)).div_ceil(1024)))),
            Files::Tail { path, max } => match super::local::tail(Path::new(path), *max) {
                Ok(t) => Ok(json!(t)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
                Err(e) => Err(format!("{path}: {e}")),
            },
            Files::EndMarked { mark } => {
                #[cfg(unix)]
                end_marked(mark)?;
                // On Windows it ended together with UanOps: see `Job::with_us`.
                #[cfg(windows)]
                let _ = mark;
                Ok(Value::Null)
            }
            Files::Names { path } => {
                let all = std::fs::read_dir(path).map_err(|e| format!("{path}: {e}"))?;
                Ok(json!(all.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()))
            }
            Files::Temp => {
                let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
                static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("uanops-{}-{n}-{nanos}", std::process::id()));
                #[cfg_attr(windows, allow(unused_mut))]
                let mut new = std::fs::DirBuilder::new();
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
                // Not `create_dir_all`: a folder somebody else made there is refused.
                new.create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(json!(path.display().to_string()))
            }
            Files::Data => Ok(json!(self.dir()?.display().to_string())),
            Files::Projects { path } => Ok(json!(projects(Path::new(path), 500, 20_000, Duration::from_secs(25)).map_err(|e| format!("{path}: {e}"))?)),
            Files::Members { path } => Ok(json!(members(Path::new(path)))),
            Files::Installed { path } => Ok(json!(installed(&Path::new(path).join("node_modules")))),
            Files::Builds { path } => {
                let root = Path::new(path);
                let below = |f: PathBuf| -> Vec<PathBuf> { std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path().join("node_modules")).collect() };
                // Yarn keeps those in folders that are all called `package`.
                let stored = below(root.join("node_modules/.store")).into_iter().filter_map(|f| f.parent().map(Path::to_path_buf));
                let mut out = walk(root, [root.join("node_modules")].into_iter().chain(below(root.join("node_modules/.pnpm"))).chain(below(root.join(".yarn/unplugged"))).chain(stored).collect());
                out.retain(|b| !b.runs.is_empty());
                Ok(json!(out))
            }
            Files::Again => {
                super::local::read_env_again();
                Ok(Value::Null)
            }
            Files::Usual => Ok(json!(usual())),
            Files::Load => Ok(json!(super::load::now()?)),
            Files::Which { name } => Ok(json!(super::local::find(name, &super::local::login_path()).map(|p| p.display().to_string()))),
        }
    }
}

/// The complete path of something below a folder. Err when a folder on the way is a link, or the path leads out of it.
fn own(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.iter().any(|p| ["", ".", ".."].contains(p) || foreign(p)) {
        return Err(format!("{path} is not a path below {}", folder.display()));
    }
    let mut at = folder.to_path_buf();
    for (n, part) in parts.iter().enumerate() {
        at.push(part);
        // On Windows this holds for junctions too.
        if n + 1 < parts.len() && std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
            return Err(format!("{} is a link to another folder", at.display()));
        }
    }
    Ok(at)
}
/// On Windows `..\\x` and `C:` are more than a name.
fn foreign(name: &str) -> bool {
    cfg!(windows) && name.contains(['\\', ':'])
}

pub(super) fn gone(path: &Path) -> std::io::Result<()> {
    let once = || match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        // A link to a folder is a folder on Windows and a file elsewhere.
        Ok(_) => std::fs::remove_file(path).or_else(|e| std::fs::remove_dir(path).map_err(|_| e)),
    };
    // On Windows a virus scanner or indexer can hold a new file for a moment.
    let mut tries = if cfg!(windows) { 5 } else { 0 };
    loop {
        let r = once();
        if r.is_ok() || tries == 0 {
            return r;
        }
        tries -= 1;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// How far below the folder a project can be.
const DEEP: usize = 4;

/// Level by level, so that what is left out when it takes too long is what lies deepest. Links are not followed.
fn projects(root: &Path, most: usize, folders: usize, limit: Duration) -> std::io::Result<(Vec<String>, bool)> {
    let end = Instant::now() + limit;
    let below = |all: std::fs::ReadDir| {
        let mut all: Vec<PathBuf> = all.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with(['.', '$']) && !["node_modules", "bower_components", "vendor", "target", "dist", "build", "out", "AppData"].contains(&&*name)
        }).map(|e| e.path()).collect();
        all.sort();
        all
    };
    let (mut found, mut looked) = (Vec::new(), 0);
    let mut level = below(std::fs::read_dir(root)?);
    for _ in 0..DEEP {
        let mut next = Vec::new();
        for f in level {
            if found.len() == most || looked == folders || Instant::now() > end {
                found.sort();
                return Ok((found, true));
            }
            looked += 1;
            if f.join("package.json").is_file() {
                found.push(f.display().to_string());
            } else if let Ok(all) = std::fs::read_dir(&f) {
                next.extend(below(all));
            }
        }
        level = next;
    }
    found.sort();
    Ok((found, false))
}

fn members(root: &Path) -> Vec<String> {
    let there = |f: &str| root.join(f).is_file();
    let yaml = std::fs::read_to_string(root.join("pnpm-workspace.yaml")).unwrap_or_default();
    let mut named = listed(&yaml);
    // pnpm does not look at what package.json says about this.
    if named.is_empty() && (!there("pnpm-lock.yaml") || ["package-lock.json", "yarn.lock", "bun.lock", "bun.lockb"].iter().any(|f| there(f))) {
        let pkg: Value = std::fs::read(root.join("package.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        named = pkg["workspaces"].as_array().or(pkg["workspaces"]["packages"].as_array()).into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
    }
    let all: Vec<String> = named.iter().flat_map(|p| braces(p)).collect();
    let (not, yes): (Vec<&str>, Vec<&str>) = all.iter().map(String::as_str).partition(|p| p.starts_with('!'));
    let parts = |p: &str| -> Vec<String> { p.trim_start_matches('!').split('/').filter(|s| !s.is_empty() && *s != ".").map(String::from).collect() };
    let mut found = std::collections::BTreeSet::new();
    let mut left = 20_000;
    for p in yes.into_iter().map(parts).filter(|p| !p.is_empty() && !p.iter().any(|s| s == ".." || foreign(s))) {
        search(root, "", &p, &mut left, &mut found);
    }
    let not: Vec<Vec<String>> = not.into_iter().map(parts).collect();
    found.into_iter().filter(|f| !not.iter().any(|n| fits(n, &f.split('/').collect::<Vec<_>>()))).collect()
}
/// What stands under `packages:`, or behind it in brackets.
fn listed(yaml: &str) -> Vec<String> {
    let bare = |s: &str| s.split(" #").next().unwrap_or(s).trim().trim_matches(['"', '\'']).to_string();
    let mut lines = yaml.lines().skip_while(|l| !l.starts_with("packages:"));
    let first = lines.next().and_then(|l| l.split_once('[')).map_or("", |x| x.1).split(']').next().unwrap_or_default();
    let below = lines.take_while(|l| l.is_empty() || l.starts_with([' ', '\t', '-', '#'])).filter_map(|l| l.trim().strip_prefix('-')).map(bare);
    first.split(',').map(bare).chain(below).filter(|p| !p.is_empty()).collect()
}
/// `a/{b,c}` is `a/b` and `a/c`.
fn braces(p: &str) -> Vec<String> {
    match p.split_once('{').and_then(|(a, r)| r.split_once('}').map(|(b, c)| (a, b, c))) {
        Some((a, b, c)) => b.split(',').flat_map(|b| braces(&format!("{a}{b}{c}"))).collect(),
        None => vec![p.into()],
    }
}
/// One name against a pattern with `*` and `?`.
fn alike(p: &[u8], name: &[u8]) -> bool {
    match p.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|i| alike(rest, &name[i..])),
        Some((c, rest)) => name.split_first().is_some_and(|(n, more)| (c == n || *c == b'?') && alike(rest, more)),
    }
}
fn fits(p: &[String], path: &[&str]) -> bool {
    match p.split_first() {
        None => path.is_empty(),
        Some((s, rest)) if s == "**" => (0..=path.len()).any(|i| fits(rest, &path[i..])),
        Some((s, rest)) => path.split_first().is_some_and(|(n, more)| alike(s.as_bytes(), n.as_bytes()) && fits(rest, more)),
    }
}
/// `left` is how many folders may still be looked into.
fn search(dir: &Path, name: &str, p: &[String], left: &mut usize, found: &mut std::collections::BTreeSet<String>) {
    let Some((first, rest)) = p.split_first() else {
        if !name.is_empty() && dir.join("package.json").is_file() {
            found.insert(name.into());
        }
        return;
    };
    let under = |n: &str| if name.is_empty() { n.to_string() } else { format!("{name}/{n}") };
    if !first.contains(['*', '?']) {
        return search(&dir.join(first), &under(first), rest, left, found);
    }
    if first == "**" {
        search(dir, name, rest, left, found);
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        let n = e.file_name().to_string_lossy().into_owned();
        if *left == 0 || n.starts_with('.') || n == "node_modules" {
            continue;
        }
        if first == "**" {
            *left -= 1;
            search(&e.path(), &under(&n), p, left, found);
        } else if alike(first.as_bytes(), n.as_bytes()) {
            *left -= 1;
            search(&e.path(), &under(&n), rest, left, found);
        }
    }
}

fn installed(modules: &Path) -> Vec<(String, String, bool)> {
    let mut out: Vec<_> = walk(modules, vec![modules.to_path_buf()]).into_iter().map(|b| (b.name, b.version, !b.runs.is_empty())).collect();
    out.sort();
    out.dedup();
    out
}
/// Every package in these node_modules folders, with its install scripts.
fn walk(root: &Path, mut todo: Vec<PathBuf>) -> Vec<Built> {
    let below = |f: &Path| -> Vec<PathBuf> { std::fs::read_dir(f).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() };
    let mut out = Vec::new();
    // Bun can keep every package in a folder of its own, with links between them.
    todo.extend(todo.clone().iter().flat_map(|m| below(&m.join(".bun"))).map(|f| f.join("node_modules")));
    while let Some(f) = todo.pop() {
        for p in below(&f) {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            for p in if name.starts_with('@') { below(&p) } else { vec![p.clone()] } {
                let about: Value = std::fs::read(p.join("package.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
                if let (Some(name), Some(version)) = (about["name"].as_str(), about["version"].as_str()) {
                    let mut runs: Vec<String> = ["preinstall", "install", "postinstall"].iter().filter_map(|s| Some(format!("{s}: {}", about["scripts"][*s].as_str()?))).collect();
                    // npm does this by itself, unless one of the first two is there.
                    if p.join("binding.gyp").is_file() && about["gypfile"] != false && !["preinstall", "install"].iter().any(|s| about["scripts"][*s].is_string()) {
                        runs.insert(0, "install: node-gyp rebuild".into());
                    }
                    let folder = p.strip_prefix(root).unwrap_or(&p).components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                    out.push(Built { folder, name: name.to_string(), version: version.to_string(), runs: runs.join("; ") });
                }
                todo.push(p.join("node_modules"));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn usual() -> Vec<String> {
    const NAMES: [&str; 16] = ["Projects", "projects", "Code", "code", "dev", "Development", "src", "source/repos", "repos", "git", "github", "Documents/GitHub", "workspace", "work", "www", "Sites"];
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    // `components` gives them the slashes of this system.
    let mut all: Vec<PathBuf> = home.iter().flat_map(|h| NAMES.iter().map(|n| h.join(n).components().collect())).collect();
    if cfg!(windows) {
        all.extend([r"C:\Projects", r"C:\Code", r"C:\dev", r"C:\src", r"D:\Projects", r"D:\Code", r"D:\dev"].map(PathBuf::from));
    }
    // `Projects` and `projects` can be one folder.
    let mut seen = std::collections::HashSet::new();
    all.into_iter().filter(|f| std::fs::canonicalize(f).is_ok_and(|real| seen.insert(real)))
        .filter(|f| projects(f, 1, 2000, Duration::from_secs(2)).is_ok_and(|(found, _)| !found.is_empty()))
        .map(|f| f.display().to_string()).collect()
}

/// Links are not followed.
fn size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| size(&e.path())).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// To tell whether a download is what it should be.
fn sha256(data: &[u8]) -> String {
    let mut s = Sha256::new();
    s.add(data);
    s.done()
}

/// SHA-256 of something that comes in parts, such as a file too large for memory.
pub(super) struct Sha256 {
    h: [u32; 8],
    k: &'static [u32],
    left: Vec<u8>,
    len: u64,
}
impl Sha256 {
    pub(super) fn new() -> Self {
        static START: std::sync::OnceLock<([u32; 8], Vec<u32>)> = std::sync::OnceLock::new();
        let (h, k) = START.get_or_init(|| {
            // The first 32 bits of the fractions of the square and cube roots of the first primes.
            let primes: Vec<u64> = (2..312u64).filter(|n| (2..*n).take_while(|d| d * d <= *n).all(|d| n % d != 0)).collect();
            let root = |n: u64, power: u32| {
                // floor(root(n) * 2^32), by halving.
                let big = (n as u128) << (32 * power);
                let (mut lo, mut hi) = (0u128, 1u128 << 38);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    let fits = if power == 2 { mid * mid <= big } else { mid.checked_mul(mid).and_then(|m| m.checked_mul(mid)).is_some_and(|m| m <= big) };
                    if fits { lo = mid } else { hi = mid }
                }
                lo as u32
            };
            let h: Vec<u32> = primes[..8].iter().map(|&n| root(n, 2)).collect();
            (h.try_into().unwrap(), primes.iter().map(|&n| root(n, 3)).collect())
        });
        Self { h: *h, k, left: Vec::new(), len: 0 }
    }
    pub(super) fn add(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.left.is_empty() {
            let n = data.len().min(64 - self.left.len());
            self.left.extend(&data[..n]);
            data = &data[n..];
            if self.left.len() < 64 {
                return;
            }
            let full = std::mem::take(&mut self.left);
            self.blocks(&full);
        }
        let whole = data.len() / 64 * 64;
        self.blocks(&data[..whole]);
        self.left.extend(&data[whole..]);
    }
    fn blocks(&mut self, data: &[u8]) {
        for block in data.as_chunks::<64>().0 {
            let mut w = [0u32; 64];
            for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
                *w = u32::from_be_bytes(*b);
            }
            for i in 16..64 {
                let (a, b) = (w[i - 15], w[i - 2]);
                let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
                let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let mut v = self.h;
            for (k, w) in self.k.iter().zip(w) {
                let [a, b, c, d, e, f, g, last] = v;
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let t1 = last.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(*k).wrapping_add(w);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
                // Written out: moving the array along calls the memmove of the system for every step, which is slow in the helper for WSL.
                v = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
            }
            for (h, x) in self.h.iter_mut().zip(v) {
                *h = h.wrapping_add(x);
            }
        }
    }
    pub(super) fn done(mut self) -> String {
        let mut end = std::mem::take(&mut self.left);
        end.push(0x80);
        while end.len() % 64 != 56 {
            end.push(0);
        }
        end.extend((self.len * 8).to_be_bytes());
        self.blocks(&end);
        self.h.iter().map(|x| format!("{x:08x}")).collect()
    }
}

/// Only tells files apart; nothing here relies on it being hard to forge.
fn sha1(data: &[u8]) -> String {
    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let mut end = data[data.len() / 64 * 64..].to_vec();
    end.push(0x80);
    while end.len() % 64 != 56 {
        end.push(0);
    }
    end.extend((data.len() as u64 * 8).to_be_bytes());
    for block in data.as_chunks::<64>().0.iter().chain(end.as_chunks::<64>().0) {
        let mut w = [0u32; 80];
        for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *w = u32::from_be_bytes(*b);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, x) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(x);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::store::TempDir;

    /// Run by the next one, as a program whose environment a Mac shows. It hides that of its own, such as `sleep`.
    #[test]
    #[ignore]
    fn sleeps() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    #[cfg(unix)]
    fn ends_what_carries_a_mark_and_nothing_else() {
        let start = |mark: &str| {
            // Its own child gets a group of its own, as npm's scripts can.
            let mut c = std::process::Command::new("sh");
            c.args(["-c", r#"perl -MPOSIX -e 'setsid; exec @ARGV' "$0" --ignored --exact host::files::tests::sleeps > /dev/null 2>&1 & echo $!; wait"#]).arg(std::env::current_exe().unwrap()).env("UANOPS_TEST_MARK", mark).stdout(std::process::Stdio::piped());
            let mut c = c.spawn().unwrap();
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(c.stdout.take().unwrap()), &mut line).unwrap();
            (c, line.trim().parse::<i32>().unwrap())
        };
        let me = std::process::id();
        let ((mut a, a2), (mut b, b2)) = (start(&format!("{me}/app")), start(&format!("{me}/app-2")));
        ask::<()>(&LocalHost::new(), &Files::EndMarked { mark: format!("UANOPS_TEST_MARK={me}/app") }).unwrap();
        a.wait().unwrap();
        let runs = |pid: i32| crate::host::procs::one(pid as u32).is_some();
        assert!(!runs(a2) && runs(b2) && b.try_wait().unwrap().is_none());
        unsafe { libc::kill(b2, libc::SIGKILL) };
        b.wait().unwrap();
    }

    #[test]
    fn finds_the_packages_of_a_workspace() {
        let tmp = crate::store::TempDir::new();
        for f in ["apps/web", "apps/api", "apps/api/node_modules/dep", "apps/.cache", "packages/ui", "packages/ui/test/fixture", "packages/deep/er", "tools/cli", "tools/gen", "docs"] {
            std::fs::create_dir_all(tmp.0.join(f)).unwrap();
            std::fs::write(tmp.0.join(f).join("package.json"), "{}").unwrap();
        }
        std::fs::create_dir_all(tmp.0.join("apps/empty")).unwrap();
        let named = |json: &str| { std::fs::write(tmp.0.join("package.json"), format!("{{\"workspaces\":{json}}}")).unwrap(); members(&tmp.0) };
        assert_eq!(named(r#"["apps/*", "./docs/"]"#), ["apps/api", "apps/web", "docs"]);
        assert_eq!(named(r#"{"packages":["packages/**","!**/test/**"]}"#), ["packages/deep/er", "packages/ui"]);
        assert_eq!(named(r#"["tools/{cli,gen}","apps/w?b","../other","gone"]"#), ["apps/web", "tools/cli", "tools/gen"]);
        assert_eq!(named("null"), [""; 0]);
        // pnpm has its own list, and no other counts.
        std::fs::write(tmp.0.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(named(r#"["apps/*"]"#), [""; 0]);
        for yaml in ["packages:\n  # all\n  - 'apps/*' # both\n\n  - \"!apps/api\"\ncatalog:\n  - no\n", "packages: ['apps/*', '!apps/api']\n", "packages:\n- apps/web\n"] {
            std::fs::write(tmp.0.join("pnpm-workspace.yaml"), yaml).unwrap();
            assert_eq!(members(&tmp.0), ["apps/web"], "{yaml}");
        }
    }

    #[test]
    fn hashes_as_sha256sum_does() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        assert_eq!(sha256(&[b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
    #[test]
    fn hashes_as_sha1sum_does() {
        assert_eq!(sha1(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1(&[b'a'; 1_000_000]), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
        assert_eq!(sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn removing_stays_inside_the_folder() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let at = |s: &str| tmp.0.join(s).display().to_string();
        write(&host, at("kept/file"), "mine").unwrap();
        write(&host, at("nm/a/b/c"), "x").unwrap();
        write(&host, at("nm/.mark"), "").unwrap();
        std::os::unix::fs::symlink(at("kept"), at("nm/link")).unwrap();
        ask::<()>(&host, &Files::Empty { path: at("nm"), keep: ".mark".into() }).unwrap();
        assert_eq!(ask::<Vec<String>>(&host, &Files::Names { path: at("nm") }).unwrap(), [".mark"]);
        assert_eq!(host.read_file(&at("kept/file")).unwrap(), "mine", "followed a link");
        std::os::unix::fs::symlink(at("kept"), at("nm/.next")).unwrap();
        assert!(remove_in(&host, at("nm"), ".next/file").unwrap_err().contains("is a link"));
        assert!(remove_in(&host, at("nm"), "../kept/file").is_err());
        let both = ask::<Vec<String>>(&host, &Files::Own { folder: at("nm"), paths: vec![".next/file".into(), ".next".into(), "a, b/c".into(), "a/../../kept".into()] }).unwrap();
        assert_eq!(both, [".next", "a, b/c"]);
        remove_in(&host, at("nm"), ".next").unwrap();
        remove_in(&host, at("nm"), "not/there").unwrap();
        assert_eq!(host.read_file(&at("kept/file")).unwrap(), "mine", "removed through a link");
        ask::<()>(&host, &Files::Prune { path: at("nm") }).unwrap();
        assert!(host.is_dir(&at("nm")).unwrap(), "it was not empty");
        remove(&host, at("nm")).unwrap();
        remove(&host, at("nm")).unwrap();
        assert_eq!(ask::<Option<u64>>(&host, &Files::Size { path: at("nm") }).unwrap(), None);
        assert_eq!(ask::<Option<u64>>(&host, &Files::Size { path: at("kept") }).unwrap(), Some(1));
        assert_eq!(which(&host, at("kept/file")).unwrap(), None, "not a program");
        assert!(which(&host, "sh").unwrap().unwrap().ends_with("/sh"));
        let t: String = ask(&host, &Files::Temp).unwrap();
        assert!(host.is_dir(&t).unwrap());
        remove(&host, t).unwrap();
    }

    #[test]
    fn finds_projects_but_not_what_is_inside_them() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let at = |s: &str| tmp.0.join(s).display().to_string();
        for f in ["b/package.json", "a/deep/er/package.json", "b/packages/ui/package.json", "node_modules/x/package.json", ".cache/y/package.json", "empty/readme", "1/2/3/4/5/package.json"] {
            write(&host, at(f), "{}").unwrap();
        }
        std::os::unix::fs::symlink(at("b"), at("again")).unwrap();
        let (found, more): (Vec<String>, bool) = ask(&host, &Files::Projects { path: at("") }).unwrap();
        assert_eq!((found, more), (vec![at("a/deep/er"), at("b")], false));
        assert_eq!(projects(&tmp.0, 1, 100, Duration::from_secs(5)).unwrap(), (vec![at("b")], true));
        assert!(ask::<(Vec<String>, bool)>(&host, &Files::Projects { path: at("nowhere") }).is_err());
    }
}
