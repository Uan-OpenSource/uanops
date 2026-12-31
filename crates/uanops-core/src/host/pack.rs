//! One project in one `.tar.gz` or `.zip` that opens without UanOps, and back. The file may come from anywhere: unpacking takes
//! nothing it says for granted, and writes only into a new folder.
use super::Cancel;
use super::files::{Sha256, gone};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tar::{Archive, Builder, EntryType, Header};
use zip::{CompressionMethod, System, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Where the project is in the file, and what UanOps says about it.
const PROJECT: &str = "project";
const ABOUT: &str = "uanops-backup";
const LIST: &str = "uanops-backup/files.json";
/// Texts of UanOps are small. A file that claims otherwise is not one of its own.
const TEXT: u64 = 256 << 20;
/// No system has a longer path.
const LINK: u64 = 32 << 10;
/// For what comes between two entries: names, and the zeros at the end.
const NAMES: u64 = 4 << 20;

/// Paths are complete, those in `leave` below the folder, with forward slashes.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Pack {
    /// What a backup would hold. [`Weight`]
    Weigh { folder: String, leave: Vec<String> },
    /// `about` are texts of UanOps, by name. A `to` that ends with `.zip` becomes one, any other a `.tar.gz`. The file appears only when it is complete and was read back. [`Made`]
    Make { folder: String, leave: Vec<String>, about: Vec<(String, String)>, to: String },
    /// One of the texts, without reading the rest. `String`
    Read { file: String, name: String },
    /// Those of these files at the top of the project that are in it and are text. `BTreeMap<String, String>`
    Texts { file: String, names: Vec<String> },
    /// Compares every file in it with its checksum. [`Made`]
    Check { file: String },
    /// `to` must be new or empty. [`Unpacked`]
    Unpack { file: String, to: String },
    /// What in a folder is not exactly what the file holds, or is only there. `leave` as when it was made. With `all` also
    /// what is only in the file. `Vec<String>`
    Differs { file: String, folder: String, leave: Vec<String>, all: bool },
    /// Where these paths really are, without links. One that is not there stays as it is. `Vec<String>`
    Real { paths: Vec<String> },
    /// Gives a folder the name with [`ASIDE`] behind it, in one step or not at all.
    Aside { folder: String },
    /// Undoes that. `folder` is the first name in both. Fine when the folder has its name already, and nothing has the other.
    Back { folder: String },
    /// Of a file, in bytes; None when it is not there. `Option<u64>`
    Length { file: String },
    /// Deletes the folder that was set aside, without following links. One that is gone is fine.
    Clear { folder: String },
}
/// Behind the name of a folder that is being archived. Nothing without it is ever deleted by [`Pack::Clear`].
pub const ASIDE: &str = ".uanops-archiving";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Weight {
    pub files: u64,
    pub bytes: u64,
    /// Files with variables that are often secret, such as `.env.local`.
    pub env: Vec<String>,
    /// What a file cannot hold: sockets and devices.
    pub odd: Vec<String>,
    /// Links that lead out of the folder. Only where they lead is saved, and restoring leaves them out.
    pub out: Vec<String>,
    /// Folders in it that are really on another disk or elsewhere on this one. Deleting the project would empty them there.
    #[serde(default)]
    pub mounts: Vec<String>,
    /// Repositories further down whose commits are in another folder.
    pub apart: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub files: u64,
    /// Of the file itself.
    pub bytes: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unpacked {
    pub files: u64,
    /// Links that lead out of the project or that this system would not make, with where they led.
    pub links: Vec<String>,
    /// Folders in it, below the new one, that hold something called `.git`, whichever way that is written. Empty for the
    /// new folder itself.
    pub repos: Vec<String>,
}

/// A line of the list at the end of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Listed {
    path: String,
    size: u64,
    sha256: String,
    /// Of the last change, in seconds. A zip has no exact one of its own.
    #[serde(default)]
    time: u64,
    /// What it may be used for. Not in the lists of 0.1.33 and 0.1.34, which name only files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode: Option<u32>,
    /// Where a link leads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    folder: bool,
}

enum Kind {
    Folder,
    File,
    Link(String),
}
struct Found {
    path: String,
    at: PathBuf,
    kind: Kind,
    size: u64,
    time: SystemTime,
    mode: u32,
}

