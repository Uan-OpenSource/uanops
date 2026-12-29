//! Housekeeping: what takes space on the machines projects are on and can be made again, and merged branches.
//! Removing looks again first, so nothing goes that was not offered, or that came into use since.
use crate::add::overlap;
use crate::events::{Area, How, note};
use crate::host::files::{self, Files, ask};
use crate::host::{Cancel, Host, Load, Run};
use crate::hosts::Hosts;
use crate::packages::now_ms;
use crate::patch::Stage;
use crate::project::must;
use crate::registry::{HostId, Project, Registry};
use crate::status::{self, Status, parallel};
use crate::store::{Lock, Store};
use crate::workspaces;
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Build,
    Packages,
    Cache,
    Branch,
}
impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Build, Kind::Packages, Kind::Cache, Kind::Branch];
    pub fn name(self) -> &'static str {
        ["Build output", "Installed packages", "Package caches", "Merged branches"][self as usize]
    }
    /// What it takes to have it again.
    pub fn after(self) -> &'static str {
        ["Made again by the next start or build", "Reinstall before you start the project again", "Downloaded again when needed", "Their commits stay in the main branch"][self as usize]
    }
}

/// Something that can be removed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Thing {
    pub id: String,
    pub kind: Kind,
    pub project: Option<String>,
    pub host: HostId,
    /// The folders, the cache or the branch, to be read.
    pub what: String,
    /// The same folders one by one, below the project. A name can have anything in it, so they are not taken from `what`.
    pub folders: Vec<String>,
    pub note: String,
    /// None for what takes no space worth telling.
    pub kb: Option<u64>,
    /// Of the last commit, in milliseconds.
    pub used_ms: Option<u64>,
    /// Why it cannot go now.
    pub blocked: Option<String>,
}

/// Something only a person can judge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Glance {
    pub project: String,
    pub text: String,
    /// It is about the repository, not the project as a whole.
    pub git: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Look {
    pub at_ms: u64,
    /// The largest of each kind first.
    pub things: Vec<Thing>,
    pub glances: Vec<Glance>,
    /// Used and in all, in kB, where there are projects.
    pub disks: Vec<(HostId, (u64, u64))>,
    /// What could not be looked at.
    pub problems: Vec<String>,
}

/// Written by tools, and by nothing else. `dist`, `build` and `out` are not here: people keep things in those.
const BUILT: [&str; 10] = [".next", ".nuxt", ".output", ".svelte-kit", ".astro", ".turbo", ".parcel-cache", ".angular", "storybook-static", "coverage"];
const LOCKS: [&str; 6] = ["package-lock.json", "npm-shrinkwrap.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb"];
/// Branches that stay, merged or not.
const KEPT: [&str; 11] = ["main", "master", "develop", "development", "dev", "staging", "stage", "production", "prod", "release", "gh-pages"];
/// Less is not worth a line. A link to a folder elsewhere stays below it too.
const LEAST_KB: u64 = 1024;
const SHORT: Duration = Duration::from_secs(20);
const LONG: Duration = Duration::from_secs(900);

struct Seen {
    things: Vec<Thing>,
    glances: Vec<Glance>,
    /// The repository, which several projects can share.
    repo: String,
}

fn names(host: &dyn Host, folder: &str) -> Result<Vec<String>, String> {
    ask(host, &Files::Names { path: folder.into() })
}
fn git(host: &dyn Host, p: &Project, argv: &[&str]) -> Result<String, String> {
    let all: Vec<&str> = ["git", "--no-optional-locks"].iter().chain(argv).copied().collect();
    must(host, &p.path, &all, SHORT)
}

/// Whether Git ignores all of a folder: then it holds nothing a person committed or is about to.
fn ignored(host: &dyn Host, p: &Project, path: &str) -> bool {
    // `check-ignore` does not take names literally, which `--` asks for in `must`.
    git(host, p, &["check-ignore", "-q", &format!("./{path}")]).is_ok() && git(host, p, &["ls-files", "--", path]).is_ok_and(|t| t.trim().is_empty())
}

