//! Everything UanOps saves goes through [`Store`]. The format is still an open decision, so nothing else may assume files.
use crate::archive::Archived;
use crate::events::Event;
use crate::notices::Notices;
use crate::packages::Scan;
use crate::patch::Patch;
use crate::schedule::Memory;
use crate::registry::Registry;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

pub trait Store: Send + Sync {
    /// An empty registry when nothing was saved yet; an error, never an empty list, when saved data cannot be read.
    fn load_registry(&self) -> Result<Registry, String>;
    fn save_registry(&self, r: &Registry) -> Result<(), String>;
    /// Loads, changes and saves in one step, so the window and a command cannot undo each other. Saves nothing on Err.
    fn change_registry(&self, f: &mut dyn FnMut(&mut Registry) -> Result<(), String>) -> Result<(), String>;
    /// The defaults when nothing was chosen yet; an error when the file cannot be read, as a scanner may be off in it.
    fn load_settings(&self) -> Result<Settings, String>;
    /// As [`Store::change_registry`].
    fn change_settings(&self, f: &mut dyn FnMut(&mut Settings) -> Result<(), String>) -> Result<(), String>;
    /// An error when it cannot be read: it may be the only place that says where the last copy of a project is.
    fn load_archives(&self) -> Result<Vec<Archived>, String>;
    /// As [`Store::change_registry`].
    fn change_archives(&self, f: &mut dyn FnMut(&mut Vec<Archived>) -> Result<(), String>) -> Result<(), String>;
    fn load_notices(&self) -> Result<Notices, String>;
    fn change_notices(&self, f: &mut dyn FnMut(&mut Notices)) -> Result<(), String>;
    /// None when there is none or it cannot be read: a scan can always be made again.
    fn load_scan(&self, id: &str) -> Option<Scan>;
    fn save_scan(&self, id: &str, s: &Scan) -> Result<(), String>;
    /// The updates applied to a project, newest first. These cannot be made again, so unreadable is an error.
    fn load_patches(&self, id: &str) -> Result<Vec<Patch>, String>;
    fn save_patches(&self, id: &str, p: &[Patch]) -> Result<(), String>;
    /// Held while a project's packages are being changed; None while someone else holds it. Closing UanOps lets go of it.
    fn lock_patches(&self, id: &str) -> Result<Option<Lock>, String>;
    /// Adds lines to the record a tool keeps of a project. The oldest are dropped in time.
    fn add_record(&self, tool: &str, project: &str, lines: &str) -> Result<(), String>;
    /// Oldest first; empty when there is none.
    fn load_record(&self, tool: &str, project: &str) -> Result<String, String>;
    fn load_schedule(&self) -> Result<Memory, String>;
    fn save_schedule(&self, m: &Memory) -> Result<(), String>;
    /// Held by whoever does what is due, for as long as it may do so; None while someone else holds it.
    fn lock_schedule(&self) -> Result<Option<Lock>, String>;
    fn add_event(&self, e: &Event) -> Result<(), String>;
    /// Newest first; the oldest are dropped in time.
    fn events(&self) -> Vec<Event>;
    /// Another number after every new event, without reading them.
    fn events_stamp(&self) -> u64;
}

#[derive(Default, Serialize, Deserialize)]
struct Archives {
    archives: Vec<Archived>,
}