pub(super) fn pack(what: &Pack, cancel: &Cancel) -> Result<Value, String> {
    // Stopped in the middle of a file, reading that fails, which is not what the person wants to hear.
    done(what, cancel).map_err(|e| if cancel.is_set() { "cancelled".into() } else { e })
}
fn done(what: &Pack, cancel: &Cancel) -> Result<Value, String> {
    Ok(match what {
        Pack::Weigh { folder, leave } => json!(weigh(Path::new(folder), leave, cancel)?),
        Pack::Make { folder, leave, about, to } => json!(make(Path::new(folder), leave, about, Path::new(to), cancel)?),
        Pack::Read { file, name } => json!(text(Path::new(file), name)?),
        Pack::Texts { file, names } => {
            let mut out = BTreeMap::new();
            through(Path::new(file), cancel, &mut |path, kind, size, _, from| {
                if matches!(kind, Kind::File) && size <= TEXT && names.iter().any(|n| n == path) {
                    let mut all = Vec::new();
                    from.read_to_end(&mut all).map_err(bad)?;
                    if let Ok(t) = String::from_utf8(all) { out.insert(path.to_string(), t); }
                }
                Ok(())
            })?;
            json!(out)
        }
        Pack::Check { file } => json!(check(Path::new(file), cancel)?),
        Pack::Unpack { file, to } => json!(unpack(Path::new(file), Path::new(to), cancel)?),
        Pack::Differs { file, folder, leave, all } => json!(differs(Path::new(file), Path::new(folder), leave, *all, cancel)?),
        Pack::Real { paths } => json!(paths.iter().map(|p| Path::new(p).canonicalize().map_or(p.clone(), |r| r.display().to_string())).collect::<Vec<_>>()),
        Pack::Length { file } => match std::fs::metadata(file) {
            Ok(m) => json!(Some(m.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!(None::<u64>),
            Err(e) => return Err(says(Path::new(file))(e)),
        },
        Pack::Aside { folder } => json!(aside(folder)?),
        Pack::Back { folder } => json!(put_back(folder)?),
        Pack::Clear { folder } => json!(clear(&aside_of(folder))?),
    })
}

fn stopped(cancel: &Cancel) -> Result<(), String> {
    if cancel.is_set() { Err("cancelled".into()) } else { Ok(()) }
}
fn says(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Everything in a folder but `leave`, sorted, and what is neither a file, a folder nor a link. Links are not followed.
fn walk(root: &Path, leave: &[String], cancel: &Cancel) -> Result<(Vec<Found>, Vec<String>), String> {
    let leave: HashSet<&str> = leave.iter().map(String::as_str).collect();
    let (mut out, mut odd, mut todo) = (Vec::new(), Vec::new(), vec![(root.to_path_buf(), String::new())]);
    while let Some((dir, before)) = todo.pop() {
        stopped(cancel)?;
        for e in std::fs::read_dir(&dir).map_err(says(&dir))? {
            let at = e.map_err(says(&dir))?.path();
            let name = at.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("{} has a name that is not valid text. Rename it first", at.display()))?;
            let path = format!("{before}{name}");
            if leave.contains(path.as_str()) {
                continue;
            }
            let m = std::fs::symlink_metadata(&at).map_err(says(&at))?;
            let kind = if m.is_symlink() {
                let to = std::fs::read_link(&at).map_err(says(&at))?;
                Kind::Link(to.to_str().ok_or_else(|| format!("{} leads to a name that is not valid text", at.display()))?.replace('\\', if cfg!(windows) { "/" } else { "\\" }))
            } else if m.is_dir() {
                todo.push((at.clone(), format!("{path}/")));
                Kind::Folder
            } else if m.is_file() {
                Kind::File
            } else {
                odd.push(path);
                continue;
            };
            let size = if matches!(kind, Kind::File) { m.len() } else { 0 };
            out.push(Found { path, at, kind, size, time: m.modified().unwrap_or(UNIX_EPOCH), mode: mode(&m) });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((out, odd))
}
#[cfg(unix)]
fn mode(m: &std::fs::Metadata) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777
}
#[cfg(not(unix))]
fn mode(m: &std::fs::Metadata) -> u32 {
    if m.is_dir() { 0o755 } else { 0o644 }
}

/// `.env` and `.env.local`, but not `.env.example`, which is there to be shared.
fn secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    (name == ".env" || name.starts_with(".env.")) && !["example", "sample", "template", "dist"].iter().any(|e| name.ends_with(&format!(".{e}")))
}

fn weigh(folder: &Path, leave: &[String], cancel: &Cancel) -> Result<Weight, String> {
    let (all, odd) = walk(folder, leave, cancel)?;
    let files: Vec<&Found> = all.iter().filter(|f| matches!(f.kind, Kind::File)).collect();
    let env = files.iter().filter(|f| !f.path.starts_with(".git/") && secret(&f.path)).map(|f| f.path.clone()).collect();
    let out = all.iter().filter_map(|f| match &f.kind { Kind::Link(to) if !stays(folder, &f.path, to) => Some(format!("{} -> {to}", f.path)), _ => None }).collect();
    let apart = all.iter().filter(|f| f.path.ends_with("/.git") && !matches!(f.kind, Kind::Folder)).filter(|f| {
        // Of a submodule it leads to `.git/modules` in this folder.
        let to = std::fs::read_to_string(&f.at).ok().and_then(|t| t.strip_prefix("gitdir:").map(|t| t.trim().to_string()));
        !matches!(f.kind, Kind::File) || to.is_none_or(|to| !stays(folder, &f.path, &to))
    }).map(|f| f.path.trim_end_matches("/.git").to_string()).collect();
    Ok(Weight { files: files.len() as u64, bytes: files.iter().map(|f| f.size).sum(), env, odd, out, apart, mounts: mounts(folder)? })
}

/// Notes what goes through it.
struct Through<'a, T> {
    inner: T,
    sha: Sha256,
    len: u64,
    cancel: &'a Cancel,
}
impl<'a, T> Through<'a, T> {
    fn new(inner: T, cancel: &'a Cancel) -> Self {
        Self { inner, sha: Sha256::new(), len: 0, cancel }
    }
}
impl<T: Read> Read for Through<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_set() {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.sha.add(&buf[..n]);
        self.len += n as u64;
        Ok(n)
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn header(kind: EntryType, size: u64, mode: u32, time: u64) -> Header {
    let mut h = Header::new_gnu();
    h.set_entry_type(kind);
    h.set_size(size);
    h.set_mode(mode);
    h.set_mtime(time);
    h
}

/// The two kinds of file, written the same way.
enum Out {
    Tar(Builder<GzEncoder<BufWriter<File>>>),
    Zip(Box<ZipWriter<BufWriter<File>>>),
}
impl Out {
    fn new(file: File, zip: bool) -> Self {
        let file = BufWriter::new(file);
        if zip { Self::Zip(Box::new(ZipWriter::new(file))) } else { Self::Tar(Builder::new(GzEncoder::new(file, Compression::default()))) }
    }
    fn options(mode: u32) -> SimpleFileOptions {
        // Left to itself, the library on Windows writes it as DOS would, and then reads other permissions than it was given.
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).system(System::Unix).unix_permissions(mode)
    }
    fn folder(&mut self, name: &str, mode: u32, time: u64) -> std::io::Result<()> {
        match self {
            Self::Tar(t) => t.append_data(&mut header(EntryType::Directory, 0, mode, time), format!("{name}/"), std::io::empty()),
            Self::Zip(z) => Ok(z.add_directory(name, Self::options(mode))?),
        }
    }
    fn link(&mut self, name: &str, to: &str, time: u64) -> std::io::Result<()> {
        match self {
            Self::Tar(t) => t.append_link(&mut header(EntryType::Symlink, 0, 0o777, time), name, to),
            Self::Zip(z) => Ok(z.add_symlink(name, to, Self::options(0o777))?),
        }
    }
    /// `from` has as many bytes as `size` says, or the caller throws the file away.
    fn file(&mut self, name: &str, size: u64, mode: u32, time: u64, from: &mut dyn Read) -> std::io::Result<()> {
        match self {
            Self::Tar(t) => t.append_data(&mut header(EntryType::Regular, size, mode, time), name, from),
            Self::Zip(z) => {
                // Room for the size of a very large file has to be made before it is written.
                z.start_file(name, Self::options(mode).large_file(size >= u32::MAX as u64 / 2))?;
                std::io::copy(from, z).map(|_| ())
            }
        }
    }
    fn finish(self) -> std::io::Result<()> {
        let mut out = match self {
            Self::Tar(t) => t.into_inner()?.finish()?,
            Self::Zip(z) => z.finish()?,
        };
        out.flush()?;
        out.get_ref().sync_all()
    }
}

/// A new file only its owner can read, because there may be passwords in it.
fn private(path: &Path) -> std::io::Result<File> {
    let mut o = File::options();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
}

fn make(folder: &Path, leave: &[String], about: &[(String, String)], to: &Path, cancel: &Cancel) -> Result<Made, String> {
    let dir = to.parent().ok_or("the backup needs a folder to go into")?;
    std::fs::create_dir_all(dir).map_err(says(dir))?;
    let (real, home) = (dir.canonicalize().map_err(says(dir))?, folder.canonicalize().map_err(says(folder))?);
    if real.starts_with(&home) {
        return Err("a backup cannot be kept inside the project itself".into());
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} is there already", to.display()));
    }
    let (all, _) = walk(folder, leave, cancel)?;
    let need: u64 = all.iter().map(|f| f.size).sum();
    if let Some(free) = free(&real).filter(|f| *f < need) {
        return Err(format!("there may not be enough space: the files take {}, and {} is free in {}", crate::tidy::size(need / 1024), crate::tidy::size(free / 1024), dir.display()));
    }
    let part = PathBuf::from(format!("{}.part", to.display()));
    let file = private(&part).map_err(says(&part))?;
    let zip = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let made = write(&all, about, Out::new(file, zip), cancel)
        // What was written is what counts, not what was meant to be.
        .and_then(|_| check(&part, cancel))
        // Last, because reading it back takes a while too: only now is the project known to be what is in the file.
        .and_then(|m| same(folder, leave, &all, cancel).map(|()| m))
        .and_then(|m| if std::fs::symlink_metadata(to).is_ok() { Err(format!("{} is there already", to.display())) } else { std::fs::rename(&part, to).map(|_| m).map_err(says(to)) });
    if made.is_err() {
        let _ = gone(&part);
    }
    // Its name has to outlast a power cut too: the project may be deleted next.
    #[cfg(unix)]
    let _ = File::open(&real).and_then(|d| d.sync_all());
    made
}