/// The folders of these names in the project and the packages of its workspace, below it.
fn below(host: &dyn Host, p: &Project, wanted: &[&str]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let members = workspaces::of(host, &p.path).unwrap_or_default().into_iter().map(|m| m.dir).filter(|d| !d.is_empty());
    for dir in std::iter::once(String::new()).chain(members) {
        let (at, before) = if dir.is_empty() { (p.path.clone(), dir) } else { (format!("{}/{dir}", p.path), format!("{dir}/")) };
        out.extend(names(host, &at)?.into_iter().filter(|n| wanted.contains(&n.as_str())).map(|n| format!("{before}{n}")));
    }
    out.sort();
    Ok(out)
}
fn weigh(host: &dyn Host, p: &Project, folders: &mut Vec<String>) -> Result<u64, String> {
    let mut all = 0;
    let mut keep = Vec::new();
    for f in folders.drain(..) {
        let kb = ask::<Option<u64>>(host, &Files::Size { path: format!("{}/{f}", p.path) })?.unwrap_or(0);
        if kb >= LEAST_KB {
            all += kb;
            keep.push(f);
        }
    }
    *folders = keep;
    Ok(all)
}

/// The folders behind a thing of a project, and how large they are.
fn folders(host: &dyn Host, p: &Project, kind: Kind, repo: bool) -> Result<(Vec<String>, u64), String> {
    let mut all = below(host, p, if kind == Kind::Build { &BUILT } else { &["node_modules"] })?;
    // Without a repository only the names that nobody uses for anything else count.
    // One that is reached through a link belongs to something else.
    let mut all: Vec<String> = ask(host, &Files::Own { folder: p.path.clone(), paths: std::mem::take(&mut all) })?;
    all.retain(|f| if repo { ignored(host, p, f) } else { f.rsplit('/').next().is_some_and(|n| n.starts_with('.') || n == "node_modules") });
    let kb = weigh(host, p, &mut all)?;
    Ok((all, kb))
}

/// The folders of a project that can be made again, for a backup to leave out, and how large they are.
pub(crate) fn spare(host: &dyn Host, p: &Project, repo: bool) -> Result<(Vec<String>, u64), String> {
    let (mut all, mut kb) = folders(host, p, Kind::Build, repo)?;
    // Without a lockfile a new install could give other versions.
    if names(host, &p.path)?.iter().any(|n| LOCKS.contains(&n.as_str())) {
        let (more, n) = folders(host, p, Kind::Packages, repo)?;
        all.extend(more);
        kb += n;
    }
    all.sort();
    Ok((all, kb))
}

/// Why nothing of a project can go now. `name` is empty for the project itself, and otherwise one in it or around it, which
/// can use the same folders.
fn in_use(store: &dyn Store, p: &Project, s: &Result<Status, String>, name: &str) -> Result<Option<String>, String> {
    let s = match s {
        Ok(s) => s,
        Err(e) if name.is_empty() => return Err(e.clone()),
        Err(_) => return Ok(Some(format!("{name} is in the same folder and could not be looked at"))),
    };
    let runs = s.port_open || s.service.as_ref().is_some_and(|v| v.alive);
    let waits = store.load_patches(&p.id)?.first().is_some_and(|l| matches!(l.stage, Stage::Begun | Stage::Applied | Stage::Interrupted));
    Ok(match (runs, waits, name) {
        (true, _, "") => Some("Stop it first".into()),
        (true, _, n) => Some(format!("Stop {n} first")),
        (_, true, "") => Some("An update waits to be finished".into()),
        (_, true, n) => Some(format!("An update of {n} waits to be finished")),
        _ => None,
    })
}
/// The other projects in this one's folder, or around it.
fn near<'a>(all: &'a [Project], p: &'a Project) -> impl Iterator<Item = &'a Project> {
    all.iter().filter(move |o| o.id != p.id && o.host == p.host && overlap(&p.host, &o.path, &p.path))
}