pub struct Lock(std::fs::File);
impl Drop for Lock {
    /// Closing the file is not enough: a command being started at this moment has a copy of it, and would keep the lock.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

const SCHEMA: u32 = 1;
/// Raise when scans change meaning; older ones are then made again.
const SCAN_SCHEMA: u32 = 9;
/// The activity is kept in two files of at most this size.
const EVENTS_BYTES: u64 = 1 << 20;
/// The same for what a tool records of one project.
const RECORD_BYTES: u64 = 4 << 20;

#[derive(Serialize, Deserialize)]
struct Versioned<T> {
    schema: u32,
    #[serde(flatten)]
    data: T,
}

/// One JSON file per concern in the data folder.
pub struct JsonStore {
    dir: PathBuf,
}

impl JsonStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    /// How the window was left. It is only a convenience, so a file that cannot be read is as good as none.
    pub fn load_window<T: serde::de::DeserializeOwned>(&self, what: &str) -> Option<T> {
        let text = std::fs::read_to_string(self.dir.join("window.json")).ok()?;
        serde_json::from_value(serde_json::from_str::<serde_json::Value>(&text).ok()?.get(what)?.clone()).ok()
    }
    pub fn save_window(&self, what: &str, value: &impl serde::Serialize) -> Result<(), String> {
        // Several threads keep something here.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let path = self.dir.join("window.json");
        let mut all: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        all.insert(what.into(), serde_json::to_value(value).map_err(|e| e.to_string())?);
        write_atomic(&path, &serde_json::to_vec_pretty(&all).unwrap()).map_err(|e| format!("could not write {}: {e}", path.display()))
    }
    fn read<T: serde::de::DeserializeOwned + Default>(&self, file: &str) -> Result<T, String> {
        let path = self.dir.join(file);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
    fn write(&self, file: &str, data: &impl Serialize) -> Result<(), String> {
        let path = self.dir.join(file);
        let mut text = serde_json::to_string_pretty(&Versioned { schema: SCHEMA, data }).unwrap();
        text.push('\n');
        std::fs::create_dir_all(&self.dir)
            .and_then(|_| write_atomic(&path, text.as_bytes()))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
    fn lock(&self, file: &str) -> Result<Lock, String> {
        let path = self.dir.join(file);
        std::fs::create_dir_all(&self.dir)
            .and_then(|_| std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path))
            .and_then(|f| f.lock().map(|_| Lock(f)))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
    /// Ids are free text, so anything that could mean something in a path is spelled out.
    fn file(&self, folder: &str, id: &str) -> PathBuf {
        let name: String = id.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_-".contains(&b) { (b as char).to_string() } else { format!("%{b:02x}") }).collect();
        self.dir.join(folder).join(name + ".json")
    }
    /// What a tool recorded about a project, and UanOps about its changes.
    pub fn record(&self, tool: &str, project: &str) -> PathBuf {
        self.file(&format!("records/{tool}"), project).with_extension("ndjson")
    }
}

/// `UANOPS_DATA_DIR`, else `%APPDATA%\UanOps` on Windows and `~/.local/share/uanops` elsewhere.
pub fn data_dir() -> Result<PathBuf, String> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("UANOPS_DATA_DIR") {
        // A relative one, such as a Windows path seen from Linux, would scatter data over whatever folder is current.
        return if d.is_absolute() { Ok(d) } else { Err(format!("UANOPS_DATA_DIR must be a full path, not {}", d.display())) };
    }
    if cfg!(windows) {
        return var("APPDATA").map(|d| usual(&d, crate::NAME, crate::FORMER_NAME)).ok_or_else(|| "APPDATA is not set".into());
    }
    if cfg!(target_os = "macos") {
        return var("HOME").map(|h| usual(&h.join("Library/Application Support"), crate::NAME, crate::FORMER_NAME)).ok_or_else(|| "HOME is not set".into());
    }
    var("XDG_DATA_HOME")
        .or_else(|| var("HOME").map(|h| h.join(".local/share")))
        .map(|d| usual(&d, crate::SLUG, crate::FORMER_SLUG))
        .ok_or_else(|| "HOME is not set".into())
}
/// Settled once: workers keep the folder they started with, so it must not move under them.
fn usual(base: &Path, now: &str, former: &str) -> PathBuf {
    // Tests run as the person, and must not move what is theirs.
    if cfg!(test) {
        return base.join(now);
    }
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| taken_over(base, now, former)).clone()
}
/// The data folder in `base`, after moving there what was kept under the former name. Windows refuses while something in it is
/// open, such as the log of a running server: then the old one is used as it is, and the next start tries again.
fn taken_over(base: &Path, now: &str, former: &str) -> PathBuf {
    let (new, old) = (base.join(now), base.join(former));
    if !new.exists() && old.is_dir() && std::fs::rename(&old, &new).is_err() && !new.exists() {
        return old;
    }
    new
}