fn write(all: &[Found], about: &[(String, String)], mut out: Out, cancel: &Cancel) -> Result<(), String> {
    let fails = |e: std::io::Error| format!("the backup could not be written: {e}");
    let now = seconds(SystemTime::now());
    for (name, text) in about {
        out.file(&format!("{ABOUT}/{name}"), text.len() as u64, 0o600, now, &mut text.as_bytes()).map_err(fails)?;
    }
    out.folder(PROJECT, 0o755, now).map_err(fails)?;
    let mut list = Vec::new();
    for f in all {
        stopped(cancel)?;
        let (name, time) = (format!("{PROJECT}/{}", f.path), seconds(f.time));
        match &f.kind {
            Kind::Folder => {
                out.folder(&name, f.mode, time).map_err(fails)?;
                list.push(Listed { path: f.path.clone(), mode: Some(f.mode), folder: true, ..Listed::default() });
            }
            Kind::Link(to) => {
                out.link(&name, to, time).map_err(fails)?;
                list.push(Listed { path: f.path.clone(), link: Some(to.clone()), ..Listed::default() });
            }
            Kind::File => {
                let open = File::open(&f.at).map_err(says(&f.at))?;
                let mut from = Through::new(open.take(f.size), cancel);
                out.file(&name, f.size, f.mode, time, &mut from).map_err(|e| format!("{}: {e}", f.at.display()))?;
                if from.len != f.size {
                    return Err(changed(std::slice::from_ref(&f.path)));
                }
                list.push(Listed { path: f.path.clone(), size: f.size, sha256: from.sha.done(), time, mode: Some(f.mode), ..Listed::default() });
            }
        }
    }
    let list = json!(list).to_string();
    out.file(LIST, list.len() as u64, 0o600, now, &mut list.as_bytes()).and_then(|_| out.finish()).map_err(fails)
}
/// Err when the folder is not as it was. A commit made meanwhile would leave half of itself in the file.
fn same(folder: &Path, leave: &[String], all: &[Found], cancel: &Cancel) -> Result<(), String> {
    let other = moved(folder, leave, all, cancel)?;
    if other.is_empty() { Ok(()) } else { Err(changed(&other)) }
}
fn moved(folder: &Path, leave: &[String], all: &[Found], cancel: &Cancel) -> Result<Vec<String>, String> {
    let after = walk(folder, leave, cancel)?.0;
    let key = |f: &Found| (f.path.clone(), f.size, matches!(f.kind, Kind::File).then_some(f.time));
    let (before, after): (BTreeSet<_>, BTreeSet<_>) = (all.iter().map(key).collect(), after.iter().map(key).collect());
    Ok(before.symmetric_difference(&after).map(|k| k.0.clone()).collect::<BTreeSet<_>>().into_iter().collect())
}
fn changed(paths: &[String]) -> String {
    let more = if paths.len() > 3 { format!(" and {} more", paths.len() - 3) } else { String::new() };
    format!("files changed while they were saved: {}{more}. Stop what works on the project, then try again", paths[..paths.len().min(3)].join(", "))
}

/// What a file is says its beginning, not its name.
fn is_zip(file: &Path) -> Result<bool, String> {
    let mut first = Vec::new();
    File::open(file).and_then(|f| f.take(4).read_to_end(&mut first)).map_err(says(file))?;
    Ok(first == b"PK\x03\x04")
}
/// An entry, whichever kind of file it is in.
struct Entry<'a> {
    name: Vec<u8>,
    /// None for what a project has none of, such as a device.
    kind: Option<Kind>,
    size: u64,
    mode: u32,
    time: Option<u64>,
    from: &'a mut dyn Read,
}
/// Every entry in turn, until `each` says that it has seen enough.
fn entries(file: &Path, each: &mut dyn FnMut(Entry) -> Result<bool, String>) -> Result<(), String> {
    let open = BufReader::new(File::open(file).map_err(says(file))?);
    if is_zip(file)? { zipped(open, each) } else { tarred(open, each) }
}
fn tarred(open: impl Read, each: &mut dyn FnMut(Entry) -> Result<bool, String>) -> Result<(), String> {
    // Long names come before the entry they belong to, and are read into memory whatever length they claim.
    let left = Rc::new(Cell::new(NAMES));
    let mut all = Archive::new(Capped { inner: GzDecoder::new(open), left: left.clone() });
    for e in all.entries().map_err(bad)? {
        let mut e = e.map_err(bad)?;
        left.set(u64::MAX);
        let (name, head) = (e.path_bytes().into_owned(), e.header().clone());
        let kind = match head.entry_type() {
            EntryType::Directory => Some(Kind::Folder),
            EntryType::Regular => Some(Kind::File),
            EntryType::Symlink => Some(Kind::Link(String::from_utf8(e.link_name_bytes().ok_or_else(|| bad("a link leads nowhere"))?.into_owned()).map_err(bad)?)),
            _ => None,
        };
        if !each(Entry { name, kind, size: e.size(), mode: head.mode().unwrap_or(0o644), time: head.mtime().ok(), from: &mut e })? {
            return Ok(());
        }
        std::io::copy(&mut e, &mut std::io::sink()).map_err(bad)?;
        left.set(NAMES);
    }
    // The checksum of all of it comes last, and is only compared when somebody reads that far.
    std::io::copy(&mut all.into_inner(), &mut std::io::sink()).map(|_| ()).map_err(bad)
}
/// Reads no more than `left`.
struct Capped<T> {
    inner: T,
    left: Rc<Cell<u64>>,
}
impl<T: Read> Read for Capped<T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.left.set(self.left.get().checked_sub(n as u64).ok_or_else(|| std::io::Error::other("a name in it is too long"))?);
        Ok(n)
    }
}
fn zipped(open: impl Read + Seek, each: &mut dyn FnMut(Entry) -> Result<bool, String>) -> Result<(), String> {
    let mut all = ZipArchive::new(open).map_err(bad)?;
    for n in 0..all.len() {
        let mut e = all.by_index(n).map_err(bad)?;
        // The upper bits of the mode say what it is. Programs of Windows leave them empty.
        let (name, size, mode) = (e.name_raw().to_vec(), e.size(), e.unix_mode().unwrap_or(0o644));
        let kind = match mode & 0o170000 {
            0o120000 => Some(Kind::Link(small(&mut e, LINK)?)),
            0o040000 => Some(Kind::Folder),
            0o100000 | 0 => Some(if e.is_dir() { Kind::Folder } else { Kind::File }),
            _ => None,
        };
        // It can hold more than it says.
        let mut from = (&mut e).take(size.saturating_add(1));
        if !each(Entry { name, kind, size, mode, time: None, from: &mut from })? {
            break;
        }
    }
    Ok(())
}
const BAD: &str = "this is not a backup of UanOps, or it is damaged";
fn bad(e: impl std::fmt::Display) -> String {
    format!("{BAD}: {e}")
}