/// `busy` is why its folders cannot go now.
fn project(host: &dyn Host, p: &Project, s: &Status, busy: Option<String>, only: Option<Kind>) -> Result<Seen, String> {
    let mut out = Seen { things: Vec::new(), glances: Vec::new(), repo: String::new() };
    let repo = s.git.is_some();
    let used_ms = git(host, p, &["log", "-1", "--format=%ct"]).ok().and_then(|t| t.trim().parse::<u64>().ok()).map(|t| t * 1000);
    for kind in [Kind::Build, Kind::Packages].into_iter().filter(|k| only.is_none_or(|o| o == *k)) {
        let (all, kb) = folders(host, p, kind, repo)?;
        if all.is_empty() {
            continue;
        }
        let here = names(host, &p.path)?;
        let lock = LOCKS.iter().find(|l| here.iter().any(|n| n == *l));
        let blocked = busy.clone().or_else(|| (kind == Kind::Packages && lock.is_none()).then(|| "Without a lockfile, a new install could differ".into()));
        let note = if kind == Kind::Packages && lock == Some(&"pnpm-lock.yaml") { "Frees less: pnpm shares these files" } else { "" };
        out.things.push(Thing { id: format!("{}:{}", if kind == Kind::Build { "build" } else { "packages" }, p.id), kind, project: Some(p.id.clone()), host: p.host.clone(), what: all.join(", "), folders: all, note: note.into(), kb: Some(kb), used_ms, blocked });
    }
    if repo && only.is_none_or(|o| o == Kind::Branch) {
        out.repo = git(host, p, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?.trim().into();
        // The rest is still worth showing.
        if let Err(e) = branches(host, p, s, &mut out) {
            out.glances.push(Glance { project: p.id.clone(), text: format!("Branches could not be compared: {e}"), git: true });
        }
    }
    if repo && only.is_none() {
        let stashes = git(host, p, &["stash", "list", "--format=%ct"])?.lines().count();
        if stashes > 0 {
            out.glances.push(Glance { project: p.id.clone(), text: if stashes == 1 { "1 stash".into() } else { format!("{stashes} stashes") }, git: true });
        }
    }
    Ok(out)
}

fn branches(host: &dyn Host, p: &Project, s: &Status, out: &mut Seen) -> Result<(), String> {
    let now = s.git.as_ref().and_then(|g| g.branch.as_deref());
    let refs = git(host, p, &["for-each-ref", "--format=%(refname:short)", "refs/heads"])?;
    let main = git(host, p, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).ok().map(|t| t.trim().to_string())
        // It can name a branch that the remote no longer has.
        .filter(|m| git(host, p, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{m}")]).is_ok())
        .or_else(|| ["main", "master"].iter().find(|m| refs.lines().any(|r| r == **m)).map(|m| m.to_string()));
    // An empty repository has no commit to compare with.
    let Some(main) = main.filter(|_| !refs.trim().is_empty()) else { return Ok(()) };
    // One that is checked out in another folder is in use.
    let merged = git(host, p, &["for-each-ref", &format!("--merged={main}"), "--format=%(refname:short)%09%(committerdate:unix)%09%(worktreepath)", "refs/heads"])?;
    for l in merged.lines() {
        let mut parts = l.split('\t');
        let (Some(name), at, tree) = (parts.next(), parts.next(), parts.next().unwrap_or("")) else { continue };
        // The person's own copy of the main branch stays, whatever it is called.
        if Some(name) == now || main == name || main.split_once('/').is_some_and(|m| m.1 == name) || !tree.is_empty() || KEPT.contains(&name) || ["release/", "archive/"].iter().any(|b| name.starts_with(b)) || name.starts_with('-') {
            continue;
        }
        let used_ms = at.and_then(|t| t.parse::<u64>().ok()).map(|t| t * 1000);
        out.things.push(Thing { id: format!("branch:{}:{name}", p.id), kind: Kind::Branch, project: Some(p.id.clone()), host: p.host.clone(), what: name.into(), folders: vec![], note: format!("All of it is in {main}"), kb: None, used_ms, blocked: None });
    }
    Ok(())
}

/// npm's and pnpm's own stores, and where each is. `used` are those the projects on this machine were installed
/// from, or None when that could not be read.
fn caches(host: &dyn Host, id: &HostId, used: Option<&BTreeSet<String>>) -> Vec<(Thing, String)> {
    let on = match id { HostId::Local => String::new(), HostId::Wsl(d) => format!("@{d}") };
    let mut found = Vec::new();
    for tool in ["npm", "pnpm"] {
        let Some(folder) = store_of(host, tool) else { continue };
        found.push((tool.to_string(), folder.clone(), if tool == "pnpm" { "Only what no project uses goes, so it frees less than this" } else { "Everything npm has downloaded" }));
        // Each generation of pnpm has a store of its own beside the others, and leaves it behind.
        let Some((all, now)) = folder.rsplit_once(['/', '\\']).filter(|_| tool == "pnpm") else { continue };
        for old in names(host, all).unwrap_or_default().into_iter().filter(|n| n != now && generation(n)) {
            let at = format!("{all}/{old}");
            // With `links` in it, projects anywhere on the machine may run from it directly.
            let theirs = names(host, &at).is_ok_and(|n| n.iter().any(|x| x == "files") && !n.iter().any(|x| x == "links"));
            if theirs && used.is_some_and(|u| !u.contains(&old)) {
                found.push((format!("pnpm {old}"), at, "Left by another version of pnpm. No project in UanOps uses it"));
            }
        }
    }
    found.into_iter().filter_map(|(what, folder, note)| {
        let kb = ask::<Option<u64>>(host, &Files::Size { path: folder.clone() }).ok()?.filter(|kb| *kb >= LEAST_KB)?;
        Some((Thing { id: format!("cache:{}{on}", what.replace(' ', "-")), kind: Kind::Cache, project: None, host: id.clone(), what, folders: vec![], note: note.into(), kb: Some(kb), used_ms: None, blocked: None }, folder))
    }).collect()
}
/// `v10`
fn generation(name: &str) -> bool {
    name.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
/// The generations of pnpm's store that these projects were installed from. None when one of them could not be read.
fn stores(hosts: &Hosts, r: &Registry, id: &HostId) -> Result<Option<BTreeSet<String>>, String> {
    let host = hosts.get(id)?;
    let here: Vec<&Project> = r.projects.iter().filter(|p| p.host == *id).collect();
    Ok(parallel(&here, 4, |p| {
        let text = match host.read_file(&format!("{}/node_modules/.modules.yaml", p.path)) {
            Ok(t) => t,
            // Not there: on Windows the folder it would be in has a number of its own.
            Err(e) if ["os error 2)", "os error 3)"].iter().any(|n| e.contains(n)) => return Some(None),
            Err(_) => return None,
        };
        // YAML or JSON, by version.
        let line = text.lines().find(|l| l.trim_start().trim_start_matches('"').starts_with("storeDir"));
        Some(line.and_then(|l| l.trim_end_matches([',', '"', '\'', ' ']).rsplit(['/', '\\']).next()).filter(|n| generation(n)).map(String::from))
    }).into_iter().collect::<Option<Vec<_>>>().map(|all| all.into_iter().flatten().collect()))
}
fn store_of(host: &dyn Host, tool: &str) -> Option<String> {
    files::which(host, tool).ok().flatten()?;
    let out = tool_run(host, if tool == "npm" { &["npm", "config", "get", "cache"] } else { &["pnpm", "store", "path"] }, SHORT, &Cancel::default()).ok()?;
    let path = out.lines().map(str::trim).rfind(|l| !l.is_empty())?.to_string();
    let absolute = path.starts_with('/') || path.get(1..3).is_some_and(|x| x == ":\\" || x == ":/");
    absolute.then(|| if tool == "npm" { format!("{path}/_cacache") } else { path })
}
fn tool_run(host: &dyn Host, argv: &[&str], timeout: Duration, cancel: &Cancel) -> Result<String, String> {
    // Not to wait for an answer about fetching the tool itself.
    let out = host.run(&Run::new(argv.iter().copied()).env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0").timeout(timeout), cancel)?;
    if out.ok() { Ok(out.stdout) } else { Err(out.stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("it failed without saying why").trim().to_string()) }
}

/// Looks at everything. Takes a while: `tell` hears how many parts of how many are done.
pub fn look(hosts: &Hosts, store: &dyn Store, r: &Registry, cancel: &Cancel, tell: &(dyn Fn(usize, usize) + Sync)) -> Look {
    let mut ids: Vec<HostId> = r.projects.iter().map(|p| p.host.clone()).collect();
    ids.sort();
    ids.dedup();
    let (all, done) = (r.projects.len() + ids.len(), AtomicUsize::new(0));
    tell(0, all);
    let step = || tell(done.fetch_add(1, Ordering::Relaxed) + 1, all);
    let states: Vec<(&Project, Result<Status, String>)> = r.projects.iter().zip(status::read_all(hosts, r)).collect();
    let mut out = Look { at_ms: now_ms(), ..Look::default() };
    let (seen, machines) = std::thread::scope(|t| {
        // The caches are single large folders, so they are measured beside the projects.
        let machines = t.spawn(|| parallel(&ids, 2, |id| {
            let found = hosts.get(id).and_then(|h| Ok((caches(h.as_ref(), id, stores(hosts, r, id)?.as_ref()), ask::<Load>(h.as_ref(), &Files::Load).ok())));
            step();
            found
        }));
        let seen = parallel(&states, 4, |(p, s)| {
            let found = if cancel.is_set() { Err("cancelled".into()) } else { s.as_ref().map_err(Clone::clone).and_then(|now| {
                let near: Vec<&str> = near(&r.projects, p).map(|o| o.id.as_str()).collect();
                let around = states.iter().filter(|(o, _)| near.contains(&o.id.as_str())).map(|(o, s)| (*o, s, o.name.as_str()));
                let busy = std::iter::once((*p, s, "")).chain(around).map(|(o, s, name)| in_use(store, o, s, name)).collect::<Result<Vec<_>, _>>()?;
                project(hosts.get(&p.host)?.as_ref(), p, now, busy.into_iter().flatten().next(), None)
            }) };
            step();
            found
        });
        (seen, machines.join().unwrap_or_default())
    });
    let mut repos = BTreeSet::new();
    for ((p, _), found) in states.iter().zip(seen) {
        match found {
            Ok(f) => {
                let first = f.repo.is_empty() || repos.insert((p.host.clone(), f.repo));
                out.things.extend(f.things.into_iter().filter(|t| first || t.kind != Kind::Branch));
                out.glances.extend(f.glances.into_iter().filter(|_| first));
            }
            Err(e) => out.glances.push(Glance { project: p.id.clone(), text: format!("Could not be looked at: {e}"), git: false }),
        }
    }
    for (id, found) in ids.iter().zip(machines) {
        match found {
            Ok((things, load)) => {
                out.things.extend(things.into_iter().map(|t| t.0));
                out.disks.extend(load.map(|l| (id.clone(), l.disk)));
            }
            Err(e) => out.problems.push(e),
        }
    }
    out.things.sort_by(|a, b| (a.kind, a.blocked.is_some(), b.kb, &a.id).cmp(&(b.kind, b.blocked.is_some(), a.kb, &b.id)));
    out
}

/// Removes one thing, and says how many kB that freed. It is looked at again first.
pub fn remove(hosts: &Hosts, store: &dyn Store, thing: &Thing, cancel: &Cancel) -> Result<u64, String> {
    let r = remove_unseen(hosts, store, thing, cancel);
    let name = if thing.kind == Kind::Cache { format!("{} cache", thing.what) } else { thing.what.clone() };
    let area = if thing.kind == Kind::Branch { Area::Git } else { Area::Projects };
    match &r {
        Ok((kb, said)) => note(store, area, thing.project.as_deref(), How::Done, &format!("Removed {name}{}", if thing.kind == Kind::Branch { String::new() } else { format!(", {}", size(*kb)) }), said),
        Err(e) => note(store, area, thing.project.as_deref(), How::Failed, &format!("Could not remove {name}"), e),
    }
    r.map(|x| x.0)
}
fn remove_unseen(hosts: &Hosts, store: &dyn Store, thing: &Thing, cancel: &Cancel) -> Result<(u64, String), String> {
    let host = hosts.get(&thing.host)?;
    let host = host.as_ref();
    if thing.kind == Kind::Cache {
        let r = store.load_registry()?;
        // An install that is under way reads them.
        let _locks = locks(store, r.projects.iter().filter(|p| p.host == thing.host))?;
        let used = stores(hosts, &r, &thing.host)?;
        let (now, folder) = caches(host, &thing.host, used.as_ref()).into_iter().find(|(t, _)| t.id == thing.id && t.what == thing.what).ok_or("it is not there any more, or is in use")?;
        match now.what.as_str() {
            "npm" => tool_run(host, &["npm", "cache", "clean", "--force"], LONG, cancel)?,
            "pnpm" => tool_run(host, &["pnpm", "store", "prune"], LONG, cancel)?,
            _ => files::remove(host, folder.clone()).map(|()| String::new())?,
        };
        let left = ask::<Option<u64>>(host, &Files::Size { path: folder })?.unwrap_or(0);
        return Ok((now.kb.unwrap_or(0).saturating_sub(left), String::new()));
    }
    let id = thing.project.as_deref().ok_or("it belongs to no project")?;
    let r = store.load_registry()?;
    let p = r.projects.iter().find(|p| p.id == id && p.host == thing.host).ok_or("the project is not in the list any more")?;
    let all: Vec<Project> = std::iter::once(p).chain(near(&r.projects, p)).cloned().collect();
    // Nothing is started, updated or reinstalled meanwhile, also not by a project in the same folders.
    let _locks = locks(store, all.iter())?;
    let states = status::read_all(hosts, &Registry { categories: Vec::new(), projects: all.clone() });
    let mut busy = None;
    for (n, (o, s)) in all.iter().zip(&states).enumerate() {
        busy = busy.or(in_use(store, o, s, if n == 0 { "" } else { &o.name })?);
    }
    let s = states.into_iter().next().ok_or("its state could not be read")??;
    let now = project(host, p, &s, busy, Some(thing.kind))?.things.into_iter().find(|t| t.id == thing.id && t.what == thing.what && t.folders == thing.folders).ok_or("it changed meanwhile. Look again.")?;
    if let Some(why) = now.blocked {
        return Err(why);
    }
    if thing.kind == Kind::Branch {
        // Git itself refuses with a small -d when commits would be lost. It answers with the commit, to make it again from.
        return Ok((0, git(host, p, &["branch", "-d", "--", &now.what])?.trim().into()));
    }
    for f in &now.folders {
        files::remove_in(host, &p.path, f)?;
    }
    Ok((now.kb.unwrap_or(0), String::new()))
}

/// What of one project can be made again. [`remove`] looks again whether it can go.
pub fn of(hosts: &Hosts, id: &str, store: &dyn Store) -> Result<Vec<Thing>, String> {
    let p = store.load_registry()?.get(id).cloned().ok_or(format!("no project `{id}`"))?;
    let host = hosts.get(&p.host)?;
    let s = status::read_all(hosts, &Registry { categories: Vec::new(), projects: vec![p.clone()] }).into_iter().next().ok_or("its state could not be read")??;
    let mut all = Vec::new();
    for kind in [Kind::Build, Kind::Packages] {
        all.extend(project(host.as_ref(), &p, &s, None, Some(kind))?.things);
    }
    // Those that cannot be made again as they are, whatever else is going on.
    all.retain(|t| t.blocked.is_none());
    Ok(all)
}

fn locks<'a>(store: &dyn Store, all: impl Iterator<Item = &'a Project>) -> Result<Vec<Lock>, String> {
    all.map(|p| store.lock_patches(&p.id)?.ok_or(format!("the packages of {} are being changed right now", p.name))).collect()
}

/// For people.
pub fn size(kb: u64) -> String {
    match kb {
        0..1024 => format!("{kb} kB"),
        1024..1_048_576 => format!("{} MB", kb / 1024),
        _ => format!("{:.1} GB", kb as f64 / 1_048_576.0),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::store::JsonStore;
    use std::path::Path;

    fn sh(dir: &Path, line: &str) {
        let ok = std::process::Command::new("sh").args(["-ec", line]).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
        assert!(ok.status.success(), "{line}: {}", String::from_utf8_lossy(&ok.stderr));
    }
    /// `app` has build output, packages, a committed `coverage`, merged and unmerged branches, and a stash.
    fn setup(name: &str) -> (std::path::PathBuf, Hosts, JsonStore, Registry) {
        let dir = std::env::temp_dir().join(format!("uanops-tidy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).unwrap();
        sh(&dir.join("app"), "git init -qb main; git config user.email a@b.c; git config user.name A
            mkdir -p .next node_modules/x coverage dist .turbo; for d in .next node_modules/x coverage dist; do head -c 2000000 /dev/zero > $d/big; done; echo x > .turbo/small
            printf '.next\\nnode_modules\\ndist\\n.turbo\\n' > .gitignore; echo '{}' > package.json; echo '{}' > package-lock.json
            git add -A; git commit -qm one; git branch done/one; git branch release/1; git branch archive/old; git branch 'odd;name'; git branch staging
            git checkout -qb open; echo 1 > a; git add a; git commit -qm two; git checkout -q main; echo 2 > package.json; git stash -q");
        let store = JsonStore::new(dir.join("data"));
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "app", "name": "App", "path": dir.join("app"), "port": 1, "category": "X" })).unwrap();
        let r = Registry { categories: vec!["X".into()], projects: vec![p] };
        store.save_registry(&r).unwrap();
        (dir, Hosts::new(None), store, r)
    }
    fn mine(l: &Look) -> Vec<(&str, &str)> {
        l.things.iter().filter(|t| t.kind != Kind::Cache).map(|t| (t.id.as_str(), t.what.as_str())).collect()
    }

    #[test]
    fn offers_only_what_can_be_made_again() {
        let (dir, hosts, store, r) = setup("look");
        let l = look(&hosts, &store, &r, &Cancel::default(), &|_, _| {});
        // Not `coverage`, which is committed, `dist`, which anyone may use, or `.turbo`, which is next to nothing.
        assert_eq!(mine(&l), [("build:app", ".next"), ("packages:app", "node_modules"), ("branch:app:done/one", "done/one"), ("branch:app:odd;name", "odd;name")]);
        assert!(l.things.iter().all(|t| t.blocked.is_none()) && l.things[0].kb.unwrap() > 1900);
        assert_eq!(l.glances, [Glance { project: "app".into(), text: "1 stash".into(), git: true }]);
        assert_eq!(l.disks.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn looks_again_before_it_removes() {
        let (dir, hosts, store, r) = setup("remove");
        let app = dir.join("app");
        let l = look(&hosts, &store, &r, &Cancel::default(), &|_, _| {});
        let thing = |id: &str| l.things.iter().find(|t| t.id == id).unwrap().clone();
        let go = |t: &Thing| remove(&hosts, &store, t, &Cancel::default());

        assert!(go(&thing("build:app")).unwrap() > 1900);
        assert!(!app.join(".next").exists() && app.join("node_modules/x/big").exists());
        assert_eq!(go(&thing("build:app")).unwrap_err(), "it changed meanwhile. Look again.");
        // Something else than what was offered.
        assert!(go(&Thing { what: "../data".into(), ..thing("packages:app") }).is_err());

        sh(&app, "mv package-lock.json x");
        assert!(go(&thing("packages:app")).unwrap_err().starts_with("Without a lockfile"));
        sh(&app, "mv x package-lock.json; git add -f node_modules/x/big");
        assert!(go(&thing("packages:app")).is_err(), "part of it is committed now");
        sh(&app, "git rm -q --cached node_modules/x/big");
        let lock = store.lock_patches("app").unwrap();
        assert!(go(&thing("packages:app")).unwrap_err().contains("being changed"));
        drop(lock);
        go(&thing("packages:app")).unwrap();
        assert!(!app.join("node_modules").exists());

        sh(&app, "git checkout -q done/one; echo 3 > b; git add b; git commit -qm three; git checkout -q main");
        assert!(go(&thing("branch:app:done/one")).is_err(), "it has a commit of its own now");
        go(&thing("branch:app:odd;name")).unwrap();
        sh(&app, "git rev-parse -q --verify done/one; ! git rev-parse -q --verify 'odd;name'; git rev-parse -q --verify open");
        assert!(store.events().iter().any(|e| e.text == "Removed odd;name" && e.detail.contains("(was ")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_a_folder_that_is_only_linked() {
        let (dir, hosts, store, r) = setup("link");
        sh(&dir, "mv app/node_modules shared; ln -s ../shared app/node_modules; printf node_modules >> app/.git/info/exclude");
        let l = look(&hosts, &store, &r, &Cancel::default(), &|_, _| {});
        assert!(!mine(&l).iter().any(|t| t.0 == "packages:app"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stays_inside_the_project() {
        let (dir, hosts, store, mut r) = setup("inside");
        // A name with a comma in it, a package behind a link, and a second project in the folder of the first.
        sh(&dir, "mkdir -p victim/node_modules 'app/src, y/node_modules' 'app/x, ../victim' app/src app/web/.next app/web/node_modules; echo {} > victim/package.json; echo {} > 'app/src, y/package.json'; echo {} > app/web/package.json
            for d in victim/node_modules 'app/src, y/node_modules' app/web/.next app/web/node_modules; do head -c 2000000 /dev/zero > \"$d/big\"; done; echo mine > app/src/mine
            ln -s ../victim app/lib; echo '{\"workspaces\":[\"src, y\",\"lib\",\"web\"]}' > app/package.json; rm -rf app/.git");
        let web = Project { id: "web".into(), name: "Web".into(), path: format!("{}/web", r.projects[0].path), port: 2, ..r.projects[0].clone() };
        r.projects.push(web);
        store.save_registry(&r).unwrap();
        let l = look(&hosts, &store, &r, &Cancel::default(), &|_, _| {});
        let packages = l.things.iter().find(|t| t.id == "packages:app").unwrap();
        assert_eq!(packages.folders, ["node_modules", "src, y/node_modules", "web/node_modules"]);
        let lock = store.lock_patches("web").unwrap();
        assert!(remove(&hosts, &store, packages, &Cancel::default()).unwrap_err().contains("Web"));
        drop(lock);
        remove(&hosts, &store, packages, &Cancel::default()).unwrap();
        sh(&dir, "test -f victim/node_modules/big; test -f app/src/mine; test -f victim/package.json; ! test -e 'app/src, y/node_modules'");
        // One that runs in it keeps both.
        let busy = |s: Result<Status, String>| in_use(&store, &r.projects[1], &s, "Web").unwrap();
        assert_eq!(busy(Ok(Status { port_open: true, git: None, service: None })).unwrap(), "Stop Web first");
        assert!(busy(Err("gone".into())).is_some());
        assert_eq!(near(&r.projects, &r.projects[0]).map(|p| p.id.as_str()).collect::<Vec<_>>(), ["web"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_main_branch_whatever_its_name() {
        let (dir, hosts, store, r) = setup("trunk");
        sh(&dir, "cd app; git branch -m main trunk; git clone -q --bare . ../up.git; git remote add origin ../up.git; git fetch -q; git remote set-head origin trunk; git checkout -qb feature");
        let branches = |l: &Look| l.things.iter().filter(|t| t.kind == Kind::Branch).map(|t| t.what.clone()).collect::<Vec<_>>();
        assert_eq!(branches(&look(&hosts, &store, &r, &Cancel::default(), &|_, _| {})), ["done/one", "odd;name"]);
        // The remote renamed it, and `origin/HEAD` still says the old name.
        sh(&dir, "git -C up.git branch -m trunk main; cd app; git fetch -q --prune; git branch -m trunk main");
        let l = look(&hosts, &store, &r, &Cancel::default(), &|_, _| {});
        assert!(mine(&l).iter().any(|t| t.0 == "build:app") && branches(&l).contains(&"done/one".to_string()), "{l:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn offers_a_store_that_no_project_was_installed_from() {
        let (dir, hosts, _, r) = setup("store");
        sh(&dir, "printf '{\n  \"storeDir\": \"/x/store/v10\",\n  \"a\": 1\n}' > app/node_modules/.modules.yaml");
        assert_eq!(stores(&hosts, &r, &HostId::Local).unwrap(), Some(["v10".to_string()].into()));
        sh(&dir, "printf 'packageManager: x\nstoreDir: /x/store/v3\n' > app/node_modules/.modules.yaml");
        assert_eq!(stores(&hosts, &r, &HostId::Local).unwrap(), Some(["v3".to_string()].into()));
        sh(&dir, "rm app/node_modules/.modules.yaml; mkdir app/node_modules/.modules.yaml");
        assert_eq!(stores(&hosts, &r, &HostId::Local).unwrap(), None, "not known is not the same as not used");
        assert!(generation("v3") && !generation("v") && !generation("v3-mine") && !generation("projects"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sizes_for_people() {
        assert_eq!([500, 2048, 3_145_728].map(size), ["500 kB", "2 MB", "3.0 GB"]);
    }
}