fn try_lock(path: PathBuf) -> Result<Option<Lock>, String> {
    let f = std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(Lock(f))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}

/// The data folder, when it is not the one this person's UanOps would use anyway.
pub fn other_dir() -> Option<PathBuf> {
    std::env::var_os("UANOPS_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Writes beside the target and renames, so a crash leaves the old file or the new one, never half of one.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let written = open.open(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    written.and_then(|_| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Reads a saved `registry.json`, here or from another machine.
pub fn parse_registry(text: &str) -> Result<Registry, String> {
    parse(text)
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    #[derive(Deserialize)]
    struct Head {
        schema: u32,
    }
    let head: Head = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if head.schema != SCHEMA {
        return Err(format!("written by a different UanOps (format {}, this one reads {SCHEMA})", head.schema));
    }
    serde_json::from_str::<Versioned<T>>(text).map(|v| v.data).map_err(|e| e.to_string())
}

#[derive(Serialize, Deserialize)]
struct Patches {
    patches: Vec<Patch>,
}

impl Store for JsonStore {
    fn add_event(&self, e: &Event) -> Result<(), String> {
        let path = self.dir.join("events.jsonl");
        let mut line = serde_json::to_vec(e).unwrap();
        line.push(b'\n');
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join("events.lock"))?;
            lock.lock()?;
            let _lock = Lock(lock);
            if std::fs::metadata(&path).is_ok_and(|m| m.len() + line.len() as u64 > EVENTS_BYTES) {
                std::fs::rename(&path, self.dir.join("events.old.jsonl"))?;
            }
            let mut open = std::fs::OpenOptions::new();
            open.append(true).create(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
            open.open(&path)?.write_all(&line)
        };
        write().map_err(|e| format!("{}: {e}", path.display()))
    }
    fn events(&self) -> Vec<Event> {
        let mut all: Vec<Event> = ["events.old.jsonl", "events.jsonl"].iter().filter_map(|f| std::fs::read_to_string(self.dir.join(f)).ok())
            .flat_map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect::<Vec<_>>()).collect();
        all.reverse();
        all
    }
    fn events_stamp(&self) -> u64 {
        std::fs::metadata(self.dir.join("events.jsonl")).map_or(0, |m| m.len())
    }
    fn load_patches(&self, id: &str) -> Result<Vec<Patch>, String> {
        let path = self.file("patches", id);
        let bad = |e: String| format!("{}: {e}", path.display());
        match std::fs::read_to_string(&path) {
            Ok(t) => {
                let v: Versioned<Patches> = serde_json::from_str(&t).map_err(|e| bad(e.to_string()))?;
                if v.schema == SCHEMA { Ok(v.data.patches) } else { Err(bad("written by a different UanOps".into())) }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(bad(e.to_string())),
        }
    }
    fn save_patches(&self, id: &str, p: &[Patch]) -> Result<(), String> {
        let path = self.file("patches", id);
        std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| write_atomic(&path, &serde_json::to_vec(&Versioned { schema: SCHEMA, data: Patches { patches: p.to_vec() } }).unwrap()))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
    fn add_record(&self, tool: &str, project: &str, lines: &str) -> Result<(), String> {
        let path = self.record(tool, project);
        let lines = lines.trim();
        if lines.is_empty() {
            return Ok(());
        }
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
            lock.lock()?;
            let _lock = Lock(lock);
            if std::fs::metadata(&path).is_ok_and(|m| m.len() + lines.len() as u64 > RECORD_BYTES) {
                std::fs::rename(&path, path.with_extension("old.ndjson"))?;
            }
            let mut open = std::fs::OpenOptions::new();
            open.append(true).create(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
            open.open(&path)?.write_all(format!("{lines}\n").as_bytes())
        };
        write().map_err(|e| format!("{}: {e}", path.display()))
    }
    fn load_record(&self, tool: &str, project: &str) -> Result<String, String> {
        let path = self.record(tool, project);
        let mut all = String::new();
        for p in [path.with_extension("old.ndjson"), path] {
            match std::fs::read_to_string(&p) {
                Ok(t) => all += &t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", p.display())),
            }
        }
        Ok(all)
    }
    fn load_schedule(&self) -> Result<Memory, String> {
        self.read("schedule.json")
    }
    fn save_schedule(&self, m: &Memory) -> Result<(), String> {
        self.write("schedule.json", m)
    }
    fn lock_schedule(&self) -> Result<Option<Lock>, String> {
        try_lock(self.dir.join("schedule.lock"))
    }
    fn lock_patches(&self, id: &str) -> Result<Option<Lock>, String> {
        try_lock(self.file("patches", id).with_extension("lock"))
    }
    fn load_scan(&self, id: &str) -> Option<Scan> {
        let v: Versioned<Scan> = serde_json::from_str(&std::fs::read_to_string(self.file("cache/packages", id)).ok()?).ok()?;
        (v.schema == SCAN_SCHEMA).then_some(v.data)
    }
    fn save_scan(&self, id: &str, s: &Scan) -> Result<(), String> {
        let path = self.file("cache/packages", id);
        std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| write_atomic(&path, &serde_json::to_vec(&Versioned { schema: SCAN_SCHEMA, data: s }).unwrap()))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    fn change_registry(&self, f: &mut dyn FnMut(&mut Registry) -> Result<(), String>) -> Result<(), String> {
        let _lock = self.lock("registry.lock")?;
        let mut r = self.load_registry()?;
        f(&mut r)?;
        self.save_registry(&r)
    }

    fn load_settings(&self) -> Result<Settings, String> {
        self.read("settings.json")
    }

    fn change_settings(&self, f: &mut dyn FnMut(&mut Settings) -> Result<(), String>) -> Result<(), String> {
        let _lock = self.lock("settings.lock")?;
        let mut s = self.load_settings()?;
        f(&mut s)?;
        self.write("settings.json", &s)
    }

    fn load_archives(&self) -> Result<Vec<Archived>, String> {
        Ok(self.read::<Archives>("archives.json")?.archives)
    }

    fn change_archives(&self, f: &mut dyn FnMut(&mut Vec<Archived>) -> Result<(), String>) -> Result<(), String> {
        let _lock = self.lock("archives.lock")?;
        let mut all: Archives = self.read("archives.json")?;
        f(&mut all.archives)?;
        self.write("archives.json", &all)
    }

    fn load_notices(&self) -> Result<Notices, String> {
        self.read("notices.json")
    }

    fn change_notices(&self, f: &mut dyn FnMut(&mut Notices)) -> Result<(), String> {
        let _lock = self.lock("notices.lock")?;
        let mut n = self.load_notices()?;
        f(&mut n);
        self.write("notices.json", &n)
    }

    fn load_registry(&self) -> Result<Registry, String> {
        self.read("registry.json")
    }

    fn save_registry(&self, r: &Registry) -> Result<(), String> {
        self.write("registry.json", r)
    }
}

/// A port nothing uses. Below those the system gives out by itself: one of those can be taken again before the test uses it.
/// Has a Mac's `sed -i` and `wc` do as those of Linux.
#[cfg(test)]
pub(crate) fn script(text: &str) -> String {
    let own = if cfg!(target_os = "macos") { "sed() { if [ \"$1\" = -i ]; then shift; command sed -i '' \"$@\"; else command sed \"$@\"; fi; }\nwc() { command wc \"$@\" | tr -d ' '; }\n" } else { "" };
    format!("{own}{text}")
}

/// Closes a port and waits until it is closed. A program that another test starts in that moment holds a copy of it until it runs.
#[cfg(test)]
pub(crate) fn let_go(l: std::net::TcpListener) {
    let at = l.local_addr().unwrap();
    drop(l);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    // Connecting to a free port can meet itself, as in `port_open`.
    while std::net::TcpStream::connect_timeout(&at, std::time::Duration::from_millis(300)).is_ok_and(|s| s.local_addr().ok() != s.peer_addr().ok()) {
        assert!(std::time::Instant::now() < end, "{at} stays open");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
pub(crate) fn free_port() -> u16 {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    loop {
        let n = std::process::id().wrapping_mul(97).wrapping_add(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let port = 20_000 + (n % 12_000) as u16;
        if let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", port)) {
            let_go(l);
            return port;
        }
    }
}

/// A folder under the system temp dir, removed on drop.
#[cfg(test)]
pub(crate) struct TempDir(pub PathBuf);
#[cfg(test)]
impl TempDir {
    pub fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("uanops-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{HostId, import};

    #[test]
    fn takes_over_the_folder_of_the_former_name_once() {
        let tmp = TempDir::new();
        let at = |p: &str| tmp.0.join(p);
        assert_eq!(taken_over(&tmp.0, "Now", "Former"), at("Now"));
        std::fs::create_dir_all(at("Former/run")).unwrap();
        std::fs::write(at("Former/registry.json"), "kept").unwrap();
        // Windows does not move a folder that something is open in.
        #[cfg(windows)]
        {
            let _open = std::fs::File::create(at("Former/run/log")).unwrap();
            assert_eq!(taken_over(&tmp.0, "Now", "Former"), at("Former"));
        }
        assert_eq!(taken_over(&tmp.0, "Now", "Former"), at("Now"));
        assert_eq!(std::fs::read_to_string(at("Now/registry.json")).unwrap(), "kept");
        assert!(!at("Former").exists());
        std::fs::create_dir_all(at("Former")).unwrap();
        assert_eq!(taken_over(&tmp.0, "Now", "Former"), at("Now"));
        assert!(at("Former").exists());
    }

    #[test]
    fn saves_and_loads_the_same_registry() {
        let tmp = TempDir::new();
        let store = JsonStore::new(tmp.0.join("new"));
        assert_eq!(store.load_registry().unwrap(), Registry::default());
        let mut r = Registry::default();
        import(r#"{"projects":[{"id":"a","name":"A","path":"/a","port":1,"category":"X"}]}"#, &HostId::Wsl("U".into()), &mut r).unwrap();
        store.save_registry(&r).unwrap();
        store.save_registry(&r).unwrap();
        assert_eq!(store.load_registry().unwrap(), r);
        assert_eq!(std::fs::read_dir(store.dir()).unwrap().count(), 1, "a temporary file was left behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_released_lock_is_free_even_while_a_command_holds_a_copy() {
        let tmp = TempDir::new();
        let store = JsonStore::new(&tmp.0);
        let lock = store.lock_patches("app").unwrap().unwrap();
        assert!(store.lock_patches("app").unwrap().is_none());
        let copy = lock.0.try_clone().unwrap();
        drop(lock);
        assert!(store.lock_patches("app").unwrap().is_some());
        drop(copy);
    }

    #[test]
    fn the_window_is_left_as_it_was() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        assert_eq!(d.load_window::<u32>("a"), None);
        d.save_window("a", &1).unwrap();
        d.save_window("b", &"x").unwrap();
        assert_eq!((d.load_window("a"), d.load_window("b")), (Some(1), Some("x".to_string())));
        std::fs::write(tmp.0.join("window.json"), "{").unwrap();
        assert_eq!(d.load_window::<u32>("a"), None);
        d.save_window("a", &2).unwrap();
        assert_eq!(d.load_window("a"), Some(2));
    }

    #[test]
    fn unreadable_data_is_an_error_not_an_empty_list() {
        let tmp = TempDir::new();
        let store = JsonStore::new(&tmp.0);
        for text in ["", "{ half", r#"{"schema":99,"categories":[],"projects":[]}"#] {
            std::fs::write(tmp.0.join("registry.json"), text).unwrap();
            assert!(store.load_registry().is_err(), "{text:?}");
        }
    }
}