/// What an entry is called. Err for anything that is not plainly below one of the two folders.
fn name(raw: &[u8]) -> Result<(bool, String), String> {
    let full = std::str::from_utf8(raw).map_err(bad)?;
    let full = full.strip_suffix('/').unwrap_or(full);
    let (first, rest) = full.split_once('/').unwrap_or((full, ""));
    let ours = first == ABOUT;
    if !ours && first != PROJECT || ours && rest.is_empty() {
        return Err(bad(format!("it holds {full:?}")));
    }
    if !rest.is_empty() && rest.split('/').any(|p| ["", ".", ".."].contains(&p) || p.contains('\0')) {
        return Err(bad(format!("{full:?} is not a path in the project")));
    }
    if cfg!(windows) && let Some(p) = rest.split('/').find(|p| !fits_windows(p)) {
        return Err(format!("Windows cannot have a file called {p:?}. Restore it in WSL"));
    }
    Ok((ours, rest.to_string()))
}
/// Names Windows refuses or takes for something else, such as a device or a hidden stream of another file.
fn fits_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || ["COM", "LPT"].iter().any(|d| stem.strip_prefix(d).is_some_and(|n| n.chars().count() == 1 && !n.starts_with('0') && !n.starts_with(|c: char| c.is_ascii_alphabetic())));
    !device && !name.ends_with(['.', ' ']) && !name.contains(|c: char| c < ' ' || "\\:*?\"<>|".contains(c))
}

fn text(file: &Path, wanted: &str) -> Result<String, String> {
    let (mut found, full) = (None, format!("{ABOUT}/{wanted}"));
    entries(file, &mut |e| {
        if e.name == full.as_bytes() {
            found = Some(small(e.from, TEXT)?);
        }
        // They come before the project, so there is no need to look further. Only a zip packed anew has them elsewhere.
        Ok(found.is_none() && (e.time.is_none() || e.name.starts_with(ABOUT.as_bytes())))
    })?;
    found.ok_or_else(|| format!("{BAD}: {wanted} is missing"))
}
fn small(e: &mut dyn Read, most: u64) -> Result<String, String> {
    let mut out = String::new();
    let n = e.take(most + 1).read_to_string(&mut out).map_err(bad)?;
    if n as u64 > most { Err(bad("a text in it is too long")) } else { Ok(out) }
}

/// Gets the path and the kind of an entry, how large it is, its mode, and what is in it.
type Each<'a> = &'a mut dyn FnMut(&str, &Kind, u64, u32, &mut dyn Read) -> Result<(), String>;

/// Goes through all of a file: `each` gets the entries of the project, and what it leaves is read all the same. Returns the
/// files, which are those that were saved.
fn through(file: &Path, cancel: &Cancel, each: Each) -> Result<Vec<Listed>, String> {
    all_through(file, cancel, each).map(|x| x.0)
}
/// The files, and then the folders and links.
fn all_through(file: &Path, cancel: &Cancel, each: Each) -> Result<(Vec<Listed>, Vec<Listed>), String> {
    let (mut seen, mut names, mut list) = (BTreeMap::new(), HashSet::new(), None);
    let mut others = BTreeMap::new();
    entries(file, &mut |e| {
        stopped(cancel)?;
        let (ours, path) = name(&e.name)?;
        if ours {
            if e.name == LIST.as_bytes() {
                list = Some(serde_json::from_str::<Vec<Listed>>(&small(e.from, TEXT)?).map_err(bad)?);
            }
            return Ok(true);
        }
        if !names.insert(path.clone()) {
            return Err(bad(format!("{path:?} is in it twice")));
        }
        let kind = e.kind.filter(|k| !path.is_empty() || matches!(k, Kind::Folder)).ok_or_else(|| bad(format!("{path:?} is neither a file, a folder nor a link")))?;
        let mut from = Through::new(e.from, cancel);
        each(&path, &kind, e.size, e.mode, &mut from)?;
        if matches!(kind, Kind::File) {
            std::io::copy(&mut from, &mut std::io::sink()).map_err(bad)?;
            if from.len != e.size {
                return Err(bad(format!("{path:?} is not as long as it says")));
            }
            seen.insert(path, (from.len, from.sha.done(), e.mode & 0o777));
        } else if !path.is_empty() {
            let (link, mode) = match kind { Kind::Link(to) => (Some(to), None), _ => (None, Some(e.mode & 0o777)) };
            others.insert(path, (link, mode));
        }
        Ok(true)
    })?;
    let list = list.ok_or_else(|| bad("its end is missing"))?;
    // One with modes names everything.
    let full = list.iter().any(|l| l.mode.is_some());
    let (list, rest): (Vec<Listed>, Vec<Listed>) = list.into_iter().partition(|l| l.link.is_none() && !l.folder);
    if full && (rest.len() != others.len() || rest.iter().any(|l| others.get(&l.path) != Some(&(l.link.clone(), l.mode)))) {
        return Err(bad("the folders and links in it are not those it lists"));
    }
    if list.len() != seen.len() {
        return Err(bad("the files in it are not those it lists"));
    }
    match list.iter().find(|l| seen.get(&l.path).is_none_or(|(size, sha, mode)| (*size, sha) != (l.size, &l.sha256) || l.mode.is_some_and(|m| m != *mode))) {
        Some(l) => Err(format!("{BAD}: {} is not what was saved", l.path)),
        None => Ok((list, rest)),
    }
}

fn differs(file: &Path, folder: &Path, leave: &[String], complete: bool, cancel: &Cancel) -> Result<Vec<String>, String> {
    let (files, rest) = all_through(file, cancel, &mut |_, _, _, _, _| Ok(()))?;
    let mut saved: BTreeMap<String, Listed> = files.into_iter().chain(rest).map(|l| (l.path.clone(), l)).collect();
    let (all, mut out) = walk(folder, leave, cancel)?;
    for f in &all {
        let same = match (saved.remove(&f.path), &f.kind) {
            (Some(l), Kind::Folder) => l.folder,
            (Some(l), Kind::Link(to)) => l.link.as_ref() == Some(to),
            (Some(l), Kind::File) => l.link.is_none() && !l.folder && l.size == f.size && {
                let mut from = Through::new(File::open(&f.at).map_err(says(&f.at))?, cancel);
                std::io::copy(&mut from, &mut std::io::sink()).map_err(says(&f.at))?;
                from.sha.done() == l.sha256
            },
            (None, _) => false,
        };
        if !same {
            out.push(f.path.clone());
        }
    }
    if complete {
        out.extend(saved.into_keys());
    }
    // Comparing takes a while, in which a program that works in the folder can still write.
    out.extend(moved(folder, leave, &all, cancel)?);
    out.sort();
    out.dedup();
    Ok(out)
}

fn aside_of(folder: &str) -> PathBuf {
    PathBuf::from(format!("{}{ASIDE}", folder.trim_end_matches(['/', '\\'])))
}
/// Only a real folder of a project: never a link, a disk, or one that the person or UanOps itself lives in.
fn aside(folder: &str) -> Result<(), String> {
    let path = Path::new(folder);
    let m = std::fs::symlink_metadata(path).map_err(says(path))?;
    if m.is_symlink() || !m.is_dir() {
        return Err(format!("{folder} is a link to another folder, so it is not removed"));
    }
    let real = path.canonicalize().map_err(says(path))?;
    let lives = [std::env::home_dir(), std::env::current_exe().ok(), crate::store::data_dir().ok()];
    if real.parent().is_none() || path.file_name().is_none() || lives.into_iter().flatten().any(|l| l.canonicalize().unwrap_or(l).starts_with(&real)) {
        return Err(format!("{folder} holds more than a project, so it is not removed"));
    }
    unmounted(path)?;
    rename(path, &aside_of(folder))
}
fn put_back(folder: &str) -> Result<(), String> {
    let (path, aside) = (Path::new(folder), aside_of(folder));
    match (there(path)?, there(&aside)?) {
        (false, true) => rename(&aside, path),
        (true, false) => Ok(()),
        (true, true) => Err(format!("both {folder} and {} are there. Look which one you need, move the other elsewhere, then try again", aside.display())),
        (false, false) => Err(format!("neither {folder} nor {} is there. If they are on a disk that is not connected, connect it first", aside.display())),
    }
}
fn there(path: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(says(path)(e)),
    }
}
fn unmounted(folder: &Path) -> Result<(), String> {
    match mounts(folder)?.first() {
        Some(m) => Err(format!("{m} in it is really somewhere else, and would be emptied there. Unmount it first")),
        None => Ok(()),
    }
}
/// Below a folder, or the folder itself. On Windows such a folder is like a link, which nothing here follows.
#[cfg(target_os = "linux")]
fn mounts(folder: &Path) -> Result<Vec<String>, String> {
    let from = Path::new("/proc/self/mountinfo");
    let root = folder.canonicalize().map_err(says(folder))?;
    Ok(mounted(&std::fs::read_to_string(from).map_err(says(from))?, &root))
}
/// The fifth word is where it is, with spaces and such as `\040`.
#[cfg(target_os = "linux")]
fn mounted(info: &str, root: &Path) -> Vec<String> {
    use std::os::unix::ffi::OsStringExt;
    info.lines().filter_map(|l| l.split(' ').nth(4)).filter_map(|word| {
        let (mut out, mut rest) = (Vec::new(), word.as_bytes());
        while let Some((&c, more)) = rest.split_first() {
            let code = (c == b'\\').then(|| more.get(..3)).flatten().and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| u8::from_str_radix(d, 8).ok());
            out.push(code.unwrap_or(c));
            rest = if code.is_some() { &more[3..] } else { more };
        }
        let at = PathBuf::from(std::ffi::OsString::from_vec(out));
        at.starts_with(root).then(|| at.display().to_string())
    }).collect()
}
/// A Mac has no folder that is mounted from the same disk, so another disk says it.
#[cfg(all(unix, not(target_os = "linux")))]
fn mounts(folder: &Path) -> Result<Vec<String>, String> {
    use std::os::unix::fs::MetadataExt;
    let disk = std::fs::metadata(folder).map_err(says(folder))?.dev();
    let (mut out, mut todo) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(dir) = todo.pop() {
        for e in std::fs::read_dir(&dir).map_err(says(&dir))? {
            let at = e.map_err(says(&dir))?.path();
            let m = std::fs::symlink_metadata(&at).map_err(says(&at))?;
            if m.is_dir() {
                if m.dev() == disk { todo.push(at) } else { out.push(at.display().to_string()) }
            }
        }
    }
    Ok(out)
}
#[cfg(not(unix))]
fn mounts(_: &Path) -> Result<Vec<String>, String> {
    Ok(Vec::new())
}
fn rename(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} is there already", to.display()));
    }
    // On Windows a virus scanner can hold a file in it for a moment.
    let mut tries = if cfg!(windows) { 10 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if tries == 0 => return Err(format!("{}: {e}. Something may still be using it", from.display())),
            Err(_) => tries -= 1,
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
fn clear(aside: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(aside) {
        // Without the folder around it, the disk is gone and not what was on it.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && aside.parent().is_some_and(Path::is_dir) => return Ok(()),
        Err(e) => return Err(says(aside)(e)),
        Ok(m) if m.is_symlink() || !m.is_dir() => return Err(format!("{} is not the folder that was set aside", aside.display())),
        Ok(_) => {}
    }
    unmounted(aside)?;
    // What is write-protected goes too, but only after the plain way did not do.
    gone(aside).or_else(|_| {
        loosen(aside);
        gone(aside)
    }).map_err(says(aside))
}
/// Links are left alone: changing one changes what it leads to.
fn loosen(dir: &Path) {
    #[cfg(unix)]
    let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
        if m.is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = std::fs::set_permissions(e.path(), p);
        }
        if m.is_dir() {
            loosen(&e.path());
        }
    }
}

fn check(file: &Path, cancel: &Cancel) -> Result<Made, String> {
    let files = through(file, cancel, &mut |_, _, _, _, _| Ok(()))?.len() as u64;
    Ok(Made { files, bytes: std::fs::metadata(file).map_err(says(file))?.len() })
}

/// Whether a link at `path` ends below `root`, by way of the other links there are. Like the system, but it never leaves
/// `root` to find out.
fn stays(root: &Path, path: &str, to: &str) -> bool {
    let away = |to: &str| to.starts_with(['/', '\\']) || to.contains(':') && cfg!(windows);
    let parts = |to: &str| to.split(['/', if cfg!(windows) { '\\' } else { '/' }]).map(str::to_string).collect::<Vec<_>>();
    if away(to) {
        return false;
    }
    let mut at: Vec<String> = Vec::new();
    // From the beginning, as a folder on the way can be a link too.
    let mut todo: VecDeque<String> = path.rsplit_once('/').map(|(dir, _)| parts(dir)).unwrap_or_default().into_iter().chain(parts(to)).collect();
    let mut followed = 0;
    while let Some(p) = todo.pop_front() {
        match p.as_str() {
            "" | "." => continue,
            ".." => if at.pop().is_none() { return false } else { continue },
            _ => at.push(p),
        }
        let here = at.iter().fold(root.to_path_buf(), |a, p| a.join(p));
        if std::fs::symlink_metadata(&here).is_ok_and(|m| m.is_symlink()) {
            followed += 1;
            let Some(next) = std::fs::read_link(&here).ok().and_then(|l| l.to_str().map(str::to_string)).filter(|l| followed <= 40 && !away(l)) else { return false };
            at.pop();
            for p in parts(&next).into_iter().rev() {
                todo.push_front(p);
            }
        }
    }
    true
}
/// Whether a folder on the way to `path` is a link.
fn through_link(root: &Path, path: &str) -> bool {
    let mut at = root.to_path_buf();
    path.rsplit_once('/').is_some_and(|(dir, _)| dir.split('/').any(|p| { at.push(p); std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) }))
}

fn unpack(file: &Path, to: &Path, cancel: &Cancel) -> Result<Unpacked, String> {
    let empty = match std::fs::symlink_metadata(to) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(says(to)(e)),
        Ok(m) if m.is_dir() && std::fs::read_dir(to).map_err(says(to))?.next().is_none() => true,
        Ok(_) => return Err(format!("{} is not empty. Choose a new folder", to.display())),
    };
    let dir = to.parent().ok_or("choose a folder that is not a whole disk")?;
    std::fs::create_dir_all(dir).map_err(says(dir))?;
    let part = PathBuf::from(format!("{}.uanops-part", to.display()));
    // It becomes the folder itself when all of it is there and right.
    std::fs::create_dir(&part).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists {
        format!("{} is there from a restore that was cut off, or that still runs. Delete it, then try again", part.display())
    } else { says(&part)(e) })?;
    let done = fill(file, &part, cancel).and_then(|u| {
        if empty {
            std::fs::remove_dir(to).map_err(says(to))?;
        }
        // On Windows a virus scanner can hold a new file for a moment.
        let mut tries = if cfg!(windows) { 10 } else { 0 };
        while let Err(e) = if std::fs::symlink_metadata(to).is_ok() { Err(std::io::ErrorKind::AlreadyExists.into()) } else { std::fs::rename(&part, to) } {
            if tries == 0 {
                return Err(says(to)(e));
            }
            tries -= 1;
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(u)
    });
    if done.is_err() {
        let _ = gone(&part);
    }
    done
}

fn fill(file: &Path, root: &Path, cancel: &Cancel) -> Result<Unpacked, String> {
    let (mut links, mut folders, mut left, mut repos) = (Vec::new(), Vec::new(), free(root), BTreeSet::new());
    let files = through(file, cancel, &mut |path, kind, size, mode, from| {
        let at = if path.is_empty() { root.to_path_buf() } else { path.split('/').fold(root.to_path_buf(), |a, p| a.join(p)) };
        // What everybody may change is nobody's wish.
        let mode = mode & 0o775;
        // A disk that does not tell `.GIT` from `.git` has Git take it for one.
        if let Some(n) = path.to_ascii_lowercase().split('/').position(|p| p == ".git") {
            repos.insert(path.split('/').take(n).collect::<Vec<_>>().join("/"));
        }
        match kind {
            Kind::Folder => {
                std::fs::create_dir_all(&at).map_err(says(&at))?;
                folders.push((at, mode));
            }
            // They come last: until then no path here leads through one.
            Kind::Link(to) => links.push((path.to_string(), at, to.clone())),
            Kind::File => {
                // A small file can claim to hold more than any disk.
                if let Some(l) = &mut left {
                    *l = l.checked_sub(size).ok_or("there is not enough space for all the files in it")?;
                }
                if let Some(dir) = at.parent() {
                    std::fs::create_dir_all(dir).map_err(says(dir))?;
                }
                let mut out = private(&at).map_err(says(&at))?;
                // What cannot be read is the backup's fault, what cannot be written the disk's.
                let mut part = vec![0; 1 << 16];
                loop {
                    match from.read(&mut part).map_err(bad)? {
                        0 => break,
                        n => out.write_all(&part[..n]).map_err(says(&at))?,
                    }
                }
                allow(&at, mode | 0o600)?;
            }
        }
        Ok(())
    })?;
    for f in &files {
        let at = f.path.split('/').fold(root.to_path_buf(), |a, p| a.join(p));
        let time = UNIX_EPOCH + Duration::from_secs(f.time.min(1 << 40));
        File::options().write(true).open(&at).and_then(|o| o.set_modified(time)).map_err(says(&at))?;
    }
    let mut out = Unpacked { files: files.len() as u64, links: Vec::new(), repos: repos.into_iter().collect() };
    let mut made = Vec::new();
    for (path, at, to) in links {
        // Through a link made before it, this one would be somewhere else.
        if through_link(root, &path) || !stays(root, &path, &to) || link(&to, &at).is_err() {
            out.links.push(format!("{path} -> {to}"));
        } else {
            made.push((path, at, to));
        }
    }
    // A later one can turn where an earlier one leads.
    for (path, at, to) in made {
        if !stays(root, &path, &to) {
            gone(&at).map_err(says(&at))?;
            out.links.push(format!("{path} -> {to}"));
        }
    }
    for (at, mode) in folders.into_iter().rev() {
        allow(&at, mode | 0o700)?;
    }
    Ok(out)
}
#[cfg(unix)]
fn allow(at: &Path, mode: u32) -> Result<(), String> {
    std::fs::set_permissions(at, std::os::unix::fs::PermissionsExt::from_mode(mode)).map_err(says(at))
}
#[cfg(not(unix))]
fn allow(_: &Path, _: u32) -> Result<(), String> {
    Ok(())
}
#[cfg(unix)]
fn link(to: &str, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}
#[cfg(windows)]
fn link(to: &str, at: &Path) -> std::io::Result<()> {
    let to = to.replace('/', "\\");
    if at.parent().is_some_and(|d| d.join(&to).is_dir()) { std::os::windows::fs::symlink_dir(&to, at) } else { std::os::windows::fs::symlink_file(&to, at) }
}

/// The space left for this person on the disk a folder is on. None when the system does not say.
#[cfg(unix)]
fn free(dir: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(dir.as_os_str())).ok()?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // The path ends with a zero, and the system fills all of `s` when it answers 0.
    let s = unsafe { if libc::statvfs(c.as_ptr(), s.as_mut_ptr()) != 0 { return None } else { s.assume_init() } };
    #[allow(clippy::unnecessary_cast)]
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}
#[cfg(windows)]
fn free(dir: &Path) -> Option<u64> {
    let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).chain([0]).collect();
    let mut n = 0u64;
    // The path ends with a zero, and the two answers nobody needs may be left out.
    (unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(n)
}

/// Also run on Windows: `cargo xwin test`, see docs/testing.md.
#[cfg(test)]
mod on_every_system {
    use super::*;

    #[test]
    fn both_kinds_of_file_are_made_and_come_back() {
        let tmp = crate::store::TempDir::new();
        let site = tmp.0.join("site");
        std::fs::create_dir_all(site.join("src/empty")).unwrap();
        std::fs::write(site.join("src/a.js"), "a\r\n").unwrap();
        std::fs::write(site.join("package.json"), "{}\n").unwrap();
        for name in ["site.tar.gz", "site.zip"] {
            let (file, to) = (tmp.0.join(name), tmp.0.join(format!("{name}-back")));
            make(&site, &[], &[("about.json".into(), "{}".into())], &file, &Cancel::default()).unwrap();
            unpack(&file, &to, &Cancel::default()).unwrap();
            assert_eq!(std::fs::read(to.join("src/a.js")).unwrap(), b"a\r\n", "{name}");
            assert!(to.join("src/empty").is_dir() && to.join("package.json").is_file(), "{name}");
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("uanops-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn about() -> Vec<(String, String)> {
        vec![("about.json".into(), "{\"format\":1}".into())]
    }
    /// A file made by hand, as someone with bad intentions would.
    fn forged(to: &Path, entries: &[(&str, EntryType, &str)], list: &[(&str, &str)]) {
        let list: Vec<Listed> = list.iter().map(|(p, d)| {
            let mut s = Sha256::new();
            s.add(d.as_bytes());
            Listed { path: p.to_string(), size: d.len() as u64, sha256: s.done(), ..Listed::default() }
        }).collect();
        let list = json!(list).to_string();
        let all = [&[("uanops-backup/about.json", EntryType::Regular, "{}")][..], entries, &[(LIST, EntryType::Regular, &list)]].concat();
        if to.extension().is_some_and(|e| e == "zip") {
            let mut z = ZipWriter::new(File::create(to).unwrap());
            for (path, kind, data) in all {
                match kind {
                    EntryType::Symlink => z.add_symlink(path, data, Out::options(0o777)).unwrap(),
                    EntryType::Directory => z.add_directory(path, Out::options(0o755)).unwrap(),
                    // The library itself refuses the same name twice.
                    _ => if z.start_file(path, Out::options(0o777)).is_ok() { z.write_all(data.as_bytes()).unwrap() },
                }
            }
            z.finish().unwrap();
            return;
        }
        let mut tar = Builder::new(GzEncoder::new(File::create(to).unwrap(), Compression::fast()));
        for (path, kind, data) in all {
            let link = kind == EntryType::Symlink || kind == EntryType::Link;
            let mut h = header(kind, if link { 0 } else { data.len() as u64 }, 0o7777, 0);
            h.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            if link {
                h.as_gnu_mut().unwrap().linkname[..data.len()].copy_from_slice(data.as_bytes());
            }
            h.set_cksum();
            tar.append(&h, if link { &b""[..] } else { data.as_bytes() }).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sees_what_is_mounted_in_a_folder() {
        let info = "36 35 98:0 / / rw - ext4 /dev/sda rw\n40 36 98:0 /x /work/my\\040shop/data rw - ext4 /dev/sda rw\n41 36 98:0 /x /work/my\\040shop-2 rw - ext4 /dev/sda rw\n";
        assert_eq!(mounted(info, Path::new("/work/my shop")), ["/work/my shop/data"]);
        assert!(mounted(info, Path::new("/work/my shop/data/deeper")).is_empty());
    }

    #[test]
    fn a_project_comes_back_as_it_was() {
        back("site.tar.gz", &["tar", "-tzf"]);
        back("site.zip", &["python3", "-m", "zipfile", "-l"]);
    }
    fn back(name: &str, reader: &[&str]) {
        let d = place(name);
        let (from, file, to) = (d.join("site"), d.join("out").join(name), d.join("new"));
        let long = format!("src/{}/{}.ts", "deep".repeat(30), "long".repeat(40));
        for (path, text) in [("a.txt", "a"), ("empty", ""), (".env.local", "KEY=1"), (".env.example", "KEY="), (".git/HEAD", "ref"), ("node_modules/x/i.js", "x"), ("ünï/ß.txt", "ü"), (long.as_str(), "long")] {
            let at = from.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        let big: Vec<u8> = (0..3_000_001u32).map(|n| (n * 7 % 251) as u8).collect();
        std::fs::write(from.join("big.bin"), &big).unwrap();
        std::fs::create_dir(from.join("nothing-in-it")).unwrap();
        std::fs::set_permissions(from.join("a.txt"), PermissionsExt::from_mode(0o755)).unwrap();
        symlink("a.txt", from.join("near")).unwrap();
        symlink("/etc/passwd", from.join("far")).unwrap();
        let old = UNIX_EPOCH + Duration::from_secs(1_700_000_001);
        File::options().write(true).open(from.join("empty")).unwrap().set_modified(old).unwrap();
        let leave = vec!["node_modules".to_string()];
        let c = Cancel::default();
        let w = weigh(&from, &leave, &c).unwrap();
        let made = make(&from, &leave, &about(), &file, &c).unwrap();
        assert_eq!((w.files, w.env, w.out), (8, vec![".env.local".to_string()], vec!["far -> /etc/passwd".to_string()]));
        assert_eq!((made.files, made.bytes), (8, std::fs::metadata(&file).unwrap().len()));
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(text(&file, "about.json").unwrap(), "{\"format\":1}");
        let u = unpack(&file, &to, &c).unwrap();
        assert_eq!(u, Unpacked { files: 8, links: vec!["far -> /etc/passwd".into()], repos: vec!["".into()] });
        assert_eq!(std::fs::read(to.join("big.bin")).unwrap(), big);
        assert_eq!(std::fs::read_to_string(to.join(&long)).unwrap(), "long");
        assert_eq!(std::fs::read_link(to.join("near")).unwrap(), Path::new("a.txt"));
        assert_eq!(std::fs::metadata(to.join("a.txt")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::metadata(to.join("empty")).unwrap().modified().unwrap(), old);
        assert!(to.join("nothing-in-it").is_dir() && to.join("ünï/ß.txt").is_file() && !to.join("node_modules").exists() && !to.join("far").exists());
        // Neither replaces anything.
        assert!(make(&from, &leave, &about(), &file, &c).unwrap_err().contains("already"));
        assert!(unpack(&file, &to, &c).unwrap_err().contains("not empty"));
        assert!(make(&from, &leave, &about(), &from.join("b").join(name), &c).unwrap_err().contains("inside the project"));
        // Other programs read it too.
        let o = std::process::Command::new(reader[0]).args(&reader[1..]).arg(&file).output().unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains(&long));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_damaged_file_is_noticed_and_leaves_nothing() {
        damaged("broken.tar.gz");
        damaged("broken.zip");
    }
    fn damaged(name: &str) {
        let d = place(name);
        let (from, file) = (d.join("site"), d.join(name));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("a"), (0..200_000u32).flat_map(|n| (n ^ n << 7).to_le_bytes()).collect::<Vec<_>>()).unwrap();
        let c = Cancel::default();
        make(&from, &[], &about(), &file, &c).unwrap();
        let good = std::fs::read(&file).unwrap();
        let mut flipped = good.clone();
        flipped[good.len() / 2] ^= 4;
        for (n, bytes) in [flipped, good[..good.len() - 400].to_vec(), b"no archive".to_vec()].iter().enumerate() {
            std::fs::write(&file, bytes).unwrap();
            assert!(check(&file, &c).is_err(), "{n}");
            assert!(unpack(&file, &d.join("new"), &c).is_err(), "{n}");
        }
        let stop = Cancel::default();
        stop.cancel();
        assert_eq!(make(&from, &[], &about(), &d.join(format!("b-{name}")), &stop).unwrap_err(), "cancelled");
        let mut left: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(left, [name, "site"]);
    }

    #[test]
    fn whatever_byte_is_damaged_what_comes_back_is_right() {
        every_byte("e.tar.gz");
        every_byte("e.zip");
    }
    /// Damage may go unnoticed only where it changes nothing, such as in what a zip holds twice.
    fn every_byte(name: &str) {
        let d = place(&format!("byte-{name}"));
        let (from, file, to) = (d.join("site"), d.join(name), d.join("new"));
        std::fs::create_dir_all(from.join("empty/inner")).unwrap();
        std::fs::write(from.join("run.sh"), "echo 1").unwrap();
        std::fs::set_permissions(from.join("run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(from.join("b.txt"), "b".repeat(300)).unwrap();
        symlink("b.txt", from.join("near")).unwrap();
        let c = Cancel::default();
        let all = |at: &Path| walk(at, &[], &c).unwrap().0.into_iter().map(|f| {
            let inner = match &f.kind { Kind::File => std::fs::read_to_string(&f.at).unwrap(), Kind::Link(to) => format!("-> {to}"), Kind::Folder => "folder".into() };
            // Of a folder and a link the time is not brought back.
            (f.path, inner, f.mode, matches!(f.kind, Kind::File).then(|| seconds(f.time)))
        }).collect::<Vec<_>>();
        let was = all(&from);
        make(&from, &[], &about(), &file, &c).unwrap();
        let good = std::fs::read(&file).unwrap();
        let mut wrong = Vec::new();
        for n in 0..good.len() {
            for flip in [1, 0x20, 0xff] {
                let mut bytes = good.clone();
                bytes[n] ^= flip;
                std::fs::write(&file, bytes).unwrap();
                if let Ok(u) = unpack(&file, &to, &c) {
                    let now = all(&to);
                    if now != was || !u.links.is_empty() {
                        wrong.push(format!("byte {n} of {} ^ {flip}: {:?}", good.len(), now.iter().filter(|x| !was.contains(x)).map(|x| (&x.0, x.1.chars().take(12).collect::<String>(), x.2)).collect::<Vec<_>>()));
                    }
                    std::fs::remove_dir_all(&to).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(&d).unwrap();
        assert!(wrong.is_empty(), "{name}: {} times\n{}", wrong.len(), wrong[..wrong.len().min(25)].join("\n"));
    }

    #[test]
    fn a_forged_file_writes_nothing_outside() {
        outside("f.tar.gz");
        outside("f.zip");
    }
    fn outside(name: &str) {
        use EntryType::{Directory, Fifo, Link, Regular, Symlink};
        let d = place(name);
        let (file, to) = (d.join(name), d.join("in/new"));
        let c = Cancel::default();
        for entries in [
            &[("project/../../evil", Regular, "x")][..],
            &[("/evil", Regular, "x")],
            &[("evil", Regular, "x")],
            &[("project/a//evil", Regular, "x")],
            &[("project/evil", Fifo, "")],
            &[("project/evil", Link, "/etc/passwd")],
            &[("project/a", Regular, "x"), ("project/a", Regular, "x")],
            // Through a link that came first: the folder it would need is there already, or is the link itself.
            &[("project/a", Symlink, "../.."), ("project/a/evil", Regular, "x")],
            &[("project/a", Directory, ""), ("project/a", Symlink, "../.."), ("project/a/evil", Regular, "x")],
        ] {
            forged(&file, entries, &[("a/evil", "x")]);
            let r = unpack(&file, &to, &c);
            let out = d.join("evil").exists() || d.join("in/evil").exists() || Path::new("/evil").exists();
            assert!(!out, "{entries:?}");
            // The one with a link first ends with a folder in its place, and the link is told.
            if let Ok(u) = &r {
                assert_eq!(u.links, ["a -> ../.."], "{entries:?}");
                std::fs::remove_dir_all(&to).unwrap();
            }
            assert!(!to.exists() && !d.join("in/new.uanops-part").exists(), "{entries:?}");
        }
        // No bits that lend someone's rights.
        forged(&file, &[("project/a", Regular, "x")], &[("a", "x")]);
        unpack(&file, &to, &c).unwrap();
        let mode = std::fs::metadata(to.join("a")).unwrap().permissions().mode() & 0o7777;
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(mode, 0o775);
    }

    #[test]
    fn links_that_lead_out_by_way_of_others_are_left_out() {
        by_way_of("f.tar.gz");
        by_way_of("f.zip");
    }
    fn by_way_of(name: &str) {
        use EntryType::{Directory, Regular, Symlink};
        let d = place(&format!("way-{name}"));
        let (file, to) = (d.join(name), d.join("in/new"));
        for (links, left) in [
            // Each of them alone looks as if it stayed.
            (&[("project/s/up", ".."), ("project/s/up/x", "../.."), ("project/s/up/x/evil", "../../in/new/a")][..], 2),
            (&[("project/s/up", ".."), ("project/s/z", "up/..")], 1),
            // The one that turns it comes later.
            (&[("project/s/z", "up/.."), ("project/s/up", "..")], 1),
            (&[("project/s/z", "z2"), ("project/s/z2", "z")], 1),
            (&[("project/s/up", ".."), ("project/s/ok", "up/a"), ("project/b", "s/ok")], 0),
        ] {
            let mut all = vec![("project/a", Regular, "x"), ("project/s", Directory, "")];
            all.extend(links.iter().map(|(p, t)| (*p, Symlink, *t)));
            forged(&file, &all, &[("a", "x")]);
            let u = unpack(&file, &to, &Cancel::default()).unwrap();
            let around: Vec<_> = [&d, &d.join("in")].iter().flat_map(|d| std::fs::read_dir(d).unwrap()).map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n != name).collect();
            assert_eq!((u.links.len(), around), (left, vec!["in".to_string(), "new".into()]), "{links:?} {:?}", u.links);
            std::fs::remove_dir_all(&to).unwrap();
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn tells_every_repository_in_it_and_reads_no_endless_names() {
        let d = place("repos");
        let file = d.join("f.tar.gz");
        forged(&file, &[("project/.GIT/config", EntryType::Regular, "x"), ("project/a/b/.git", EntryType::Regular, "gitdir: ../../r")], &[(".GIT/config", "x"), ("a/b/.git", "gitdir: ../../r")]);
        assert_eq!(unpack(&file, &d.join("new"), &Cancel::default()).unwrap().repos, ["", "a/b"]);
        // A name of 64 MB is a small file when it is packed.
        let mut tar = Builder::new(GzEncoder::new(File::create(&file).unwrap(), Compression::fast()));
        let mut h = header(EntryType::GNULongName, 64 << 20, 0o644, 0);
        h.set_cksum();
        tar.append(&h, std::io::repeat(b'a').take(64 << 20)).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        let e = text(&file, "about.json").unwrap_err();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(e.contains("too long"), "{e}");
    }

    #[test]
    fn a_change_while_the_file_is_read_back_is_noticed() {
        let d = place("late");
        std::fs::write(d.join("a"), "1").unwrap();
        let c = Cancel::default();
        let all = walk(&d, &[], &c).unwrap().0;
        same(&d, &[], &all, &c).unwrap();
        std::fs::write(d.join("b"), "2").unwrap();
        let e = same(&d, &[], &all, &c).unwrap_err();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(e.contains("changed while they were saved: b"), "{e}");
    }

    #[test]
    fn knows_names_windows_cannot_have_and_links_that_lead_out() {
        assert!(["a.ts", "COM", "COM10", "common", "console.log", ".env", "LPTx"].iter().all(|n| fits_windows(n)));
        assert!(["nul", "Aux.txt", "com1", "a:b", "a.", "a ", "a\\b", "x?"].iter().all(|n| !fits_windows(n)));
        let inside = |path: &str, to: &str| stays(Path::new("/nowhere at all"), path, to);
        assert!(inside("a/b", "../c") && inside("a", "b/../c") && inside("a", "./b"));
        assert!(!inside("a", "../b") && !inside("a/b", "../../c") && !inside("a", "/etc") && !inside("a", "b/../../c"));
    }
}
