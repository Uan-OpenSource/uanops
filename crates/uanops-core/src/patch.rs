//! Applying updates to one project, in its own folder. That folder is the development environment: a patch is
//! installed and checked there, can be tried there, and is committed or undone afterwards, when a person says so.
//! Patching several projects is this, once for each.
use crate::along;
use crate::builds::{self, Built, Rule};
use crate::events::{Area, How, note, told};
use crate::stale::{MARK, Stale, locked, stale};
use crate::lint::{self, Linted, NoLint};
use crate::record;
use crate::refused;
use crate::tools::{self, Gate, Mend, Scanner};
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Output, Run, RunLog};
use crate::hosts::Hosts;
use crate::managers;
use crate::pages;
use crate::packages::{self, Fix, Severity, Size, Update, compare, now_ms};
use crate::project::{self, Task, must, on_branch};
use crate::registry::Project;
use crate::store::Store;
use crate::workspaces::{self, Ask, Member};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const INSTALL: Duration = Duration::from_secs(600);
const CHECK: Duration = Duration::from_secs(900);
const SHORT: Duration = Duration::from_secs(30);
/// What an update can change, and so what undo puts back and a commit takes.
const FILES: [&str; 6] = ["package-lock.json", "pnpm-lock.yaml", "pnpm-workspace.yaml", "yarn.lock", "bun.lock", "bun.lockb"];
const KEEP: usize = 50;

/// One change to package.json.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub package: String,
    pub from: Option<String>,
    /// None for the latest.
    pub to: Option<String>,
    /// Forces the version of a package the project does not ask for itself.
    pub forced: bool,
    /// Worst vulnerability it is meant to fix, and in which packages.
    pub severity: Option<Severity>,
    pub fixes: BTreeSet<String>,
    /// What is on disk afterwards. Only for what the project asks for itself: others can be there several times.
    pub now: Option<String>,
    /// What was done with its override, when that is all that was done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mended: Option<String>,
}

/// An update that was asked for and not made as asked, because the gate would refuse a version this new.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub package: String,
    /// What is too new: the package itself, or the one that has to be updated for it.
    pub needs: String,
    pub version: String,
    pub until_ms: u64,
    /// The older version it went to instead; None when it was left out.
    #[serde(default)]
    pub took: Option<String>,
}
impl Skipped {
    pub fn what(&self) -> String {
        if self.needs == self.package { format!("{} is too new", self.version) } else { format!("{} {} is too new", self.needs, self.version) }
    }
    pub fn told(&self) -> String {
        let how = self.took.as_ref().map_or("was left out".into(), |v| format!("went to {v}"));
        format!("{} {how}: {}. {}.", self.package, self.what(), self.when())
    }
    /// Whole hours from now, rounded up.
    pub fn hours(&self) -> u64 {
        self.until_ms.saturating_sub(now_ms()).div_ceil(3_600_000)
    }
    pub fn when(&self) -> String {
        match self.hours() {
            0 => "Try again now".into(),
            1 => "Try again in an hour".into(),
            h => format!("Try again in {h} hours"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    /// None when it was not run.
    pub before: Option<bool>,
    pub after: Option<bool>,
    /// The end of what it printed, when it failed after the update.
    pub output: String,
}
impl Check {
    pub fn broke(&self) -> bool {
        self.before != Some(false) && self.after == Some(false)
    }
    /// Why it cannot pass whatever is updated, and what to do about it, where that is known.
    pub fn hint(&self) -> Option<&'static str> {
        // Next.js takes the word for a folder now, which its message does not make clear.
        let gone = self.output.contains("next lint") && ["Invalid project directory provided", "error: unknown option"].iter().any(|e| self.output.contains(e));
        (self.after == Some(false) && gone).then_some("Next.js 16 removed \"next lint\", so this cannot run. Commit or undo this update first, then set up Biome here.")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Packages are being changed right now.
    Begun,
    /// UanOps was closed, or failed, in the middle of that. `undo` puts everything back.
    Interrupted,
    /// In the folder, not committed yet.
    Applied,
    Committed,
    Undone,
    /// The files were changed again, and committed, outside this.
    Replaced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    pub at_ms: u64,
    pub stage: Stage,
    pub changes: Vec<Change>,
    pub checks: Vec<Check>,
    /// Packages it was meant to fix that are still reported.
    pub still: Vec<String>,
    /// The scan afterwards could not check everything, so there may be more of them.
    #[serde(default)]
    pub unsure: bool,
    #[serde(default)]
    pub skipped: Vec<Skipped>,
    /// Anything else worth knowing.
    pub notes: Vec<String>,
    /// Of the dependency files as the update left them.
    pub fingerprint: String,
    pub pull_request: Option<String>,
    /// When it set up a linter instead of updating packages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linted: Option<Linted>,
    /// The packages with install scripts that were there before, for an undo. None in updates from before this was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<Vec<Built>>,
    /// Why it could not be put back. None when UanOps was closed in the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<String>,
}
impl Patch {
    /// Its packages are what the project has now, or had until someone changed them again.
    pub fn kept(&self) -> bool {
        matches!(self.stage, Stage::Applied | Stage::Committed | Stage::Replaced)
    }
    /// Whether this file of the project, once changed, goes into the commit of the update.
    pub fn owns(&self, file: &str) -> bool {
        self.fingerprint.lines().any(|l| l.split_once(' ').is_some_and(|l| l.1 == file)) || self.linted.is_some() && file == lint::CONFIG
    }
    pub fn broke(&self) -> bool {
        self.checks.iter().any(Check::broke)
    }
    /// Everything that was to be fixed is fixed, and nothing that worked stopped working.
    pub fn good(&self) -> bool {
        !self.broke() && self.still.is_empty()
    }
    fn failing(&self, broke: bool) -> Option<String> {
        let all: Vec<_> = self.checks.iter().filter(|c| c.after == Some(false) && c.broke() == broke).map(|c| c.name.as_str()).collect();
        (!all.is_empty()).then(|| format!("{} {}", all.join(", "), if all.len() == 1 { "fails" } else { "fail" }))
    }
    /// Why it may not be committed along with others.
    pub fn doubt(&self) -> Option<String> {
        match self.stage {
            Stage::Applied => {}
            Stage::Interrupted => return Some(if self.stuck.is_some() { "The update could not be put back" } else { "The update was interrupted" }.into()),
            _ => return Some("No update is waiting".into()),
        }
        self.failing(true).map(|f| format!("{f} since the update")).or_else(|| (!self.still.is_empty()).then(|| format!("Still vulnerable: {}", self.still.join(", "))))
    }
    /// What someone has to know, and choose, before it is committed along with others.
    pub fn caution(&self) -> Option<String> {
        self.failing(false).map(|f| format!("{f}, as before")).or_else(|| self.unsure.then(|| "Not everything could be scanned".into())).or_else(|| self.checks.is_empty().then(|| "No checks ran".into()))
    }
}

/// How an update is made, or why it cannot be.
pub fn change(u: &Update) -> Result<Vec<Change>, String> {
    if u.held {
        return Err("on hold".into());
    }
    let fixes: BTreeSet<String> = u.severity.map(|_| u.package.clone()).into_iter().collect();
    let new = |package: &str, from: Option<String>, to: Option<String>, forced: bool| Change { package: package.into(), from, to, forced, severity: u.severity, fixes: fixes.clone(), now: None, mended: None };
    let own = |to: Option<String>, forced| new(&u.package, u.from.clone(), to, forced);
    let mut out = Vec::new();
    for f in u.fixes.iter().chain(u.fix.iter().filter(|_| u.fixes.is_empty())) {
        match f {
            Fix::None => {}
            Fix::Update { to } => out.push(own(to.clone().or(u.to.clone()), false)),
            Fix::Override { to: Some(to) } => out.push(own(Some(to.clone()), true)),
            Fix::Override { to: None } => {}
            Fix::Parent { name, to } => {
                out.push(new(name, None, Some(to.clone()), false));
                // Only a package the project also asks for itself is listed as outdated.
                if u.to.is_some() {
                    out.push(own(u.to.clone(), false));
                }
            }
        }
    }
    match (&u.fix, out.is_empty()) {
        (None, _) => Ok(vec![own(u.to.clone(), false)]),
        (_, true) => Err("no fix yet".into()),
        _ => Ok(out),
    }
}

/// Which of these updates would be refused now for being too new, for the list to say so before anyone tries them.
/// Empty when that cannot be told: the install is watched all the same.
pub(crate) fn waits(host: &dyn Host, p: &Project, manager: &str, updates: &[Update], cancel: &Cancel) -> Vec<Skipped> {
    let refused = !p.gates.is_empty() || manager == "yarn";
    if !refused || managers::may_ask(host, &p.path, manager).is_err() {
        return Vec::new();
    }
    let (gate, wait) = (tools::gate(host, p).ok().flatten(), usable(host, p, manager, cancel).ok().flatten());
    let able: Vec<Update> = updates.iter().filter(|u| change(u).is_ok()).cloned().collect();
    if able.is_empty() || gate.is_none() && wait.is_none() {
        return Vec::new();
    }
    hold_back(host, p, gate, wait.as_ref(), &able, cancel).map_or(Vec::new(), |(_, skipped)| skipped)
}
fn still(k: &Skipped, u: &Update) -> bool {
    k.package == u.package && k.hours() > 0 && (k.needs != k.package || u.to.as_ref().is_none_or(|t| *t == k.version))
}
/// What keeps this update from being made at all for now: found by the scan, or the last time it was tried.
pub fn too_new<'a>(past: &'a [Patch], scan: &'a packages::Scan, p: &Project, u: &Update) -> Option<&'a Skipped> {
    // Yarn waits by itself; elsewhere it is the gate that refuses.
    if p.gates.is_empty() && scan.manager != "yarn" {
        return None;
    }
    match scan.late.iter().find(|k| still(k, u)) {
        // It can be made, and goes to an older version.
        Some(k) => k.took.is_none().then_some(k),
        None => past.iter().flat_map(|l| &l.skipped).find(|k| still(k, u)),
    }
}
/// The newest version is too new, but this update can go to an older one meanwhile, named in `took`.
pub fn meanwhile<'a>(scan: &'a packages::Scan, p: &Project, u: &Update) -> Option<&'a Skipped> {
    let refused = !p.gates.is_empty() || scan.manager == "yarn";
    scan.late.iter().find(|k| refused && still(k, u) && k.took.is_some())
}

/// Ticked for the person to begin with: vulnerabilities that can be fixed without a new major version, as far as is known.
pub fn suggested(u: &Update) -> bool {
    u.severity.is_some() && u.size != Size::Major && u.holders.is_empty() && (u.from.is_some() || u.to.is_none()) && change(u).is_ok()
}

/// One change for each package, the highest version winning.
fn changes(updates: &[Update]) -> Result<Vec<Change>, String> {
    let mut out: Vec<Change> = Vec::new();
    let mut all = Vec::new();
    for u in updates {
        all.extend(change(u).map_err(|e| format!("{}: {e}", u.package))?);
    }
    for c in all {
        match out.iter_mut().find(|o| o.package == c.package) {
            Some(o) => {
                if let (Some(a), Some(b)) = (&o.to, &c.to) && compare(b, a).is_gt() {
                    o.to = c.to;
                }
                o.forced |= c.forced;
                o.from = o.from.take().or(c.from);
                o.severity = o.severity.max(c.severity);
                o.fixes.extend(c.fixes);
            }
            None => out.push(c),
        }
    }
    if out.is_empty() { Err("nothing is selected".into()) } else { Ok(out) }
}

/// A range to change in one package.json, or in a catalog, and the version it goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit { package: String, dir: String, catalog: Option<String>, to: String }

/// Which ranges a set of changes is about, and what cannot be done without harm. Nothing goes to an older version: a package
/// that is ahead of what fixes another one stays there. Every change must have its version.
fn plan(changes: Vec<Change>, asks: &[Ask], copies: &[(String, String)]) -> (Vec<Change>, Vec<Edit>, Vec<String>) {
    let (mut keep, mut edits, mut left) = (Vec::new(), Vec::new(), Vec::new());
    for mut c in changes {
        let mine: Vec<&Ask> = asks.iter().filter(|a| a.name == c.package).collect();
        let to = c.to.clone().unwrap_or_default();
        let ahead = mine.iter().filter_map(|a| a.got.as_deref()).filter(|g| compare(g, &to).is_gt()).max_by(|a, b| compare(a, b));
        if let (true, Some(top)) = (c.forced, ahead) {
            // An override is about every copy, so the others have to come along.
            if packages::size(&to, top) == packages::Size::Major {
                left.push(format!("{} was left out: a copy that another package brings in needs {to}, and an override for that would also change the {top} the project asks for. Update the package that brings it in.", c.package));
                continue;
            }
            c.to = Some(top.to_string());
        }
        if c.forced {
            // Copies that other packages bring in are not taken back either, as long as they are of the same major version.
            let to = c.to.clone().unwrap_or_default();
            let near = |v: &&str| compare(v, &to).is_gt() && packages::size(&to, v) != packages::Size::Major;
            if let Some(top) = copies.iter().filter(|(n, _)| *n == c.package).map(|(_, v)| v.as_str()).filter(near).max_by(|a, b| compare(a, b)) {
                c.to = Some(top.to_string());
            }
        }
        let to = c.to.clone().unwrap_or_default();
        let behind = |a: &&&Ask| a.got.as_deref().is_none_or(|g| compare(g, &to).is_lt())
            // Fine as it is now, but a fresh install may pick the bad version again.
            || (c.severity.is_some() && lowest(&a.range).is_some_and(|l| compare(l, &to).is_lt()));
        let mut these: Vec<&&Ask> = mine.iter().filter(behind).collect();
        if these.is_empty() {
            these = mine.iter().collect();
        }
        for a in these {
            let to = a.got.as_deref().filter(|g| compare(g, &to).is_gt()).unwrap_or(&to).to_string();
            let same = |e: &&mut Edit| e.package == a.name && a.catalog.is_some() && e.catalog == a.catalog;
            match edits.iter_mut().find(same) {
                // One line in the catalog stands for all that use it.
                Some(e) => if compare(&to, &e.to).is_gt() { e.to = to },
                None => edits.push(Edit { package: a.name.clone(), dir: a.dir.clone(), catalog: a.catalog.clone(), to }),
            }
        }
        keep.push(c);
    }
    (keep, edits, left)
}
/// The version a plain range begins at.
fn lowest(range: &str) -> Option<&str> {
    let v = range.trim().trim_start_matches(['^', '~', '>', '=', ' ']).split_whitespace().next()?;
    (!range.contains("||") && v.starts_with(|c: char| c.is_ascii_digit())).then_some(v)
}

fn view(host: &dyn Host, p: &Project, settled: bool, what: &str, fields: &[&str], cancel: &Cancel) -> Option<Output> {
    let mut run = Run::new([&["npm", "view", "--json", "--", what], fields].concat()).cwd(&p.path).timeout(SHORT);
    run.bare = !settled;
    if settled {
        run.env = p.env.clone();
    }
    host.run(&run, cancel).ok().filter(Output::ok)
}

/// What has to happen for overrides that were changed.
#[derive(Debug, Default, PartialEq)]
struct Follow {
    /// Packages with a version in the lockfile that does not fit, or where that is not known. npm leaves those as they are, the others take the newest.
    names: Vec<String>,
    /// The version each has to go to behind a gate, because the newest may be too new.
    pins: BTreeMap<String, String>,
    /// What is too new, with the version taken instead, or none when nothing else fits.
    late: Vec<Skipped>,
}
fn follow(host: &dyn Host, p: &Project, manager: &str, gate: Option<&dyn Gate>, pkg: &Value, changed: &[String], cancel: &Cancel) -> Follow {
    let copies = copies(host, p, manager);
    let fits = |name: &str| {
        let range = forced_now(pkg, manager, name)?;
        copies.as_ref()?.iter().filter(|c| c.0 == name).try_fold(true, |all, c| Some(all & crate::alarms::allows(&range, &c.1)?))
    };
    let mut out = Follow { names: changed.iter().filter(|n| fits(n) != Some(true)).cloned().collect::<BTreeSet<_>>().into_iter().collect(), ..Default::default() };
    let Some(gate) = gate.filter(|_| !out.names.is_empty()) else { return out };
    let settled = managers::settled(host, &p.path);
    // Newest first, with the date of each. What cannot be looked up is left to the package manager, and for the gate to judge.
    let known: BTreeMap<String, Vec<(String, String)>> = crate::status::parallel(&out.names, 6, |n| {
        let range = forced_now(pkg, manager, n)?;
        let v: Value = serde_json::from_str(&view(host, p, settled, n, &["version", "versions", "time"], cancel)?.stdout).ok()?;
        let mut all: Vec<(String, String)> = v["versions"].as_array()?.iter().filter_map(Value::as_str).filter(|x| !x.contains('-') && crate::alarms::allows(&range, x) == Some(true))
            .filter_map(|x| Some((x.to_string(), v["time"][x].as_str()?.to_string()))).collect();
        all.sort_by(|a, b| compare(&b.0, &a.0));
        all.truncate(40);
        Some((n.clone(), all))
    }).into_iter().flatten().filter(|(_, all)| !all.is_empty()).collect();
    let ask: Vec<_> = known.iter().flat_map(|(n, all)| all.iter().map(move |(v, date)| (n.clone(), v.clone(), date.clone()))).collect();
    let Some(young) = (!ask.is_empty()).then(|| gate.young(host, &p.rules, &ask, cancel).ok()).flatten() else { return out };
    let until = |n: &str, v: &str| young.iter().find(|y| y.0 == n && y.1 == v).map(|y| y.2);
    let mut older = BTreeMap::new();
    for (n, all) in &known {
        match all.iter().find(|(v, _)| until(n, v).is_none()) {
            Some((v, _)) if *v == all[0].0 => { out.pins.insert(n.clone(), v.clone()); }
            Some((v, _)) => { older.insert(n.clone(), v.clone()); }
            None => {}
        }
    }
    // The release that is too new may be the one that repairs it.
    let bad = if older.is_empty() { Ok(BTreeSet::new()) } else { packages::vulnerable(host, p, &older, cancel) };
    for (n, all) in &known {
        let took = older.get(n).filter(|_| bad.as_ref().is_ok_and(|b| !b.contains(n))).cloned();
        if out.pins.contains_key(n) {
            continue;
        }
        // Nothing fits before the first of them is old enough. One with a known vulnerability is no choice either.
        let wait = if older.contains_key(n) { Some((&all[0].0, until(n, &all[0].0))) } else { all.iter().map(|(v, _)| (v, until(n, v))).min_by_key(|x| x.1) };
        let Some((version, Some(until_ms))) = wait else { continue };
        out.late.push(Skipped { package: n.clone(), needs: n.clone(), version: version.clone(), until_ms, took: took.clone() });
        match took {
            Some(v) => { out.pins.insert(n.clone(), v); }
            None => out.names.retain(|x| x != n),
        }
    }
    out
}
/// package.json with these exact versions, for one install. npm wants the project's own range and an override to agree.
fn pinned(pkg: &Value, manager: &str, pins: &BTreeMap<String, String>) -> Result<Value, String> {
    let mut pkg = pkg.clone();
    for (n, v) in pins {
        for at in SECTIONS {
            if pkg[at][n].is_string() {
                pkg[at][n] = v.as_str().into();
            }
        }
        force(&mut pkg, None, manager, n, v)?;
    }
    Ok(pkg)
}
/// Yarn takes the newest version whenever the text of a range changes, also when the one it has fits. This has it keep that one.
fn keep_fitting(host: &dyn Host, p: &Project, pkg: &Value, changed: &[String]) -> Result<(), String> {
    let old = managers::lockfile(host, &p.path, "yarn")?;
    let copies = crate::stale::locked_in(&old, "yarn").unwrap_or_default();
    let lock = changed.iter().filter_map(|n| {
        let range = forced_now(pkg, "yarn", n)?;
        let best = copies.iter().filter(|c| c.0 == *n && crate::alarms::allows(&range, &c.1) == Some(true)).map(|c| &c.1).max_by(|a, b| compare(a, b))?;
        Some((n, best, range))
    }).fold(old.clone(), |lock, (n, v, range)| managers::also(&lock, n, v, &range));
    if lock == old { Ok(()) } else { put(host, p, "yarn.lock", &lock) }
}

/// Splits off the updates that need a version the gate finds too new: one of them would stop the whole install.
/// A routine one goes to the newest version that is old enough instead, when there is one that is fine.
/// What cannot be looked up stays in, for the gate to judge.
pub(crate) fn hold_back(host: &dyn Host, p: &Project, gate: Option<&dyn Gate>, wait: Option<&(u64, Vec<String>)>, updates: &[Update], cancel: &Cancel) -> Result<(Vec<Update>, Vec<Skipped>), String> {
    let wanted: Vec<Vec<Change>> = updates.iter().map(change).collect::<Result<_, _>>()?;
    let names: Vec<&str> = wanted.iter().flatten().map(|c| c.package.as_str()).collect::<BTreeSet<_>>().into_iter().collect();
    let settled = managers::settled(host, &p.path);
    let view = |what: &str, fields: &[&str]| view(host, p, settled, what, fields, cancel);
    let known: BTreeMap<&str, Value> = crate::status::parallel(&names, 6, |n| Some((*n, serde_json::from_str(&view(n, &["version", "versions", "time"])?.stdout).ok()?))).into_iter().flatten().collect();
    let version = |c: &Change| c.to.clone().or_else(|| known.get(c.package.as_str())?["version"].as_str().map(String::from));
    let dated = |name: &str, v: &str| Some((name.to_string(), v.to_string(), known.get(name)?["time"][v].as_str()?.to_string()));
    let ask = |all: BTreeSet<(String, String, String)>| if all.is_empty() { Ok(Vec::new()) } else {
        let all: Vec<_> = all.into_iter().collect();
        let mut young = gate.map_or(Ok(Vec::new()), |g| g.young(host, &p.rules, &all, cancel))?;
        if let Some((wait, free)) = wait {
            let late = |date: &str| crate::notices::ms(date).map(|t| t + wait).filter(|t| *t > now_ms());
            young.extend(all.iter().filter(|(n, ..)| !managers::free(free, n)).filter_map(|(n, v, date)| Some((n.clone(), v.clone(), late(date)?))));
        }
        Ok::<_, String>(young)
    };
    let young = ask(wanted.iter().flatten().filter_map(|c| dated(&c.package, &version(c)?)).collect());
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let young = young.unwrap_or_default();
    let (mut keep, mut skipped) = (Vec::new(), Vec::new());
    for (u, all) in updates.iter().zip(&wanted) {
        let late = all.iter().filter_map(|c| young.iter().find(|(n, v, _)| *n == c.package && Some(v) == version(c).as_ref())).max_by_key(|y| y.2);
        match late {
            Some((needs, version, until)) => skipped.push((u, Skipped { package: u.package.clone(), needs: needs.clone(), version: version.clone(), until_ms: *until, took: None })),
            None => keep.push(u.clone()),
        }
    }

    // A vulnerable package already goes to the first version known to be safe, so an older one is no fix.
    let older: BTreeMap<&str, Vec<&str>> = skipped.iter().filter(|(u, _)| u.severity.is_none()).filter_map(|(u, k)| {
        let from = u.from.as_deref()?;
        let mut all: Vec<&str> = known.get(u.package.as_str())?["versions"].as_array()?.iter().filter_map(Value::as_str)
            .filter(|v| !v.contains('-') && compare(v, from).is_gt() && compare(v, &k.version).is_lt()).collect();
        all.sort_by(|a, b| compare(b, a));
        all.truncate(40);
        Some((u.package.as_str(), all))
    }).collect();
    // Only the newest that is old enough: a range in package.json would bring that one in anyway.
    let mut best: BTreeMap<String, String> = match ask(older.iter().flat_map(|(n, all)| all.iter().filter_map(|v| dated(n, v))).collect()) {
        Ok(young) => older.iter().filter_map(|(n, all)| {
            let v = all.iter().find(|v| dated(n, v).is_some() && !young.iter().any(|(a, b, _)| a == n && b == *v))?;
            Some((n.to_string(), v.to_string()))
        }).collect(),
        Err(_) => BTreeMap::new(),
    };
    if !best.is_empty() {
        // The release that is too new may be the one that repairs it.
        match packages::vulnerable(host, p, &best, cancel) {
            Ok(bad) => best.retain(|n, _| !bad.contains(n)),
            Err(_) => best.clear(),
        }
        let all: Vec<(&String, &String)> = best.iter().collect();
        let fine: BTreeSet<String> = crate::status::parallel(&all, 6, |(n, v)| view(&format!("{n}@{v}"), &["deprecated"]).filter(|o| o.stdout.trim().is_empty()).map(|_| n.to_string())).into_iter().flatten().collect();
        best.retain(|n, _| fine.contains(n));
    }
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let skipped = skipped.into_iter().map(|(u, mut k)| {
        k.took = best.get(&u.package).filter(|_| u.severity.is_none()).cloned();
        if k.took.is_some() {
            keep.push(Update { to: k.took.clone(), ..u.clone() });
        }
        k
    }).collect();
    Ok((keep, skipped))
}

/// For each check, whether it passed and the end of what it printed.
type Ran = Vec<(bool, String)>;
/// How a check ends that the update has nothing to do with: before it, and after.
pub const FAILED_ALREADY: &str = "Already failing";
pub const FAILS_STILL: &str = "Still failing";

/// What runs before and after an update.
#[derive(Clone, Debug, Default)]
pub struct Checks {
    /// Each with its name and command.
    pub run: Vec<(String, Vec<String>)>,
    /// Steps of the project's scripts that are not run, because nobody can tell what else they change. Builds have been
    /// seen to write to a live database.
    pub left_out: Vec<String>,
    /// Every check, also the ones that are switched off.
    pub found: Vec<Found>,
    /// The left out steps that an install would run.
    pub on_install: Vec<String>,
    /// Why the lint script cannot run, unless that check is off or replaced.
    pub no_lint: Option<NoLint>,
}

/// A check a project has, for whoever chooses what is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// Empty when nothing of it can be run.
    pub command: String,
    /// Typed by a person.
    pub own: bool,
    /// UanOps finds one of this name by itself too.
    pub usual: bool,
    pub off: bool,
    pub left_out: Vec<String>,
}

/// The checks UanOps looks for. Names are written like this whatever is typed.
const USUAL: [&str; 5] = ["Types", "Lint", "Tests", "Build", pages::NAME];
pub(crate) fn check_name(typed: &str) -> String {
    let typed = typed.trim();
    USUAL.iter().find(|u| u.eq_ignore_ascii_case(typed)).map_or(typed, |u| u).into()
}

/// Commands that check, build or prepare a project and touch nothing outside its folder.
const TOOLS: [&str; 34] = [
    "next", "vite", "astro", "nuxt", "nuxi", "webpack", "rollup", "rolldown", "esbuild", "tsup", "tsdown", "tsc", "tsgo", "vue-tsc", "svelte-check",
    "vitest", "jest", "mocha", "ava", "eslint", "biome", "prettier", "oxlint", "stylelint", "xo", "standard", "knip", "husky", "lefthook", "simple-git-hooks",
    "patch-package", "true", "echo", "tailwindcss",
];

/// What the scripts of all packages of a project do, as far as it can be told.
struct Scripts<'a> {
    all: &'a [Member],
    /// For each task of Turborepo, the ones it runs first. None when its settings cannot be read.
    turbo: Option<BTreeMap<String, Vec<String>>>,
    /// What was found to be strange, by package and script. Also keeps scripts that call each other from going round forever.
    seen: BTreeMap<(usize, String), Vec<String>>,
    /// Steps a person said may run.
    allowed: &'a BTreeSet<String>,
}
impl<'a> Scripts<'a> {
    fn new(host: &dyn Host, p: &'a Project, all: &'a [Member]) -> Self {
        let uses = all.iter().any(|m| m.pkg["scripts"].as_object().into_iter().flatten().any(|(_, s)| s.as_str().is_some_and(|s| s.contains("turbo"))));
        let turbo = uses.then(|| {
            let mut out = BTreeMap::<String, Vec<String>>::new();
            for m in all {
                let Ok(text) = host.read_file(&format!("{}/{}", p.path, m.file().replace("package.json", "turbo.json"))) else { continue };
                let v: Value = serde_json::from_str(&text).ok()?;
                let bare = |t: &str| t.trim_start_matches('^').rsplit('#').next().unwrap_or(t).to_string();
                for (task, about) in [&v["tasks"], &v["pipeline"]].into_iter().filter_map(Value::as_object).flatten() {
                    // Without a script of that name in a package, a task does nothing there.
                    out.entry(bare(task)).or_default().extend(about["dependsOn"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|t| !t.starts_with('$')).map(bare));
                }
            }
            (!out.is_empty()).then_some(out)
        }).flatten();
        Scripts { all, turbo, seen: BTreeMap::new(), allowed: &p.checking.allowed }
    }
    /// What a step is called: in another package, with that package.
    fn named(&self, at: usize, step: String) -> String {
        if at == 0 || step.ends_with(')') { step } else { format!("{step} (in {})", self.all[at].dir) }
    }
    fn has(&self, name: &str) -> bool {
        self.all.iter().any(|m| m.pkg["scripts"][name].is_string())
    }

    /// The scripts a command runs in the packages of the workspace. The outer None: it is not such a command. The inner one:
    /// it is, and what it runs cannot be told. Every package counts, whichever the command picks.
    fn spread(&self, words: &[&str]) -> Option<Option<Vec<String>>> {
        let (tool, rest) = words.split_first()?;
        let flag = |w: &&&str| ["-r", "--recursive", "-ws", "--workspaces", "-w", "--workspace", "--workspace-root", "-F", "--filter"].contains(*w) || ["--filter=", "--workspace=", "-w="].iter().any(|f| w.starts_with(f));
        let plain: Vec<&str> = rest.iter().take_while(|w| **w != "--").filter(|w| !w.starts_with('-')).map(|w| w.trim_matches(['"', '\''])).collect();
        match *tool {
            "turbo" => {
                let plain = &plain[plain.first().is_some_and(|w| *w == "run") as usize..];
                let Some(tasks) = self.turbo.as_ref().filter(|t| plain.first().is_some_and(|w| t.contains_key(*w))) else { return Some(None) };
                let mut all: Vec<String> = plain.iter().map(|w| w.to_string()).filter(|w| tasks.contains_key(w)).collect();
                let mut at = 0;
                while let Some(t) = all.get(at) {
                    let more: Vec<String> = tasks.get(t).into_iter().flatten().filter(|t| !all.contains(t)).cloned().collect();
                    all.extend(more);
                    at += 1;
                }
                Some(Some(all))
            }
            "lerna" | "nx" => Some(Some(plain[1.min(plain.len())..].iter().filter(|w| self.has(w)).map(|w| w.to_string()).collect::<Vec<_>>()).filter(|n| *tool == "lerna" && plain[0] == "run" && !n.is_empty())),
            "npm" | "pnpm" | "yarn" | "bun" if rest.iter().any(|w| flag(&w)) || rest.first().is_some_and(|w| ["workspace", "workspaces"].contains(w)) => {
                let names: Vec<String> = plain.iter().filter(|w| self.has(w)).map(|w| w.to_string()).collect();
                Some(Some(names).filter(|n| !n.is_empty() && !plain.iter().any(|w| ["exec", "dlx", "x", "node", "create"].contains(w))))
            }
            _ => None,
        }
    }

    /// The steps of a script and of the ones it calls: those UanOps knows, and the others.
    fn steps(&mut self, at: usize, name: &str) -> (Vec<String>, Vec<String>) {
        let (mut known, mut strange) = (Vec::new(), Vec::new());
        if let Some(s) = self.seen.get(&(at, name.to_string())) {
            return (known, s.clone());
        }
        self.seen.insert((at, name.into()), Vec::new());
        let all = self.all;
        let pkg = &all[at].pkg;
        for script in ["pre", "", "post"].iter().filter_map(|w| pkg["scripts"][format!("{w}{name}")].as_str()) {
            // `a && b` can be taken apart. Anything else is one step, known only if all of it is.
            let simple = !script.replace("&&", "").contains(['|', ';', '&', '`', '\n']) && !script.contains("$(");
            let mut parts = Vec::new();
            for part in script.split("&&").flat_map(|p| p.split("||")).flat_map(|p| p.split([';', '|', '&', '\n'])).map(str::trim).filter(|p| !p.is_empty()) {
                let words: Vec<&str> = part.split_whitespace().skip_while(|w| ["npx", "bunx", "--bun", "cross-env"].contains(w) || w.split_once('=').is_some_and(|(k, _)| k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))).collect();
                if let Some(names) = self.spread(&words) {
                    // What is strange in another package cannot be left out from here, so the whole step is.
                    let mut odd: Vec<String> = Vec::new();
                    for n in names.iter().flatten() {
                        for i in (0..all.len()).filter(|i| all[*i].pkg["scripts"][n.as_str()].is_string()) {
                            let more = self.steps(i, n).1;
                            odd.extend(more.into_iter().map(|s| self.named(i, s)));
                        }
                    }
                    match names {
                        None => parts.push((part.to_string(), false)),
                        Some(_) if odd.is_empty() => parts.push((part.to_string(), true)),
                        Some(_) => parts.extend(odd.into_iter().map(|s| (s, false))),
                    }
                    continue;
                }
                let word = |i: usize| words.get(i).copied().unwrap_or("");
                let (first, second) = (word(0), word(1));
                let called = match (first, second) {
                    ("npm" | "pnpm" | "yarn" | "bun", "run") => words.get(2).copied(),
                    ("pnpm" | "yarn", s) => Some(s),
                    ("npm", "test") => Some("test"),
                    _ => None,
                }.filter(|c| pkg["scripts"].get(*c).is_some());
                match called {
                    Some(c) => {
                        let (k, s) = self.steps(at, c);
                        if s.is_empty() { parts.push((part.to_string(), true)) } else { parts.extend(k.into_iter().map(|k| (k, true)).chain(s.into_iter().map(|s| (s, false)))) }
                    }
                    None => parts.push((part.to_string(), TOOLS.contains(&first) || (first == "prisma" && second == "generate") || (first == "node" && second == "--test")
                        || (first == "bun" && ["test", "build"].contains(&second)) || (["yarn", "bun"].contains(&first) && TOOLS.contains(&second)))),
                }
            }
            // Without this step the rest would run somewhere else, or with other settings, and say nothing about the script.
            let moves = |part: &str| ["cd", "pushd", "popd", "export", "unset", "set", "source", ".", "alias", "eval", "exec"].contains(&part.split_whitespace().next().unwrap_or_default());
            let moved = parts.iter().any(|(part, ok)| !ok && moves(part) && !self.allowed.contains(&self.named(at, part.clone())));
            if !simple || moved || script.contains("$(") {
                let all = !moved && !script.contains(['`']) && !script.contains("$(") && parts.iter().all(|p| p.1);
                parts = vec![(script.to_string(), all)];
            }
            for (part, ok) in parts {
                if ok || self.allowed.contains(&self.named(at, part.clone())) { known.push(part) } else { strange.push(part) }
            }
        }
        self.seen.insert((at, name.into()), strange.clone());
        (known, strange)
    }
}

/// What the project itself does on every install, as far as UanOps does not know it.
/// The scripts of a project that an install runs.
const OWN: [&str; 6] = ["preinstall", "install", "postinstall", "preprepare", "prepare", "postprepare"];
fn on_install(host: &dyn Host, p: &Project, all: &[Member]) -> Vec<String> {
    let mut scripts = Scripts::new(host, p, all);
    let steps: Vec<_> = (0..all.len()).flat_map(|i| [(i, "install"), (i, "prepare")]).flat_map(|(i, s)| scripts.steps(i, s).1.into_iter().map(move |s| (i, s))).collect();
    let mut steps: Vec<String> = steps.into_iter().map(|(i, s)| scripts.named(i, s)).collect();
    steps.sort();
    steps.dedup();
    steps
}

/// The checks a project has: its own scripts, the compiler when it uses TypeScript without a script for it, and what a
/// person changed about them.
pub fn checks(host: &dyn Host, p: &Project) -> Result<Checks, String> {
    let all = workspaces::of(host, &p.path)?;
    let pkg = &all[0].pkg;
    let manager = crate::add::manager(host, &p.path, pkg);
    let pnp = manager == "yarn" && managers::plug_and_play(host, &p.path);
    let shell = |line: String| -> Vec<String> { if pnp { vec!["yarn".into(), "exec".into(), line] } else { vec!["sh".into(), "-c".into(), line] } };
    let there = |f: &str| host.read_file(&format!("{}/{f}", p.path)).is_ok();
    let has = |s: &str| pkg["scripts"][s].as_str().is_some_and(|c| !c.contains("no test specified"));
    let types = ["typecheck", "type-check"].into_iter().find(|s| has(s));

    // Each with what runs, if anything can, and what is left out of it.
    let mut found: Vec<(String, Option<Vec<String>>, Vec<String>)> = Vec::new();
    if types.is_none() && there("tsconfig.json") {
        let argv: Option<Vec<String>> = if there("node_modules/typescript/package.json") {
            Some(["node", "node_modules/typescript/bin/tsc", "--noEmit"].map(String::from).into())
        } else {
            (pnp && direct(pkg, "typescript")).then(|| ["yarn", "run", "tsc", "--noEmit"].map(String::from).into())
        };
        found.extend(argv.map(|a| ("Types".into(), Some(a), Vec::new())));
    }
    for (name, script) in types.map(|t| ("Types", t)).into_iter().chain([("Lint", "lint"), ("Tests", "test"), ("Build", "build")].into_iter().filter(|(_, s)| has(s))) {
        let (known, strange) = Scripts::new(host, p, &all).steps(0, script);
        let argv = if strange.is_empty() { Some(vec![manager.clone(), "run".into(), script.into()]) } else { (!known.is_empty()).then(|| shell(known.join(" && "))) };
        found.push((name.into(), argv, strange));
    }

    // Last: a build that fails says more than a page that does.
    if let Some(dev) = p.scripts.get("dev") {
        let words: Vec<&str> = dev.split_whitespace().collect();
        let script = match words[..] {
            ["npm" | "pnpm" | "yarn" | "bun", "run", s, ..] | ["pnpm" | "yarn" | "bun", s, ..] if has(s) => Some(s),
            _ => None,
        };
        let (known, strange) = script.map_or_else(|| (vec![dev.clone()], Vec::new()), |s| Scripts::new(host, p, &all).steps(0, s));
        if pages::shows(&known) || pages::shows(&strange) {
            found.push((pages::NAME.into(), strange.is_empty().then(|| vec![pages::MARK.into()]), strange));
        }
    }

    let mine = p.checking.off.contains("Lint") || p.checking.own.contains_key("Lint");
    let no_lint = if mine { None } else { lint::broken(host, &p.path, pkg) };
    let mut out = Checks { on_install: on_install(host, p, &all), no_lint, ..Checks::default() };
    let usual: BTreeSet<String> = found.iter().map(|f| f.0.clone()).collect();
    for (name, line) in &p.checking.own {
        let mine = (name.clone(), Some(shell(line.clone())), Vec::new());
        match found.iter_mut().find(|f| f.0 == *name) {
            Some(f) => *f = mine,
            None => found.push(mine),
        }
    }
    for (name, argv, left_out) in found {
        let own = p.checking.own.get(&name);
        let off = p.checking.off.contains(&name);
        let command = own.cloned().or_else(|| argv.as_ref().map(|a| if a[0] == pages::MARK { pages::DOES.into() } else if ["sh", "yarn"].contains(&a[0].as_str()) && ["-c", "exec"].contains(&a[1].as_str()) { a[2].clone() } else { a.join(" ") }));
        out.found.push(Found { usual: usual.contains(&name), own: own.is_some(), off, command: command.unwrap_or_default(), left_out: left_out.clone(), name: name.clone() });
        if !off {
            out.run.extend(argv.map(|a| (name, a)));
            out.left_out.extend(left_out);
        }
    }
    out.left_out.extend(out.on_install.iter().cloned());
    out.left_out.sort();
    out.left_out.dedup();
    Ok(out)
}

/// What is told while an update is made.
pub enum Said<'a> {
    /// Something begins.
    Step(&'a str),
    /// How the last step ended, when that is worth a word.
    Result(&'a str),
}

/// The log on the project's host that shows an update while it is made.
pub fn log_id(project: &str) -> String {
    format!("{project}.update")
}

/// Installs the updates and runs the project's checks before and after. When the install fails, everything is put back.
/// Saves what happened; `tell` is told what is going on.
fn apply_unseen(host: &dyn Host, store: &dyn Store, p: &Project, what: What, cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    let p = &tools::equipped(store, p)?;
    let say = |t: &str| tell(Said::Step(t));
    let updates = if let What::Updates(u) = what { u } else { &[] };
    let mut changes = match what { What::Updates(u) => changes(u)?, What::Overrides(..) | What::Lint(_) => Vec::new(),
        What::Spare(keys) => keys.iter().map(|k| Change { package: k.clone(), from: None, to: None, forced: false, severity: None, fixes: BTreeSet::new(), now: None, mended: Some("override removed".into()) }).collect() };
    let mut past = history(host, store, p)?;
    match past.first().map(|l| l.stage) {
        Some(Stage::Applied) => return Err("the last update is not committed yet: commit or undo it first".into()),
        Some(Stage::Interrupted) => return Err("the last update was interrupted: undo it first".into()),
        _ => {}
    }
    let _lock = store.lock_patches(&p.id)?.ok_or(BUSY)?;
    stopped(host, p)?;
    revertible(host, p)?;
    let (_, manager) = packages::look(host, &p.path)?;
    let manager = manager.ok_or("it has no lockfile yet: install it once and commit that first")?;
    let gate = tools::gate(host, p)?;
    let wait = usable(host, p, manager, cancel)?;
    refused::before(host, p, locked(host, &p.path, manager).unwrap_or_default().into_iter().map(|(n, _)| n))?;
    let mut skipped = Vec::new();
    if matches!(what, What::Updates(_)) && (gate.is_some() || wait.is_some()) {
        say("Looking for versions that are too new");
        let mut left;
        (left, skipped) = hold_back(host, p, gate, wait.as_ref(), updates, cancel)?;
        if gate.is_some() && !left.is_empty() && along::can(manager) {
            say("Looking at what comes along");
            // What cannot be told is left to the install, which is watched all the same.
            if let Ok((fine, more, _)) = along::sift(host, p, manager, gate, left.clone(), cancel) {
                left = fine;
                skipped.retain(|k| !more.iter().any(|m| m.package == k.package));
                skipped.extend(more);
            }
            if cancel.is_set() {
                return Err("cancelled".into());
            }
        }
        let keep = left;
        if keep.is_empty() {
            // Nothing is saved of an update that is not made, so the list has to learn it from here.
            if let Some(mut s) = store.load_scan(&p.id) {
                s.late.retain(|k| !skipped.iter().any(|n| n.package == k.package));
                s.late.extend(skipped.iter().cloned());
                let _ = store.save_scan(&p.id, &s);
            }
            let all: Vec<String> = skipped.iter().map(|s| format!("{}: {}. {}.", s.package, s.what(), s.when())).collect();
            return Err(format!("{}{HELD}\n{}", gate.map_or("Yarn", |g| g.about().name), all.join("\n")));
        }
        changes = self::changes(&keep)?;
    }
    let mut notes = Vec::new();
    let title = if let What::Overrides(..) = what { "fix overrides".to_string() } else if let What::Spare(_) = what { "remove overrides".into() } else if let What::Lint(_) = what { "set up Biome".into() } else { format!("update {}", changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>().join(" ")) };
    // Begins the log anew.
    let _ = host.run(&Run { log: Some(RunLog { id: log_id(&p.id), title, fresh: true }), ..Run::new([""; 0]) }, cancel);

    // Checks on packages the lockfile does not name would say nothing about the update.
    if !(host.is_dir(&format!("{}/node_modules", p.path))? || managers::plug_and_play(host, &p.path)) || stale(host, &p.path, manager).is_ok_and(|s| !s.is_empty()) {
        say("Installing what the lockfile has");
        let was = packages::look(host, &p.path)?.0;
        let here = built(host, p, manager)?;
        let done = install(host, p, manager, false, cancel, &mut notes).and_then(|()| run_builds(host, store, p, manager, false, &here, Unsaid::Ask { keep: true }, cancel, &mut notes));
        // Also when it failed: a lockfile that is left changed would stand in the way of every later update.
        if manifests(&packages::look(host, &p.path)?.0) == manifests(&was) {
            locks_back(host, p)?;
        }
        done.map_err(|e| if e.starts_with(builds::ASKS) { e } else { format!("it does not install even without the update: {e}") })?;
        revertible(host, p)?;
    }
    // Known vulnerabilities and versions beforehand: an override is there for a reason, which may not be gone.
    let mut was = None;
    if let What::Overrides(tool, rule) = what {
        say("Looking at the overrides");
        changes = mends(tool.mend(host, p, rule, false, cancel)?.done);
        if changes.is_empty() {
            return Err(format!("there is no override {} can fix by itself", tool.about().name));
        }
        was = Some((known(&packages::scan_saved(host, store, p, false, cancel)?), copies(host, p, manager)));
    }
    if let What::Spare(_) = what {
        say("Looking for known vulnerabilities");
        was = Some((known(&packages::scan_saved(host, store, p, false, cancel)?), copies(host, p, manager)));
    }
    let mut linted = None;
    if let What::Lint(style) = what {
        say("Looking for a version of Biome");
        if managers::plug_and_play(host, &p.path) {
            return Err("it uses Yarn Plug'n'Play, where UanOps cannot set up a linter yet".into());
        }
        let l = lint::plan(host, p, &workspaces::of(host, &p.path)?[0].pkg, style, cancel)?;
        changes = vec![Change { package: lint::BIOME.into(), from: None, to: Some(l.version.clone()), forced: false, severity: None, fixes: BTreeSet::new(), now: None, mended: None }];
        linted = Some(l);
    }
    let Checks { run: commands, left_out, .. } = checks(host, p)?;
    if !left_out.is_empty() {
        notes.push(format!("Not run, because they may change more than this folder: {}", left_out.join(", ")));
    }
    // With what came out before, once there is an after.
    let run = |before: Option<&Ran>| -> Result<Ran, String> {
        commands.iter().enumerate().map(|(i, (name, argv))| {
            say(&format!("{name}, {} the update", if before.is_some() { "after" } else { "before" }));
            if argv[0] == pages::MARK {
                // What was seen before goes along, to compare with.
                let (ok, seen) = pages::check(host, p, before.map(|b| b[i].1.as_str()), cancel)?;
                tell(Said::Result(match before {
                    _ if ok => "Passes",
                    None => FAILED_ALREADY,
                    Some(b) if !b[i].0 => FAILS_STILL,
                    Some(_) => "Fails",
                }));
                return Ok((ok, seen));
            }
            let out = command(host, p, argv, CHECK, cancel)?;
            tell(Said::Result(match before {
                _ if out.ok() => "Passes",
                _ if out.end == End::TimedOut => "Took too long",
                None => FAILED_ALREADY,
                Some(b) if !b[i].0 => FAILS_STILL,
                Some(_) => "Fails",
            }));
            Ok((out.ok(), if out.end == End::TimedOut { format!("{}\nStopped after {} minutes.", tail(&out), CHECK.as_secs() / 60) } else { tail(&out) }))
        }).collect()
    };
    let before = run(None)?;
    if let Some(i) = commands.iter().position(|c| c.1[0] == pages::MARK) {
        notes.extend(pages::notes(&before[i].1));
    }

    // The checks can take long, and a person may have gone on working.
    revertible(host, p).map_err(|e| format!("while the checks ran, something changed, so nothing was updated: {e}"))?;

    let here = built(host, p, manager)?;
    // From here on, leaving early means putting everything back. The record is there in case UanOps does not get to it.
    past.insert(0, Patch { at_ms: now_ms(), stage: Stage::Begun, changes: changes.clone(), checks: vec![], still: vec![], unsure: false, skipped: skipped.clone(), notes: vec![], fingerprint: packages::look(host, &p.path)?.0, pull_request: None, linted: linted.clone(), built: Some(here.clone()), stuck: None });
    past.truncate(KEEP);
    store.save_patches(&p.id, &past)?;
    let laid_out = || (manager == "pnpm").then(|| refused::laid_out(host, p, &workspaces::of(host, &p.path).ok()?.into_iter().map(|m| m.dir).collect::<Vec<_>>(), MARK)).flatten();
    let untouched = laid_out();
    // Packages of which the lockfile keeps a version that an override was to replace.
    let mut weak: Vec<String> = Vec::new();
    // Overrides that did not go to the newest version, or were left as they were.
    let mut late: Vec<Skipped> = Vec::new();
    let work = || -> Result<(Vec<Change>, Vec<String>, Ran), String> {
        let mut notes = Vec::new();
        let mut ours = |wrote: bool| ours(host, store, p, manager, &mut past, wrote);
        if let What::Overrides(tool, rule) = what {
            say("Fixing the overrides");
            let old = host.read_file(&format!("{}/package.json", p.path))?;
            let r = tool.mend(host, p, rule, true, cancel)?;
            let _ = store.add_record(tool.about().id, &p.id, &r.record);
            if r.done.is_empty() {
                return Err(format!("{} changed nothing", tool.about().name));
            }
            let mut done = r.done;
            let stay: Vec<String> = done.iter().filter(|m| !m.removed).map(|m| m.package.clone()).collect();
            ours(true)?;
            let mut todo = Follow::default();
            let mut text = String::new();
            if !stay.is_empty() {
                text = host.read_file(&format!("{}/package.json", p.path))?;
                let read = |t: &str| serde_json::from_str::<Value>(t).map_err(|e| format!("package.json: {e}"));
                let (was, mut pkg) = (read(&old)?, read(&text)?);
                todo = follow(host, p, manager, gate, &pkg, &stay, cancel);
                let out: Vec<String> = todo.late.iter().filter(|k| k.took.is_none()).map(|k| k.package.clone()).collect();
                if !out.is_empty() {
                    done.retain(|m| m.removed || !out.contains(&m.package));
                    if done.is_empty() {
                        let all: Vec<String> = todo.late.iter().map(|k| format!("{}: {}. {}.", k.package, k.what(), k.when())).collect();
                        return Err(format!("{} holds back new releases, and there is nothing else to fix.\n{}", gate.map_or("Safe Chain", |g| g.about().name), all.join("\n")));
                    }
                    for n in &out {
                        match forced_now(&was, manager, n) {
                            Some(range) => force(&mut pkg, None, manager, n, &range)?,
                            None => for at in ["/overrides", "/resolutions", "/pnpm/overrides"] {
                                pkg.pointer_mut(at).and_then(Value::as_object_mut).map(|o| o.shift_remove(n));
                            },
                        }
                    }
                    text = lint::pretty(&text, &pkg)?;
                }
                if !out.is_empty() || !todo.pins.is_empty() {
                    put(host, p, "package.json", &lint::pretty(&text, &pinned(&pkg, manager, &todo.pins)?)?)?;
                }
                if manager == "yarn" {
                    keep_fitting(host, p, &pkg, &stay)?;
                }
                ours(true)?;
            }
            let again: Vec<String> = done.iter().filter(|m| m.again).map(|m| m.package.clone()).collect();
            changes = mends(done);
            say("Installing");
            install(host, p, manager, false, cancel, &mut notes)?;
            if manager == "npm" && !todo.names.is_empty() {
                // As below: npm keeps what the lockfile says.
                npm_update(host, p, todo.names, gate, cancel, &mut notes)?;
            }
            if !todo.pins.is_empty() {
                // The lockfile has the exact versions now, and keeps them when the overrides become ranges again.
                ours(false)?;
                put(host, p, "package.json", &text)?;
                if manager == "yarn" {
                    keep_fitting(host, p, &serde_json::from_str(&text).map_err(|e| format!("package.json: {e}"))?, &stay)?;
                }
                ours(true)?;
                install(host, p, manager, false, cancel, &mut Vec::new())?;
            }
            late = todo.late;
            run_builds(host, store, p, manager, false, &here, Unsaid::Ask { keep: false }, cancel, &mut notes)?;
            ours(false)?;
            if !again.is_empty() {
                let left = tool.mend(host, p, None, false, cancel)?.done;
                let left: Vec<&str> = again.iter().filter(|a| left.iter().any(|m| m.again && m.package == **a)).map(String::as_str).collect();
                if !left.is_empty() {
                    return Err(format!("{manager} still does not follow the override of {}. Look for a version of the package that brings it in.", left.join(", ")));
                }
            }
            if let Some((_, old)) = &was {
                notes.push(moved(old, &copies(host, p, manager)));
            }
            return Ok((changes, notes, run(Some(&before))?));
        }
        if let What::Spare(keys) = what {
            say("Removing the overrides");
            crate::needed::remove(host, p, manager, keys)?;
            ours(true)?;
            say("Installing");
            install(host, p, manager, false, cancel, &mut notes)?;
            run_builds(host, store, p, manager, false, &here, Unsaid::Ask { keep: false }, cancel, &mut notes)?;
            ours(false)?;
            if let Some((_, old)) = &was {
                notes.push(moved(old, &copies(host, p, manager)));
            }
            return Ok((changes, notes, run(Some(&before))?));
        }
        if let Some(l) = &mut linted {
            say("Installing");
            let text = host.read_file(&format!("{}/package.json", p.path))?;
            put(host, p, lint::CONFIG, &l.config)?;
            put(host, p, "package.json", &lint::package(&text, l)?)?;
            ours(true)?;
            install(host, p, manager, false, cancel, &mut notes)?;
            run_builds(host, store, p, manager, false, &here, Unsaid::Ask { keep: false }, cancel, &mut notes)?;
            ours(false)?;
            changes[0].now = Some(l.version.clone());
            say("Looking at the code");
            l.rules = lint::report(host, p, l, cancel)?;
            tell(Said::Result(&l.told()));
            return Ok((changes, notes, run(Some(&before))?));
        }
        for c in changes.iter_mut().filter(|c| c.to.is_none()) {
            let v = must(host, &p.path, &["npm", "view", "--", &c.package, "version"], SHORT)?;
            c.to = Some(v.trim().to_string());
        }
        let (was, yaml) = (workspaces::of(host, &p.path)?, yaml(host, p));
        let lock = crate::stale::lockfile(host, &p.path, manager)?;
        let asks = workspaces::asks(&was, yaml.as_deref().unwrap_or_default(), Some((&lock, manager)));
        // Old kinds of lockfile cannot be listed; that is no reason to refuse the update.
        let copies = crate::stale::locked_in(&lock, manager).unwrap_or_default();
        let (fine, scoped, mut left) = apart(std::mem::take(&mut changes), &copies, manager);
        let (kept, edits, more) = plan(fine, &asks, &copies);
        left.extend(more);
        if kept.is_empty() {
            return Err(left.join("\n"));
        }
        changes = kept;
        notes.extend(left);
        // Behind a gate always: npm picks from its own cached list of versions, where one that is too new is not hidden,
        // and a range would then ask for that one.
        let pin = gate.is_some() || changes.iter().any(|c| c.forced);
        ours(false)?;
        write(host, p, manager, &changes, &edits, &scoped, pin)?;
        ours(true)?;
        say("Installing");
        install(host, p, manager, false, cancel, &mut notes)?;
        let forced: Vec<String> = changes.iter().filter(|c| c.forced).map(|c| c.package.clone()).collect();
        if manager == "npm" && !forced.is_empty() {
            // npm keeps what the lockfile says, whatever a new override asks for.
            npm_update(host, p, forced, gate, cancel, &mut notes)?;
        }
        ours(false)?;
        if pin {
            // The lockfile now has the exact versions, and keeps them when the overrides become ranges.
            for m in &was {
                put(host, p, &m.file(), &m.text)?;
            }
            match &yaml {
                Some(y) => put(host, p, YAML, y)?,
                None if manager == "pnpm" => files::remove_in(host, &p.path, YAML)?,
                None => {}
            }
            write(host, p, manager, &changes, &edits, &scoped, false)?;
            ours(true)?;
            install(host, p, manager, false, cancel, &mut Vec::new())?;
            ours(false)?;
        }
        let after = crate::stale::lockfile(host, &p.path, manager).and_then(|l| crate::stale::locked_in(&l, manager)).unwrap_or_default();
        weak = reached(&changes, &copies, &after, &mut notes)?;
        notes.extend(besides(host, p, &changes, &copies, &after, cancel));
        let there = now(host, p, manager, &edits)?;
        for c in &mut changes {
            for (e, now) in edits.iter().zip(&there).filter(|x| x.0.package == c.package) {
                if now.as_deref().is_none_or(|n| compare(n, &e.to).is_lt()) {
                    let young = if gate.is_some() || wait.is_some() { ". Versions that are too new are held back" } else { "" };
                    let at = if e.dir.is_empty() { String::new() } else { format!(" in {}", e.dir) };
                    return Err(format!("{} is at {} after the install{at}, not {}{young}", c.package, now.as_deref().unwrap_or("no version"), e.to));
                }
                if c.now.as_ref().is_none_or(|n| now.as_ref().is_some_and(|x| compare(x, n).is_lt())) {
                    c.now = now.clone();
                }
            }
        }
        // Last, when it is certain what the update brings.
        run_builds(host, store, p, manager, false, &here, Unsaid::Ask { keep: false }, cancel, &mut notes)?;
        ours(false)?;
        let after = run(Some(&before))?;
        Ok((changes, notes, after))
    };
    let (changes, more, after) = match work() {
        Ok(done) => done,
        Err(e) => {
            say("Putting everything back");
            // When a registry refused, pnpm has not begun to change anything. Installing again would ask that registry once more.
            if untouched.is_none() || laid_out() != untouched {
                distrust(host, p, manager);
            }
            return Err(match keep(host, p, &past[0].fingerprint, false).and_then(|kept| restore(host, store, p, manager, &past[0]).map(|_| kept)) {
                Ok(kept) => {
                    past.remove(0);
                    store.save_patches(&p.id, &past)?;
                    record::add(host, store, p, "put_back", json!({ "summary": e.lines().next() }));
                    format!("{e}\n{}", kept.map_or("Nothing was changed.".into(), |k| format!("Everything was put back. {k}")))
                }
                Err(r) => {
                    past[0].stuck = Some(r.clone());
                    store.save_patches(&p.id, &past)?;
                    format!("{e}\nPutting it back failed too: {r}")
                }
            });
        }
    };
    notes.extend(more);
    skipped.extend(late);

    say("Scanning again");
    let fixes: BTreeSet<&String> = changes.iter().flat_map(|c| &c.fixes).collect();
    let (mut still, mut unsure) = (Vec::new(), false);
    match packages::scan_saved(host, store, p, true, &Cancel::default()) {
        Ok(s) => {
            still = s.findings.iter().map(|f| f.package.clone()).filter(|f| fixes.contains(f)).collect();
            if let Some((old, _)) = &was {
                still = known(&s).difference(old).map(|k| k.0.clone()).collect();
            }
            still.extend(weak);
            still.sort();
            still.dedup();
            if !s.problems.is_empty() && (!fixes.is_empty() || was.is_some()) {
                unsure = true;
                notes.push(format!("The scan afterwards was not complete: {}", s.problems.join("; ")));
            }
        }
        Err(e) => {
            unsure = true;
            notes.push(format!("It could not be scanned afterwards: {e}"));
        }
    }
    // What was there right after the install is the update. What a person did since is not, so it is not adopted.
    if packages::look(host, &p.path)?.0 != past[0].fingerprint {
        notes.push("package.json or the lockfile was changed while the checks ran. UanOps leaves that alone, so commit or undo this update with Git.".into());
    }
    let checks = commands.into_iter().zip(before).zip(after).map(|(((name, _), b), a)| Check { name, before: Some(b.0), after: Some(a.0), output: if a.0 { String::new() } else { a.1 } }).collect();
    let patch = Patch { at_ms: now_ms(), stage: Stage::Applied, changes, checks, still, unsure, skipped, notes, fingerprint: std::mem::take(&mut past[0].fingerprint), pull_request: None, linted, built: Some(here), stuck: None };
    past[0] = patch.clone();
    store.save_patches(&p.id, &past)?;
    record::add(host, store, p, "applied", json!({ "summary": message(&patch).0, "changes": patch.changes, "checks": patch.checks.iter().map(|c| json!({ "name": c.name, "before": c.before, "after": c.after })).collect::<Vec<_>>(), "notRun": not_run(host, p), "stillVulnerable": patch.still }));
    Ok(patch)
}

const YAML: &str = "pnpm-workspace.yaml";
/// The lines of a fingerprint that are about a package.json. An install leaves those alone, so another one is a person's work.
fn manifests(print: &str) -> Vec<&str> {
    print.lines().filter(|l| l.ends_with("package.json")).collect()
}
/// Remembers the dependency files as UanOps leaves them. Unless it just `wrote` them itself, a package.json has to be as it was.
fn ours(host: &dyn Host, store: &dyn Store, p: &Project, manager: &str, past: &mut [Patch], wrote: bool) -> Result<(), String> {
    let now = packages::look(host, &p.path)?.0;
    // Yarn writes them anew at times, in its own order.
    if !wrote && manager != "yarn" && manifests(&now) != manifests(&past[0].fingerprint) {
        return Err("package.json was edited while it was being updated".into());
    }
    past[0].fingerprint = now;
    store.save_patches(&p.id, past)
}
/// Before the dependency files are put back: keeps what is in them as a stash, when it is not what UanOps left there. `all`
/// also looks at the lockfile, which a failed install can have changed by itself.
fn keep(host: &dyn Host, p: &Project, ours: &str, all: bool) -> Result<Option<String>, String> {
    let now = packages::look(host, &p.path)?.0;
    if if all { now == ours } else { manifests(&now) == manifests(ours) } || revertible(host, p).is_ok() {
        return Ok(None);
    }
    let git = |argv: &[&str]| must(host, &p.path, &[&["git"], argv].concat(), SHORT);
    // A stash has only what Git knows of.
    for f in in_head(host, p)?.1 {
        git(&["add", "--", &f])?;
    }
    let name = format!("Before UanOps put back an update of {}", p.name);
    let id = git(&["stash", "create", &name])?.trim().to_string();
    if id.is_empty() {
        return Ok(None);
    }
    git(&["stash", "store", "-m", &name, &id])?;
    Ok(Some(format!("What was edited meanwhile is kept as a stash in Git: \u{201c}{name}\u{201d}.")))
}
/// pnpm can fail after it linked the new packages, and its own record then still says that the old ones are there.
/// Without that record it looks at everything again.
fn distrust(host: &dyn Host, p: &Project, manager: &str) {
    if manager == "pnpm" {
        let _ = files::remove(host, format!("{}/node_modules/.pnpm/lock.yaml", p.path));
    }
}
/// An override is about every copy of a package. Where one is of a later major version, it must be about the older ones only,
/// which npm and pnpm can do; or else it is left out. Returns the changes, which of them are so limited, and what to say.
fn apart(changes: Vec<Change>, copies: &[(String, String)], manager: &str) -> (Vec<Change>, BTreeSet<String>, Vec<String>) {
    let (mut fine, mut scoped, mut left) = (Vec::new(), BTreeSet::new(), Vec::new());
    for c in changes {
        let to = c.to.as_deref().unwrap_or_default();
        match copies.iter().find(|(n, v)| c.forced && *n == c.package && later(to, v)) {
            Some((_, v)) if !["npm", "pnpm"].contains(&manager) => {
                left.push(format!("{} was left out: an override to {to} would also change the {v} that another package needs. Update the package that brings in the old one.", c.package));
                continue;
            }
            Some(_) => { scoped.insert(c.package.clone()); }
            None => {}
        }
        fine.push(c);
    }
    (fine, scoped, left)
}
/// Whether `v` is of a later major version than `to`.
fn later(to: &str, v: &str) -> bool {
    compare(v, to).is_gt() && packages::size(to, v) == packages::Size::Major
}
/// Looks in the lockfile whether the overrides did what they are for. Returns the packages where they did nothing.
fn reached(changes: &[Change], before: &[(String, String)], after: &[(String, String)], notes: &mut Vec<String>) -> Result<Vec<String>, String> {
    let mut weak = Vec::new();
    if after.is_empty() {
        return Ok(weak);
    }
    for c in changes.iter().filter(|c| c.forced) {
        let to = c.to.as_deref().unwrap_or_default();
        let was: Vec<&(String, String)> = before.iter().filter(|b| b.0 == c.package).collect();
        if let Some((_, v)) = was.iter().find(|b| later(to, &b.1) && !after.iter().any(|a| a.0 == b.0 && !later(&a.1, &b.1))) {
            let text = format!("{} {v} is not there any more: the override for {to} may have taken it back", c.package);
            // With other updates in between, nothing may need it any more.
            if changes.iter().all(|c| c.forced) { return Err(text) } else { notes.push(text + ".") }
        }
        let mut old = was.iter().filter(|b| compare(&b.1, to).is_lt()).peekable();
        if old.peek().is_some() && old.all(|b| after.contains(b)) {
            notes.push(format!("The override for {} had no effect: the lockfile still has the old version.", c.package));
            weak.push(c.package.clone());
        }
    }
    Ok(weak)
}

/// What an update is about: newer packages, or the overrides a tool can fix, of one rule or of all.
#[derive(Clone, Copy)]
enum What<'a> {
    Updates(&'a [Update]),
    Overrides(&'static dyn Scanner, Option<&'a str>),
    /// Overrides to take out, by their keys.
    Spare(&'a [String]),
    /// Biome, with the settings of another project or its own.
    Lint(Option<&'a str>),
}

fn mends(all: Vec<Mend>) -> Vec<Change> {
    all.into_iter().map(|m| Change { package: m.package, from: None, to: None, forced: false, severity: None, fixes: BTreeSet::new(), now: None, mended: Some(format!("{} ({})", m.how, m.rule)) }).collect()
}
/// Each vulnerability in each package.
fn known(s: &packages::Scan) -> BTreeSet<(String, String)> {
    s.findings.iter().flat_map(|f| f.advisories.iter().map(|a| (f.package.clone(), a.number().unwrap_or(&a.title).to_string()))).collect()
}
/// Every version of every package in the lockfile. An old kind of lockfile cannot be listed.
fn copies(host: &dyn Host, p: &Project, manager: &str) -> Option<BTreeSet<(String, String)>> {
    crate::stale::lockfile(host, &p.path, manager).and_then(|l| crate::stale::locked_in(&l, manager)).ok().map(|l| l.into_iter().collect())
}
/// An override is about a few packages, but an install can move others.
fn moved(old: &Option<BTreeSet<(String, String)>>, new: &Option<BTreeSet<(String, String)>>) -> String {
    let (Some(old), Some(new)) = (old, new) else { return "Which versions changed is not known.".into() };
    let of = |all: &BTreeSet<(String, String)>, name: &str| all.iter().filter(|c| c.0 == name).map(|c| c.1.as_str()).collect::<Vec<_>>().join(" and ");
    let names: BTreeSet<&str> = old.symmetric_difference(new).map(|c| c.0.as_str()).collect();
    if names.is_empty() {
        return "No installed version changed.".into();
    }
    let or = |s: String| if s.is_empty() { "none".to_string() } else { s };
    let some: Vec<String> = names.iter().take(8).map(|n| format!("{n} from {} to {}", or(of(old, n)), or(of(new, n)))).collect();
    format!("{} package{} changed version: {}{}", names.len(), if names.len() == 1 { "" } else { "s" }, some.join(", "), if names.len() > 8 { " and others" } else { "" })
}
/// What an update changed besides the packages it was about, and what is known to be vulnerable among what came in.
fn besides(host: &dyn Host, p: &Project, changes: &[Change], old: &[(String, String)], new: &[(String, String)], cancel: &Cancel) -> Vec<String> {
    if old.is_empty() || new.is_empty() {
        return Vec::new();
    }
    let others = |all: &[(String, String)]| Some(all.iter().filter(|c| !changes.iter().any(|x| x.package == c.0)).cloned().collect::<BTreeSet<_>>());
    let (a, b) = (others(old), others(new));
    let mut out: Vec<String> = (a != b).then(|| format!("Came along: {}", moved(&a, &b))).into_iter().collect();
    let fresh = crate::needed::added(&crate::needed::versions(old.to_vec()), &crate::needed::versions(new.to_vec()));
    if !fresh.is_empty() {
        match crate::needed::known(host, p, &fresh, cancel) {
            Ok(bad) => out.extend(bad.iter().take(5).map(|b| format!("This update brought in a known vulnerability: {} {}, {} ({})", b.package, b.version, b.title, b.severity.word()))),
            Err(e) => out.push(format!("Whether what came along has known vulnerabilities could not be looked up: {e}")),
        }
    }
    out
}
/// Writes these updates into a copy of a project the way an update does, with exact versions. Returns what is forced.
pub(crate) fn put_down(host: &dyn Host, q: &Project, manager: &str, updates: &[Update]) -> Result<Vec<String>, String> {
    let mut changes = changes(updates)?;
    for c in changes.iter_mut().filter(|c| c.to.is_none()) {
        c.to = Some(must(host, &q.path, &["npm", "view", "--", &c.package, "version"], SHORT)?.trim().to_string());
    }
    let (was, yaml) = (workspaces::of(host, &q.path)?, yaml(host, q));
    let lock = crate::stale::lockfile(host, &q.path, manager)?;
    let asks = workspaces::asks(&was, yaml.as_deref().unwrap_or_default(), Some((&lock, manager)));
    let copies = crate::stale::locked_in(&lock, manager).unwrap_or_default();
    let (fine, scoped, _) = apart(changes, &copies, manager);
    let (kept, edits, _) = plan(fine, &asks, &copies);
    write(host, q, manager, &kept, &edits, &scoped, true)?;
    Ok(kept.into_iter().filter(|c| c.forced).map(|c| c.package).collect())
}
/// When each version of a package came out.
pub(crate) fn dates(host: &dyn Host, p: &Project, name: &str, cancel: &Cancel) -> Option<BTreeMap<String, String>> {
    along::times(&view(host, p, managers::settled(host, &p.path), name, &["time"], cancel)?.stdout)
}
/// Puts it all back when a vulnerability came back without the overrides.
fn unless_worse(host: &dyn Host, store: &dyn Store, p: &Project, done: Patch, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    if done.still.is_empty() {
        return Ok(done);
    }
    tell(Said::Step("Putting everything back"));
    let why = format!("{} would be vulnerable again without {}", done.still.join(", "), if done.changes.len() == 1 { "this override" } else { "these overrides" });
    undo_unseen(host, store, p).map_err(|e| format!("{why}\nPutting it back failed too: {e}"))?;
    Err(format!("{why}\nEverything was put back."))
}
/// Takes out overrides that the person chose, then installs and checks like an update. When a vulnerability comes back
/// without them, everything is put back.
pub fn drop_overrides(host: &dyn Host, store: &dyn Store, p: &Project, keys: &[String], cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    if keys.is_empty() {
        return Err("no override was chosen".into());
    }
    let r = apply_unseen(host, store, p, What::Spare(keys), cancel, tell).and_then(|done| unless_worse(host, store, p, done, tell));
    let Ok(done) = &r else { return told(store, Area::Security, Some(&p.id), "", "Did not remove the overrides", r) };
    note(store, Area::Security, Some(&p.id), if done.good() { How::Done } else { How::Warn }, &format!("Removed the overrides of {}", names(&keys.iter().map(String::as_str).collect::<Vec<_>>())), &[details(done), done.notes.clone()].concat().join("\n"));
    r
}
/// Has a tool fix the overrides it can fix by itself, then installs and checks like an update. When a vulnerability comes
/// back without them, everything is put back.
pub fn mend(host: &dyn Host, store: &dyn Store, p: &Project, tool: &str, rule: Option<&str>, cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    let r = || -> Result<Patch, String> {
        let tool = tools::scanner(tool).filter(|t| t.mends()).ok_or(format!("`{tool}` is no tool that can fix overrides"))?;
        if store.load_settings()?.off.contains(tool.about().id) {
            return Err(format!("{} is off in Settings", tool.about().name));
        }
        unless_worse(host, store, p, apply_unseen(host, store, p, What::Overrides(tool, rule), cancel, tell)?, tell)
    }();
    let Ok(done) = &r else { return told(store, Area::Security, Some(&p.id), "", "Did not fix the overrides", r) };
    note(store, Area::Security, Some(&p.id), if done.good() { How::Done } else { How::Warn }, &format!("Fixed the overrides of {}", names(&done.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>())), &[details(done), done.notes.clone()].concat().join("\n"));
    r
}

/// Sets up Biome in a project whose lint script cannot run. That it finds something is no reason to put it back.
pub fn lint(host: &dyn Host, store: &dyn Store, p: &Project, style: Option<&str>, cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    let r = apply_unseen(host, store, p, What::Lint(style), cancel, tell);
    let Ok(done) = &r else { return told(store, Area::Packages, Some(&p.id), "", "Did not set up Biome", r) };
    note(store, Area::Packages, Some(&p.id), if done.broke() { How::Warn } else { How::Done }, "Set up Biome", &done.linted.as_ref().map(Linted::told).unwrap_or_default());
    r
}

/// What Biome finds in a project at any time, see [`lint::look`]. A rule is not changed while an update runs there.
pub fn lint_now(host: &dyn Host, store: &dyn Store, p: &Project, rule: Option<(&str, bool)>, cancel: &Cancel) -> Result<Option<Linted>, String> {
    let _lock = match rule {
        Some(_) => Some(store.lock_patches(&p.id)?.ok_or(BUSY)?),
        None => None,
    };
    lint::look(host, p, rule, cancel)
}

/// Has Biome look again while its setup waits, with this rule as a warning or off if one is given.
pub fn lint_again(host: &dyn Host, store: &dyn Store, p: &Project, rule: Option<(&str, bool)>, cancel: &Cancel) -> Result<Patch, String> {
    let mut past = history(host, store, p)?;
    let _lock = store.lock_patches(&p.id)?.ok_or(BUSY)?;
    let done = past.first_mut().filter(|l| l.stage == Stage::Applied).ok_or("no setup of a linter is waiting")?;
    let was = done.linted.clone().ok_or("no setup of a linter is waiting")?;
    if packages::look(host, &p.path)?.0 != done.fingerprint {
        return Err("package.json or the lockfile changed since: use Git from here".into());
    }
    // It may have been changed by hand meanwhile, which is fine.
    let now = host.read_file(&format!("{}/{}", p.path, lint::CONFIG))?;
    let mut l = Linted { config: now.clone(), ..was };
    if let Some((rule, off)) = rule {
        l.config = lint::choose(&now, rule, off)?;
        put(host, p, lint::CONFIG, &l.config)?;
    }
    let look = || {
        let rules = lint::report(host, p, &l, cancel)?;
        let argv = checks(host, p)?.run.into_iter().find(|c| c.0 == "Lint").map(|c| c.1);
        Ok::<_, String>((rules, argv.map(|a| command(host, p, &a, CHECK, cancel).map(|o| (o.ok(), tail(&o)))).transpose()?))
    };
    let (rules, ran) = match look() {
        Ok(r) => r,
        Err(e) => {
            if rule.is_some() {
                put(host, p, lint::CONFIG, &now)?;
            }
            return Err(e);
        }
    };
    l.rules = rules;
    if let (Some(c), Some((ok, said))) = (done.checks.iter_mut().find(|c| c.name == "Lint"), ran) {
        (c.after, c.output) = (Some(ok), if ok { String::new() } else { said });
    }
    done.linted = Some(l);
    let done = done.clone();
    store.save_patches(&p.id, &past)?;
    Ok(done)
}

fn stopped(host: &dyn Host, p: &Project) -> Result<(), String> {
    pages::clear(host, p)?;
    if host.port_open(p.port)? || host.services()?.iter().any(|s| s.id == p.id && s.alive) {
        return Err("stop it first: an install changes files the server is using".into());
    }
    Ok(())
}

/// What a reinstall did. There is nothing to commit: only node_modules changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reinstalled {
    pub at_ms: u64,
    /// What was not as the lockfile says, before.
    pub stale: Vec<Stale>,
    pub checks: Vec<Check>,
    /// Cancelled before every check had run.
    pub cut: bool,
    pub notes: Vec<String>,
}

/// Installs what the lockfile names, leaves package.json and the lockfile as they are, and runs the checks.
fn reinstall_unseen(host: &dyn Host, store: &dyn Store, p: &Project, cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Reinstalled, String> {
    let p = &tools::equipped(store, p)?;
    if history(host, store, p)?.first().is_some_and(|l| l.stage == Stage::Interrupted) {
        return Err("the last update was interrupted: undo it first".into());
    }
    let _lock = store.lock_patches(&p.id)?.ok_or(BUSY)?;
    stopped(host, p)?;
    let manager = packages::look(host, &p.path)?.1.ok_or("it has no lockfile yet: install it once first")?;
    tools::gate(host, p)?;
    usable(host, p, manager, cancel)?;
    let before = stale(host, &p.path, manager)?;
    if before.is_empty() {
        return Err("what is installed already matches the lockfile".into());
    }
    let _ = host.run(&Run { log: Some(RunLog { id: log_id(&p.id), title: "reinstall".into(), fresh: true }), ..Run::new([""; 0]) }, cancel);
    // Bun's binary one is left alone by a frozen install, and package.json by any but Yarn's: another one is a person's work.
    let had = there(host, p);
    let kept = had.iter().filter(|f| *f != "bun.lockb" && (manager == "yarn" || !f.ends_with("package.json"))).map(|f| Ok((host.read_file(&format!("{}/{f}", p.path))?, f))).collect::<Result<Vec<_>, String>>()?;
    let mut notes = Vec::new();
    tell(Said::Step("Installing what the lockfile has"));
    let here = built(host, p, manager)?;
    let done = install(host, p, manager, true, cancel, &mut notes).and_then(|()| run_builds(host, store, p, manager, true, &here, Unsaid::Ask { keep: true }, cancel, &mut notes));
    // Also when it failed. They may hold changes that are not committed, so Git is not asked.
    for (text, f) in &kept {
        if host.read_file(&format!("{}/{f}", p.path)).as_ref() != Ok(text) {
            put(host, p, f, text)?;
        }
    }
    for f in there(host, p).iter().filter(|f| FILES.contains(&f.as_str()) && !had.contains(f)) {
        files::remove_in(host, &p.path, f)?;
    }
    done?;
    let left = stale(host, &p.path, manager)?;
    if !left.is_empty() {
        return Err(format!("it installed, but not what the lockfile says ({}). The lockfile may not fit package.json any more.", crate::stale::summary(&left)));
    }
    let Checks { run, left_out, .. } = checks(host, p)?;
    if !left_out.is_empty() {
        notes.push(format!("Not run, because they may change more than this folder: {}", left_out.join(", ")));
    }
    let (mut checks, mut cut) = (Vec::new(), false);
    for (name, argv) in run {
        // There is no before to compare with, and the versions are the ones that were tried already.
        if argv[0] == pages::MARK {
            continue;
        }
        tell(Said::Step(&name));
        let Ok(out) = command(host, p, &argv, CHECK, cancel) else {
            cut = true;
            break;
        };
        tell(Said::Result(if out.ok() { "Passes" } else if out.end == End::TimedOut { "Took too long" } else { "Fails" }));
        checks.push(Check { name, before: None, after: Some(out.ok()), output: if out.ok() { String::new() } else { tail(&out) } });
    }
    tell(Said::Step("Scanning again"));
    if let Err(e) = packages::scan_saved(host, store, p, true, &Cancel::default()) {
        notes.push(format!("It could not be scanned afterwards: {e}"));
    }
    Ok(Reinstalled { at_ms: now_ms(), stale: before, checks, cut, notes })
}

/// Installs updates and says what they broke. Everything is put back when it does not get to the end.
const HELD: &str = " holds back new releases, and nothing else was selected.";

fn names(all: &[&str]) -> String {
    if all.len() > 3 { format!("{} and {} more", all[..2].join(", "), all.len() - 2) } else { all.join(", ") }
}

/// Whether an update could be made now without disturbing anyone, and if not why.
pub fn ready(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<(), String> {
    match history(host, store, p)?.first().map(|l| l.stage) {
        Some(Stage::Applied) => return Err("its last update still waits to be committed or undone".into()),
        Some(Stage::Interrupted) => return Err("its last update was interrupted".into()),
        _ => {}
    }
    if !builds::waiting(p, store.load_settings()?.rules.build_rule).is_empty() {
        return Err("the install scripts of packages wait for your answer".into());
    }
    store.lock_patches(&p.id)?.ok_or(BUSY)?;
    stopped(host, p).map_err(|e| if e.starts_with("stop it first") { "it is running".into() } else { e })?;
    on_branch(host, p)?;
    revertible(host, p)
}

/// How an event about updates that wait to be tried begins.
pub(crate) const READY: &str = "Ready to try: ";
pub enum Prepared {
    /// In the folder, for the person to try and commit.
    Ready(Patch),
    /// A check that passed no longer did, so nothing was kept; and what to say about it.
    PutBack(Patch, String),
    /// All of it is held back for its age, as said here.
    TooNew(String),
}
/// [`apply`] while nobody is looking: what breaks something is not left behind.
pub fn prepare(host: &dyn Host, store: &dyn Store, p: &Project, updates: &[Update], cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Prepared, String> {
    let failed = |text: &str, e: String| told::<Prepared>(store, Area::Packages, Some(&p.id), "", text, Err(e));
    let done = match apply_unseen(host, store, p, What::Updates(updates), cancel, tell) {
        Ok(d) => d,
        Err(e) if e.contains(HELD) => return Ok(Prepared::TooNew(e)),
        Err(e) => return failed("Could not prepare updates", e),
    };
    let changed = names(&done.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>());
    if !done.broke() {
        note(store, Area::Packages, Some(&p.id), if done.good() { How::Done } else { How::Warn }, &format!("{READY}{changed}"), &details(&done).join("\n"));
        return Ok(Prepared::Ready(done));
    }
    let broken = done.checks.iter().filter(|c| c.broke()).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
    tell(Said::Step("Putting everything back"));
    if let Err(e) = undo_unseen(host, store, p) {
        return failed(&format!("Could not put back an update after which {broken} failed"), e);
    }
    let why = format!("{broken} failed with {changed}, so everything was put back");
    note(store, Area::Packages, Some(&p.id), How::Warn, &why, &details(&done).join("\n"));
    Ok(Prepared::PutBack(done, why))
}

/// What went wrong first: where there is room for one line, that is the one to read.
fn details(done: &Patch) -> Vec<String> {
    let mut detail: Vec<String> = done.checks.iter().filter(|c| c.broke()).map(|c| format!("{} fails since then", c.name)).collect();
    detail.extend(done.still.iter().map(|n| format!("{n} is still vulnerable")));
    detail.extend(done.changes.iter().map(|c| if let Some(how) = &c.mended { format!("{}: {how}", c.package) } else { format!("{} from {} to {}", c.package, c.from.as_deref().unwrap_or("none"), c.now.as_deref().or(c.to.as_deref()).unwrap_or("latest")) }));
    detail.extend(done.skipped.iter().map(|s| s.told()));
    detail
}

pub fn apply(host: &dyn Host, store: &dyn Store, p: &Project, updates: &[Update], cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Patch, String> {
    let asked = names(&updates.iter().map(|u| u.package.as_str()).collect::<Vec<_>>());
    let r = apply_unseen(host, store, p, What::Updates(updates), cancel, tell);
    let Ok(done) = &r else { return told(store, Area::Packages, Some(&p.id), "", &format!("Did not update {asked}"), r) };
    note(store, Area::Packages, Some(&p.id), if done.good() { How::Done } else { How::Warn }, &format!("Updated {}", names(&done.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>())), &details(done).join("\n"));
    r
}
/// Installs what the lockfile names, leaves package.json and the lockfile as they are, and runs the checks.
pub fn reinstall(host: &dyn Host, store: &dyn Store, p: &Project, cancel: &Cancel, tell: &dyn Fn(Said)) -> Result<Reinstalled, String> {
    let r = reinstall_unseen(host, store, p, cancel, tell);
    let Ok(done) = &r else { return told(store, Area::Packages, Some(&p.id), "", "Could not reinstall packages", r) };
    record::add(host, store, p, "reinstalled", json!({ "summary": format!("Before: {}", crate::stale::summary(&done.stale)) }));
    note(store, Area::Packages, Some(&p.id), How::Done, "Reinstalled packages", &format!("Before: {}", crate::stale::summary(&done.stale)));
    r
}
/// Puts the last update back. Returns where to find what a person had done to those files, if that had to go.
pub fn undo(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<Option<String>, String> {
    let r = undo_unseen(host, store, p);
    if let Ok(Some(kept)) = &r {
        note(store, Area::Packages, Some(&p.id), How::Warn, "Undid the last update", kept);
        return r;
    }
    told(store, Area::Packages, Some(&p.id), "Undid the last update", "Could not undo the last update", r)
}
/// Commits one of several updates that were chosen from a list, and pushes it when asked. `at_ms` says which update was on
/// that list. Whatever would stop the push is looked for first, so that nothing is left halfway.
pub fn commit_listed(host: &dyn Host, store: &dyn Store, p: &Project, at_ms: u64, words: &Wording, push: bool) -> Result<(), String> {
    let ready = || -> Result<(), String> {
        let past = latest(host, store, p)?;
        if past[0].at_ms != at_ms {
            return Err("it was updated again since the list was made".into());
        }
        if let Some(why) = past[0].doubt() {
            return Err(why);
        }
        if push {
            let git = |argv: &[&str], t: u64| must(host, &p.path, &[&["git"], argv].concat(), Duration::from_secs(t));
            if git(&["remote"], 20)?.trim().is_empty() {
                return Err("it has no remote to push to".into());
            }
            git(&["symbolic-ref", "-q", "HEAD"], 20).map_err(|_| "it is not on a branch")?;
            git(&["fetch"], 120).map_err(|e| format!("its remote cannot be reached: {e}"))?;
            // Without an upstream the branch is new there.
            let behind = git(&["rev-list", "--count", "HEAD..@{upstream}"], 20).map_or(0, |n| n.trim().parse().unwrap_or(0));
            if behind > 0 {
                return Err(format!("the remote has {behind} commit{} that {} not here yet: pull first", if behind == 1 { "" } else { "s" }, if behind == 1 { "is" } else { "are" }));
            }
        }
        Ok(())
    };
    if let Err(e) = ready() {
        return told(store, Area::Git, Some(&p.id), "", "Could not commit the update", Err(e));
    }
    commit(host, store, p, words)?;
    if push {
        crate::project::task(host, store, p, &crate::project::Task::Push).map_err(|e| format!("it is committed, but the push failed: {e}"))?;
    }
    Ok(())
}

/// How committing several went, in a few lines: `wrong` has the name of each that failed, and why.
pub fn told_listed(all: usize, wrong: &[(String, String)], push: bool) -> String {
    const MOST: usize = 5;
    let (done, verb) = (all - wrong.len(), if push { "Committed and pushed" } else { "Committed" });
    let mut out = match (done, all) {
        _ if wrong.is_empty() => format!("{verb} {all} project{}.", if all == 1 { "" } else { "s" }),
        _ => format!("{verb} {done} of {all} projects."),
    };
    for (name, why) in wrong.iter().take(MOST) {
        let mut lines = why.lines().filter(|l| !l.trim().is_empty());
        let first = lines.next().unwrap_or("it failed");
        // One that ends like this says nothing without the next.
        let next = lines.next().filter(|_| first.ends_with(':')).map_or(String::new(), |l| format!(" {l}"));
        out += &format!("\n{name}: {first}{next}");
    }
    if wrong.len() > MOST {
        out += &format!("\nAnd {} more. Logs has them all.", wrong.len() - MOST);
    }
    out
}

pub fn commit(host: &dyn Host, store: &dyn Store, p: &Project, words: &Wording) -> Result<(), String> {
    told(store, Area::Git, Some(&p.id), "Committed the update", "Could not commit the update", commit_unseen(host, store, p, words))
}
/// Commits the update on a new branch, pushes it and opens a pull request. Returns its address.
pub fn pull_request(host: &dyn Host, store: &dyn Store, p: &Project, words: &Wording) -> Result<String, String> {
    let r = pull_request_unseen(host, store, p, words);
    let Ok(url) = &r else { return told(store, Area::Git, Some(&p.id), "", "Could not open a pull request", r) };
    note(store, Area::Git, Some(&p.id), How::Done, "Opened a pull request", url);
    r
}

pub(crate) const BUSY: &str = "its packages are being changed by another UanOps window or command";

/// The saved history, without a look at the project. An update nobody is working on any more was interrupted.
pub fn stored(store: &dyn Store, id: &str) -> Result<Vec<Patch>, String> {
    let begun = |all: &[Patch]| all.first().is_some_and(|l| l.stage == Stage::Begun);
    let past = store.load_patches(id)?;
    if !begun(&past) {
        return Ok(past);
    }
    let Some(_lock) = store.lock_patches(id)? else { return Ok(past) };
    // It may have ended between the two looks.
    let mut past = store.load_patches(id)?;
    if begun(&past) {
        past[0].stage = Stage::Interrupted;
        store.save_patches(id, &past)?;
    }
    Ok(past)
}

/// The updates applied to a project, newest first. One that was committed or put back with git is marked as such.
pub fn history(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<Vec<Patch>, String> {
    let mut past = stored(store, &p.id)?;
    if past.first().is_some_and(|l| l.stage == Stage::Applied) && revertible(host, p).is_ok() {
        past[0].stage = if untouched(host, p, &past[0])? { Stage::Committed } else { Stage::Replaced };
        store.save_patches(&p.id, &past)?;
    }
    // While nobody holds it, so not what somebody is putting back right now.
    if past.first().is_some_and(|l| l.stage == Stage::Interrupted) && let Some(_lock) = store.lock_patches(&p.id)?
        && store.load_patches(&p.id)?.first().is_some_and(|l| l.stage == Stage::Interrupted)
    {
        end_work(host, p)?;
    }
    // Put back by hand, packages and all: there is nothing left to undo.
    if past.first().is_some_and(|l| l.stage == Stage::Interrupted && l.linted.is_none()) && revertible(host, p).is_ok()
        && packages::look(host, &p.path)?.1.is_some_and(|m| stale(host, &p.path, m).is_ok_and(|s| s.is_empty()))
    {
        past[0].stage = Stage::Replaced;
        store.save_patches(&p.id, &past)?;
    }
    Ok(past)
}

/// Puts the dependency files back as they are in git and installs those.
fn undo_unseen(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<Option<String>, String> {
    let p = &tools::equipped(store, p)?;
    // What an interrupted one left behind may have been worked on since. That is kept elsewhere.
    let mut past = history(host, store, p)?;
    let cut = past.first().is_some_and(|l| l.stage == Stage::Interrupted);
    if !cut {
        past = latest(host, store, p)?;
    }
    let _lock = store.lock_patches(&p.id)?.ok_or(BUSY)?;
    stopped(host, p)?;
    let manager = packages::look(host, &p.path)?.1.ok_or("it has no lockfile")?;
    tools::gate(host, p)?;
    let kept = if cut { keep(host, p, &past[0].fingerprint, true)? } else { None };
    past[0].stage = Stage::Begun;
    store.save_patches(&p.id, &past)?;
    if cut {
        distrust(host, p, manager);
    }
    let left = match restore(host, store, p, manager, &past[0]) {
        Ok(left) => left,
        Err(e) => {
            past[0].stuck = Some(e.clone());
            store.save_patches(&p.id, &past)?;
            return Err(e);
        }
    };
    (past[0].stage, past[0].stuck) = (Stage::Undone, None);
    store.save_patches(&p.id, &past)?;
    record::add(host, store, p, "undone", json!({ "summary": message(&past[0]).0 }));
    let _ = packages::scan_quietly(host, store, p, &Cancel::default());
    Ok(match (kept, left) { (Some(k), Some(l)) => Some(format!("{k}\n{l}")), (k, l) => k.or(l) })
}

/// Commits the dependency files and nothing else.
fn commit_unseen(host: &dyn Host, store: &dyn Store, p: &Project, words: &Wording) -> Result<(), String> {
    let mut past = latest(host, store, p)?;
    commit_files(host, p, &past[0], words)?;
    past[0].stage = Stage::Committed;
    store.save_patches(&p.id, &past)?;
    committed(host, store, p, &past[0], words);
    Ok(())
}
/// The checks this project has that no update runs: switched off, or with nothing that may be run.
fn not_run(host: &dyn Host, p: &Project) -> Vec<String> {
    checks(host, p).map(|c| c.found.into_iter().filter(|f| f.off || f.command.is_empty()).map(|f| f.name).collect()).unwrap_or_default()
}
fn committed(host: &dyn Host, store: &dyn Store, p: &Project, patch: &Patch, words: &Wording) {
    let id = must(host, &p.path, &["git", "rev-parse", "HEAD"], SHORT).unwrap_or_default();
    record::add(host, store, p, "committed", json!({ "summary": words.of(patch).0, "commit": id.trim() }));
}

/// Commits on a new branch, pushes it and asks for a pull request. The project stays on that branch.
fn pull_request_unseen(host: &dyn Host, store: &dyn Store, p: &Project, words: &Wording) -> Result<String, String> {
    let mut past = latest(host, store, p)?;
    must(host, &p.path, &["gh", "auth", "status"], SHORT).map_err(|e| format!("GitHub's `gh` is not ready: {e}"))?;
    let base = must(host, &p.path, &["git", "branch", "--show-current"], SHORT)?.trim().to_string();
    if base.is_empty() {
        return Err("no branch is checked out".into());
    }
    // Before anything is changed; what the update itself brings is looked at below.
    crate::leaks::clear(host, store, p)?;
    // One that is there already would be taken for this one, and deleted when it goes wrong.
    let name = format!("{}/patch-{}", crate::SLUG, stamp(now_ms() / 1000));
    let taken = |b: &String| must(host, &p.path, &["git", "rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")], SHORT).is_ok();
    let branch = std::iter::once(name.clone()).chain((2..100).map(|n| format!("{name}-{n}"))).find(|b| !taken(b)).ok_or("every name for its branch is taken")?;
    if let Err(e) = project::perform(host, p, &Task::Create(branch.clone())).and_then(|()| commit_files(host, p, &past[0], words)) {
        // Nothing is on the new branch yet. A hook can fail after the switch to it. The old name comes from Git, whatever is in it.
        let back = must(host, &p.path, &["git", "switch", &base], Duration::from_secs(300));
        // One that complains can still have switched.
        let at = must(host, &p.path, &["git", "branch", "--show-current"], SHORT).unwrap_or_default();
        if at.trim() == base {
            let _ = must(host, &p.path, &["git", "branch", "-d", &branch], SHORT);
            return Err(e);
        }
        return Err(format!("{e}\nThe project is still on the new branch {branch}: {}", back.err().unwrap_or_default()));
    }
    past[0].stage = Stage::Committed;
    store.save_patches(&p.id, &past)?;
    committed(host, store, p, &past[0], words);
    let kept = |e| format!("{e}\nThe update is committed on {branch}.");
    crate::leaks::clear(host, store, p).and_then(|()| project::perform(host, p, &Task::Push)).map_err(kept)?;
    let (title, body) = words.of(&past[0]);
    let mut argv = vec!["gh", "pr", "create", "--base", &base, "--head", &branch, "--title", &title, "--body", &body];
    if !past[0].good() {
        argv.push("--draft");
    }
    let said = must(host, &p.path, &argv, Duration::from_secs(120)).map_err(kept)?;
    let url = said.lines().rev().map(str::trim).find(|l| l.starts_with("https://")).unwrap_or(&branch).to_string();
    past[0].pull_request = Some(url.clone());
    store.save_patches(&p.id, &past)?;
    Ok(url)
}

/// Two at a time: each one installs and builds.
pub fn apply_all(hosts: &Hosts, store: &dyn Store, jobs: &[(Project, Vec<Update>)], cancel: &Cancel, say: &(dyn Fn(&Project, Said) + Sync), done: &(dyn Fn(&Project, Result<Patch, String>) + Sync)) {
    crate::status::parallel(jobs, 2, |(p, updates)| {
        let r = if cancel.is_set() { Err("cancelled".into()) } else { hosts.get(&p.host).and_then(|h| apply(h.as_ref(), store, p, updates, cancel, &|t| say(p, t))) };
        done(p, r);
    });
}

/// The title and the rest, for a commit and a pull request alike.
/// How a commit of an update is worded. By default as `message` says.
#[derive(Clone, Default)]
pub struct Wording {
    /// Instead of the default first line; blank is the default.
    pub own: String,
    /// Without the list of packages and checks.
    pub plain: bool,
}
impl Wording {
    fn of(&self, patch: &Patch) -> (String, String) {
        let (title, body) = message(patch);
        let own = self.own.trim();
        (if own.is_empty() { title } else { own.into() }, if self.plain { String::new() } else { body })
    }
}

/// The default title of a commit, and the list below it.
pub fn message(patch: &Patch) -> (String, String) {
    let n = patch.changes.len();
    let fixes = patch.changes.iter().filter(|c| c.severity.is_some()).count();
    let safe = match fixes {
        0 => String::new(),
        1 => " (1 security fix)".into(),
        f => format!(" ({f} security fixes)"),
    };
    let mut body = String::new();
    let mended: Vec<&Change> = patch.changes.iter().filter(|c| c.mended.is_some()).collect();
    if !mended.is_empty() {
        body += &format!("Overrides:\n{}\n", mended.iter().map(|c| format!("- {}: {}", c.package, c.mended.as_deref().unwrap_or_default())).collect::<Vec<_>>().join("\n"));
    }
    for (head, want) in [("Security:", true), ("Dependencies:", false)] {
        let lines: Vec<String> = patch.changes.iter().filter(|c| c.mended.is_none() && c.severity.is_some() == want).map(|c| {
            let to = c.now.as_ref().or(c.to.as_ref()).map_or("latest", String::as_str);
            let from = c.from.as_ref().map_or(String::new(), |f| format!(" from {f}"));
            let other: Vec<&str> = c.fixes.iter().filter(|f| **f != c.package).map(String::as_str).collect();
            format!("- {}{from} to {to}{}{}", c.package, match (c.forced, &c.now) { (true, None) => " or newer, as an override", (true, _) => ", for every copy", _ => "" }, if other.is_empty() { String::new() } else { format!(", for {}", other.join(", ")) })
        }).collect();
        if !lines.is_empty() {
            body += &format!("{}{head}\n{}\n", if body.is_empty() { "" } else { "\n" }, lines.join("\n"));
        }
    }
    if !patch.checks.is_empty() {
        body += "\nChecks:\n";
        for c in &patch.checks {
            let how = match (c.before, c.after) {
                (_, Some(true)) => "passes",
                (Some(false), Some(false)) => "fails, as it did before",
                (_, Some(false)) => "FAILS since this update",
                _ => "not run",
            };
            let found = patch.linted.as_ref().filter(|l| c.name == "Lint" && !l.rules.is_empty()).map(Linted::told);
            body += &format!("- {}: {}\n", c.name, found.as_deref().unwrap_or(how));
        }
    }
    if !patch.still.is_empty() {
        body += &format!("\nStill reported as vulnerable: {}\n", patch.still.join(", "));
    }
    if let Some(l) = &patch.linted {
        let body = body.replacen("Dependencies:\n", "", 1).replacen("\nChecks:", &format!("- lint script: {}, was {}\n\nChecks:", l.script, l.was), 1);
        return ("chore(lint): set up Biome".into(), body);
    }
    if mended.len() == n && n > 0 {
        return (format!("chore(deps): clean up {n} override{}", if n == 1 { "" } else { "s" }), body);
    }
    (format!("chore(deps): update {n} package{}{safe}", if n == 1 { "" } else { "s" }), body)
}

// ---- the parts ----

fn command(host: &dyn Host, p: &Project, argv: &[String], timeout: Duration, cancel: &Cancel) -> Result<Output, String> {
    // `sh` stands for the shell of whichever system it is.
    if argv[0] == "sh" { titled(host, p, Run::script(&argv[2]), argv[2].clone(), timeout, cancel) } else { titled(host, p, Run::new(argv.iter().cloned()), argv.join(" "), timeout, cancel) }
}
/// In the environment of everything an update starts: the project's folder.
const WORK: &str = "UANOPS_WORKS_IN";
/// Ends what an update that was cut short left running: an npm that goes on would install over what is put back.
fn end_work(host: &dyn Host, p: &Project) -> Result<(), String> {
    files::ask(host, &Files::EndMarked { mark: format!("{WORK}={}", p.path) })
}
fn titled(host: &dyn Host, p: &Project, run: Run, title: String, timeout: Duration, cancel: &Cancel) -> Result<Output, String> {
    // CI: test runners run once instead of watching, and nothing asks questions.
    let mut run = run.cwd(&p.path).timeout(timeout);
    run.env = p.env.clone();
    run.log = Some(RunLog { id: log_id(&p.id), title, fresh: false });
    let out = host.run(&run.env(WORK, &p.path).env("CI", "true").env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0").env("COREPACK_ENABLE_AUTO_PIN", "0"), cancel)?;
    if out.end == End::Cancelled { Err("cancelled".into()) } else { Ok(out) }
}

/// Without the rest of a line that was cut: half a secret is not recognised any more.
pub(crate) fn whole(text: &str, cut: bool) -> &str {
    text.split_once('\n').filter(|_| cut).map_or(text, |x| x.1)
}
fn tail(out: &Output) -> String {
    const MOST: usize = 8000;
    let all = crate::host::plain(&format!("{}\n{}", out.stdout.trim_end(), out.stderr.trim_end()));
    let all = all.trim();
    let mut from = all.len().saturating_sub(MOST);
    while !all.is_char_boundary(from) {
        from += 1;
    }
    whole(&all[from..], from > 0).into()
}

/// The lines of a failed command that say what went wrong.
fn why(out: &Output) -> String {
    if out.end == End::TimedOut {
        return format!("no answer in {} minutes", INSTALL.as_secs() / 60);
    }
    let all = tail(out);
    let lines: Vec<&str> = all.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let bad: Vec<&str> = lines.iter().copied().filter(|l| l.contains("ERR") || l.starts_with("npm error")).take(6).collect();
    if bad.is_empty() { lines[lines.len().saturating_sub(4)..].join("\n") } else { bad.join("\n") }
}

/// `20261223-140509`, in UTC.
pub(crate) fn stamp(secs: u64) -> String {
    let (y, m, d) = crate::when::civil(secs / 86400);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", secs / 3600 % 24, secs / 60 % 60, secs % 60)
}

fn mark(p: &Project) -> String {
    format!("{}/node_modules/{MARK}", p.path)
}

/// Runs a command that changes node_modules. The mark stays when it was stopped halfway, also when UanOps itself was:
/// what is there then can be cut off files in packages that look installed, which npm does not look at again.
fn installing(host: &dyn Host, p: &Project, argv: &[String], gate: Option<&dyn Gate>, cancel: &Cancel) -> Result<Output, String> {
    files::write(host, mark(p), "")?;
    // A rebuild downloads nothing from the registry.
    let out = match gate.filter(|_| argv[1] != "rebuild") {
        Some(g) => {
            let through = |args: &[String], env: Option<(String, String)>| {
                let argv = [argv, args].concat();
                titled(host, &Project { env: p.env.clone().into_iter().chain(g.choices(&p.rules)).chain(env).collect(), ..p.clone() }, Run::new(g.wrap(host, &argv)?), format!("{}, through {}", argv.join(" "), g.about().name), INSTALL, cancel)
            };
            match only_older(host, p, &argv[0], g.hours(&p.rules), cancel) {
                Some((args, env)) => match through(&args, env)? {
                    // Such as an urgent fix that the gate lets through, or a manager that does not know the limit yet.
                    out if out.end == End::Exited && too_strict(&out) => through(&[], None)?,
                    out => out,
                },
                None => through(&[], None)?,
            }
        }
        None => command(host, p, argv, INSTALL, cancel)?,
    };
    if out.end == End::Exited {
        files::remove(host, mark(p))?;
        files::ask::<()>(host, &Files::Prune { path: format!("{}/node_modules", p.path) })?;
    }
    Ok(out)
}

/// What is added to a command: arguments, and a variable.
pub(crate) type Limit = (Vec<String>, Option<(String, String)>);
/// What has a package manager itself pass over versions that a gate refuses, also of packages that others bring along.
/// The gate hides those, but not in the list of versions that a manager kept from before.
/// None when the project or the person has set a limit that is at least as strict: that one stays.
pub(crate) fn only_older(host: &dyn Host, p: &Project, manager: &str, hours: u64, cancel: &Cancel) -> Option<Limit> {
    if hours == 0 {
        return None;
    }
    let set = |key: &str| {
        let mut run = Run::new([manager, "config", "get", key]).cwd(&p.path).timeout(SHORT);
        run.env = p.env.clone();
        host.run(&run, cancel).ok().filter(Output::ok).map(|o| o.stdout.trim().to_string()).unwrap_or_default()
    };
    let flag = |f: String| Some((vec![f], None));
    match manager {
        "npm" => {
            let before = set("before");
            let own = before.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit()) || set("min-release-age").parse::<f64>().is_ok_and(|days| days * 24.0 >= hours as f64);
            (!own).then(|| crate::notices::iso(now_ms().saturating_sub(hours * 3_600_000))).and_then(|date| flag(format!("--before={date}")))
        }
        "pnpm" => {
            let own = yaml(host, p).is_some_and(|y| y.lines().any(|l| l.starts_with("minimumReleaseAge:"))) || set("minimum-release-age").parse::<f64>().is_ok_and(|minutes| minutes >= hours as f64 * 60.0);
            (!own).then(|| format!("--config.minimumReleaseAge={}", hours * 60)).and_then(flag)
        }
        "yarn" => {
            let new = managers::lockfile(host, &p.path, manager).is_ok_and(|l| managers::berry(&l));
            let own = new && managers::wait(host, p, cancel).is_some_and(|(ms, _)| ms >= hours * 3_600_000);
            (new && !own).then(|| (Vec::new(), Some(("YARN_NPM_MINIMAL_AGE_GATE".into(), (hours * 60).to_string()))))
        }
        "bun" => {
            let own = host.read_file(&format!("{}/bunfig.toml", p.path)).is_ok_and(|t| t.contains("minimumReleaseAge"));
            (!own).then(|| format!("--minimum-release-age={}", hours * 3600)).and_then(flag)
        }
        _ => None,
    }
}
/// Whether it was the limit of [`only_older`] that an install failed on.
pub(crate) fn too_strict(out: &Output) -> bool {
    ["with a date before", "minimumReleaseAge", "NO_MATURE_MATCHING_VERSION", "YN0082", "npmMinimalAgeGate", "minimum-release-age", "minimum release age"].iter().any(|s| out.stdout.contains(s) || out.stderr.contains(s))
}

/// NODE_ENV=production around would leave out the dev dependencies.
fn whole_tree(p: &Project) -> Project {
    let mut q = p.clone();
    q.env.insert("NODE_ENV".into(), "development".into());
    q
}
/// npm refuses packages that do not officially support each other's versions. It is asked once more to take them, and then
/// that is said.
fn lenient(host: &dyn Host, p: &Project, argv: &mut Vec<String>, gate: Option<&dyn Gate>, cancel: &Cancel) -> Result<(Output, bool), String> {
    let out = installing(host, p, argv, gate, cancel)?;
    if argv[0] != "npm" || out.ok() || !tail(&out).contains("ERESOLVE") {
        return Ok((out, false));
    }
    argv.push("--legacy-peer-deps".into());
    Ok((installing(host, p, argv, gate, cancel)?, true))
}
/// Says once that npm had to be told to let versions pass that do not officially fit.
fn say_lenient(notes: &mut Vec<String>) {
    const SAID: &str = "Some packages do not officially support each other's versions. It was installed with --legacy-peer-deps.";
    if !notes.iter().any(|n| n == SAID) {
        notes.push(SAID.into());
    }
}
fn npm_update(host: &dyn Host, p: &Project, names: Vec<String>, gate: Option<&dyn Gate>, cancel: &Cancel, notes: &mut Vec<String>) -> Result<(), String> {
    let mut argv: Vec<String> = ["npm", "update", "--no-audit", "--no-fund"].into_iter().chain(["--ignore-scripts"]).map(String::from).chain(names).collect();
    let (out, legacy) = lenient(host, &whole_tree(p), &mut argv, gate, cancel)?;
    if !out.ok() {
        return Err(gate.and_then(|g| g.stopped(&tail(&out), &p.rules)).unwrap_or_else(|| refused::explain(host, p, why(&out))));
    }
    if legacy {
        say_lenient(notes);
    }
    Ok(())
}

/// The command that installs what the project asks for, and what makes it run no scripts.
fn install_command(host: &dyn Host, p: &Project, manager: &str, frozen: bool) -> Result<(Vec<String>, &'static str), String> {
    Ok(match manager {
        "yarn" | "bun" => { let lock = managers::lockfile(host, &p.path, manager)?; (managers::install(manager, &lock, frozen), managers::quietly(manager, &lock)) }
        "pnpm" => (["pnpm", "install", "--no-frozen-lockfile"].map(String::from).into(), "--ignore-scripts"),
        _ => (["npm", "install", "--no-audit", "--no-fund"].map(String::from).into(), "--ignore-scripts"),
    })
}
/// Installs without running any script; those are for [`run_builds`], once everything is there.
///
/// With `frozen`, Yarn and Bun leave the lockfile alone or fail; npm and pnpm may still touch it.
fn install(host: &dyn Host, p: &Project, manager: &str, frozen: bool, cancel: &Cancel, notes: &mut Vec<String>) -> Result<(), String> {
    let (mut argv, silent) = install_command(host, p, manager, frozen)?;
    argv.push(silent.into());
    let members = workspaces::of(host, &p.path)?;
    // From scratch after one that was stopped halfway. The mark goes last, so this can be stopped too.
    if files::ask::<Option<u64>>(host, &Files::Size { path: mark(p) })?.is_some() && unbuilt(host, p).is_none() {
        end_work(host, p)?;
        files::ask::<()>(host, &Files::Empty { path: format!("{}/node_modules", p.path), keep: MARK.into() })?;
        for m in &members[1..] {
            files::remove(host, format!("{}/{}/node_modules", p.path, m.dir))?;
        }
    }
    let gate = tools::gate(host, p)?;
    if let Some(g) = gate {
        // The gate does not see what comes from a cache.
        g.vet(host, &locked(host, &p.path, manager)?, cancel)?;
    }
    let q = whole_tree(p);
    let (out, legacy) = lenient(host, &q, &mut argv, gate, cancel)?;
    if legacy && out.ok() {
        say_lenient(notes);
    }
    // pnpm has been seen to fail and still report success.
    if !out.ok() || (manager == "pnpm" && tail(&out).contains("ERR_PNPM_")) {
        return Err(gate.and_then(|g| g.stopped(&tail(&out), &p.rules)).unwrap_or_else(|| refused::explain(host, p, why(&out))));
    }
    if let Some(g) = gate {
        // The install may have changed the lockfile.
        if let Err(e) = locked(host, &p.path, manager).and_then(|l| g.vet(host, &l, cancel)) {
            files::write(host, mark(p), "")?;
            return Err(e);
        }
    }
    Ok(())
}

/// The installed packages with install scripts. After an install that stopped for an answer, those from before it.
fn built(host: &dyn Host, p: &Project, manager: &str) -> Result<Vec<Built>, String> {
    if files::ask::<Option<u64>>(host, &Files::Size { path: mark(p) })?.is_some() {
        return Ok(unbuilt(host, p).unwrap_or_default());
    }
    in_use(host, p, manager)
}
/// pnpm and Bun leave versions lying about that are no longer used, or never were because an install was put back. Taking one
/// of those for installed would run its script, or skip it, without a word.
fn in_use(host: &dyn Host, p: &Project, manager: &str) -> Result<Vec<Built>, String> {
    let mut all = builds::installed(host, &p.path)?;
    let list = match manager {
        _ if all.is_empty() => return Ok(all),
        "npm" => {
            // A package can be installed under the name of another and claim to be it. npm notes what it really is.
            let real: Value = host.read_file(&format!("{}/node_modules/.package-lock.json", p.path)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            for b in &mut all {
                if let Some(n) = real["packages"][&b.folder]["name"].as_str() {
                    b.name = n.into();
                }
            }
            return Ok(all);
        }
        // Its own record of what it installed. Without one there is no telling, so nothing counts as installed.
        "pnpm" => match host.read_file(&format!("{}/node_modules/.pnpm/lock.yaml", p.path)) { Ok(l) => crate::stale::locked_in(&l, manager)?, Err(_) => return Ok(Vec::new()) },
        "bun" => locked(host, &p.path, manager)?,
        _ => return Ok(all),
    };
    let list: BTreeSet<(String, String)> = list.into_iter().collect();
    Ok(all.into_iter().filter(|b| list.contains(&(b.name.clone(), b.version.clone()))).collect())
}
/// What the mark of an install says that is whole, but whose install scripts were not run. None for one that was cut short.
fn unbuilt(host: &dyn Host, p: &Project) -> Option<Vec<Built>> {
    serde_json::from_str(&host.read_file(&mark(p)).ok()?).ok()
}

/// What becomes of an install script nobody said anything about.
enum Unsaid<'a> {
    /// The install stops for an answer. `keep` leaves a mark for the next one to go on from; without it, the caller puts all back.
    Ask { keep: bool },
    /// It runs if this version was there before. Any others are left out, and that is said. None knows of no version.
    Leave(Option<&'a [Built]>),
}

/// Runs the install scripts of packages that are new since `here` and may run them, then the project's own.
#[allow(clippy::too_many_arguments)]
fn run_builds(host: &dyn Host, store: &dyn Store, p: &Project, manager: &str, frozen: bool, here: &[Built], unsaid: Unsaid, cancel: &Cancel, notes: &mut Vec<String>) -> Result<(), String> {
    let members = workspaces::of(host, &p.path)?;
    let gate = tools::gate(host, p)?;
    let q = whole_tree(p);
    let all = in_use(host, p, manager)?;
    let rule = {
        // As it is now: it may have been changed since the project was read.
        let own = store.load_registry()?.projects.into_iter().find(|x| x.id == p.id);
        builds::rule(own.as_ref().unwrap_or(p), store.load_settings()?.rules.build_rule)
    };
    let list = if all.is_empty() { None } else { Some(allows(host, p, manager, &members[0].pkg)?) };
    let named = |b: &Built| list.as_ref().and_then(|d| d(&b.name));
    // Under another name it may only pose as one that the project trusts.
    let does = |b: &Built| named(b).filter(|y| !y || b.alias() == b.name);
    // The package manager would not run these either.
    let (off, all): (Vec<Built>, Vec<Built>) = all.into_iter().partition(|b| does(b) == Some(false));
    let off: Vec<Built> = off.into_iter().filter(|b| !here.contains(b)).collect();
    if manager == "npm" && !off.is_empty() && rule != Rule::Never && matches!(unsaid, Unsaid::Ask { .. }) {
        let mut names: Vec<&str> = off.iter().map(|b| b.name.as_str()).collect();
        names.sort();
        names.dedup();
        notes.push(format!("npm holds back the install scripts of {}, because this project has not approved them. To approve them, run `npm approve-scripts {}` in the project.", names.join(", "), names.join(" ")));
    }
    let (own, every) = builds::said(store, &p.id)?;
    let refused = |b: &Built| [&own, &every].into_iter().find_map(|l| l.get(&b.key()).filter(|x| x.runs == b.runs).and_then(|x| x.allow)) == Some(false);
    let mut held = all.iter().any(refused);
    let had = match unsaid { Unsaid::Leave(Some(h)) => h, _ => &[] };
    let mut new = builds::sort(all, here, had, &own, &every, &|b| does(b) == Some(true));
    match rule {
        Rule::Ask => {}
        Rule::Manager => {
            if !new.asks.is_empty() && silenced(host, p, manager, cancel) {
                new.asks.clear();
                held = true;
            }
            // All managers but npm go by a list of names, and these only pose as one on it.
            let (pose, run): (Vec<Built>, Vec<Built>) = std::mem::take(&mut new.asks).into_iter().partition(|b| manager != "npm" && named(b) == Some(true));
            new.run.extend(run);
            if !pose.is_empty() {
                held = true;
                notes.push(format!("Install scripts that were not run, because these packages are installed under another name: {}", builds::names(&pose)));
            }
        }
        // As with scripts switched off in the package manager: not the project's own either, and no answer changes that.
        Rule::Never => {
            builds::ask(store, &p.id, &[])?;
            let left: Vec<Built> = [new.run, new.refused, new.asks].concat();
            let mut skipped = if left.is_empty() { Vec::new() } else { vec![builds::names(&left)] };
            skipped.extend(OWN.iter().filter(|s| members.iter().any(|m| m.pkg["scripts"][**s].is_string())).map(|s| format!("the project's own {s}")));
            if !skipped.is_empty() {
                notes.push(format!("Install scripts that were not run, because your settings say never: {}. If a check fails, that may be why.", skipped.join(", ")));
            }
            return Ok(());
        }
    }
    if let Unsaid::Ask { keep } = unsaid {
        // npm and Yarn 1 can be told to run none at all.
        if !new.asks.is_empty() && silenced(host, p, manager, cancel) {
            new.asks.clear();
            held = true;
        }
        builds::ask(store, &p.id, &new.asks)?;
        if !new.asks.is_empty() {
            if keep {
                files::write(host, mark(p), &serde_json::to_string(here).map_err(|e| e.to_string())?)?;
            }
            return Err(format!("{}:\n{}\nAllow or refuse {}, then try again. None of them ran.", builds::ASKS, builds::told(&new.asks), if new.asks.len() == 1 { "it" } else { "each" }));
        }
    } else if let Unsaid::Leave(None) = unsaid {
        new.run.append(&mut new.asks);
    } else if !new.asks.is_empty() {
        held = true;
        notes.push(format!("Install scripts that were not run, because nobody has allowed them: {}", builds::names(&new.asks)));
    }
    if !new.refused.is_empty() {
        notes.push(format!("Install scripts that were not run, because you refused them: {}. If a check fails, that may be why.", builds::names(&new.refused)));
    }
    let strange = !on_install(host, p, &members).is_empty();
    let scripts: Vec<(&Member, &str)> = members[1..].iter().chain(&members[..1]).flat_map(|m| OWN.iter().filter(|s| m.pkg["scripts"][**s].is_string()).map(move |s| (m, *s))).collect();
    let (yarn, pnp) = (manager == "yarn", manager == "yarn" && managers::plug_and_play(host, &p.path));
    let ok = |out: Output| if out.ok() { Ok(()) } else { Err(why(&out)) };
    // Yarn itself makes up for scripts that were held back, but for all of them.
    let again = !held && !strange;
    if pnp && !again {
        if !new.run.is_empty() || held {
            notes.push("The install scripts of packages were not run. If one needs it, run `yarn install` in the project.".into());
        }
        return Ok(());
    }
    if !new.run.is_empty() && !(yarn && again) {
        // By name: without names, the project's own scripts would run after all.
        let mut which: Vec<String> = new.run.iter().map(|b| format!("{}@{}", b.alias(), b.version)).collect();
        which.sort();
        which.dedup();
        let each = (manager == "pnpm" && members.len() > 1).then_some("-r");
        let argv: Vec<String> = [if manager == "pnpm" { manager } else { "npm" }, "rebuild"].into_iter().chain(each)
            // It is Yarn or Bun that says what may run there, not npm's own list. Only what is named is rebuilt.
            .chain((!["npm", "pnpm"].contains(&manager)).then_some("--dangerously-allow-all-scripts")).map(String::from).chain(which).collect();
        ok(installing(host, &q, &argv, gate, cancel)?)?;
    }
    if strange || (scripts.is_empty() && !(yarn && !new.run.is_empty())) {
        return Ok(());
    }
    if again {
        // There is nothing left to install.
        let (mut argv, _) = install_command(host, p, manager, frozen)?;
        return ok(lenient(host, &q, &mut argv, gate, cancel)?.0);
    }
    // Another install could run what was refused.
    for (m, s) in scripts {
        let at = Project { path: if m.dir.is_empty() { q.path.clone() } else { format!("{}/{}", q.path, m.dir) }, ..q.clone() };
        ok(command(host, &at, &["npm", "run", "--ignore-scripts", s].map(String::from), INSTALL, cancel)?)?;
    }
    Ok(())
}

/// Whether npm or Yarn 1 is set up to run no scripts at all.
fn silenced(host: &dyn Host, p: &Project, manager: &str, cancel: &Cancel) -> bool {
    ["npm", "yarn"].contains(&manager) && packages::printed(host, p, &[manager, "config", "get", "ignore-scripts"], cancel).is_ok_and(|o| o.ok() && o.stdout.trim() == "true")
}

/// npm goes by `allowScripts` in package.json or .npmrc since 11.16 or so, and runs nothing else since 12. It is asked itself what
/// is still open. What it was told not to run it also skips when a package is rebuilt by name, so that needs no question.
fn npm_allows(host: &dyn Host, p: &Project) -> Allows {
    let run = |argv: &[&str]| packages::printed(host, p, argv, &Cancel::default()).ok().filter(|o| o.ok()).map(|o| o.stdout);
    let open: Option<BTreeSet<String>> = run(&["npm", "install-scripts", "ls", "--json"]).and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| Some(v["allowScripts"].as_array()?.iter().filter_map(|x| x["name"].as_str().map(String::from)).collect()));
    let Some(open) = open else { return Box::new(|_| None) };
    let strict = major(host, p, "npm").is_some_and(|m| m >= 12) && run(&["npm", "config", "get", "dangerously-allow-all-scripts"]).is_none_or(|t| t.trim() != "true");
    Box::new(move |n| if !open.contains(n) { Some(true) } else if strict { Some(false) } else { None })
}

/// Whether the package manager runs the install scripts of a package, by its name. None when it does so for any package.
type Allows = Box<dyn Fn(&str) -> Option<bool>>;
fn allows(host: &dyn Host, p: &Project, manager: &str, pkg: &Value) -> Result<Allows, String> {
    if manager == "npm" {
        return Ok(npm_allows(host, p));
    }
    if manager != "pnpm" {
        return managers::allows(host, p, manager, &managers::lockfile(host, &p.path, manager)?, pkg);
    }
    let yaml = yaml(host, p).unwrap_or_default();
    let listed = yaml.lines().skip_while(|l| l.trim_end() != "onlyBuiltDependencies:").skip(1).map_while(|l| l.trim().strip_prefix("- ")).map(|l| l.trim_matches([' ', '\'', '"']).to_string());
    let list: BTreeSet<String> = pkg["pnpm"]["onlyBuiltDependencies"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).chain(listed).chain(allowed_builds(&yaml)).collect();
    // Before pnpm 10, no list meant every package.
    let any = yaml.lines().any(|l| l.split(" #").next().is_some_and(|l| l.trim_end() == "dangerouslyAllowAllBuilds: true")) || (list.is_empty() && major(host, p, "pnpm").is_some_and(|m| m < 10));
    Ok(Box::new(move |n| if list.contains(n) { Some(true) } else if any { None } else { Some(false) }))
}

/// The packages under `allowBuilds:` that may run their install scripts. A name can have versions behind it.
fn allowed_builds(yaml: &str) -> Vec<String> {
    yaml.lines().skip_while(|l| l.trim_end() != "allowBuilds:").skip(1).take_while(|l| l.starts_with([' ', '\t', '#']) || l.trim().is_empty())
        .filter_map(|l| l.split(" #").next()?.trim().rsplit_once(':')).filter(|(_, v)| v.trim() == "true")
        .map(|(k, _)| k.trim_matches([' ', '\'', '"'])).map(|k| k[1.min(k.len())..].find('@').map_or(k, |i| &k[..i + 1]).to_string()).collect()
}

fn yaml(host: &dyn Host, p: &Project) -> Option<String> {
    host.read_file(&format!("{}/pnpm-workspace.yaml", p.path)).ok()
}

fn put(host: &dyn Host, p: &Project, file: &str, text: &str) -> Result<(), String> {
    files::write(host, format!("{}/{file}", p.path), text)
}

const SECTIONS: [&str; 3] = ["dependencies", "devDependencies", "optionalDependencies"];
/// The project asks for it itself.
fn direct(pkg: &Value, name: &str) -> bool {
    SECTIONS.iter().any(|s| pkg[*s].get(name).is_some())
}

/// The same kind of range as before, at another version.
fn range(old: &str, to: &str) -> Result<String, String> {
    if old.contains([':', '/']) {
        return Err(format!("it comes from {old}, not from the registry"));
    }
    let mark = match old.trim().chars().next() {
        Some('~') => "~",
        Some(c) if c.is_ascii_digit() => "",
        _ => "^",
    };
    Ok(format!("{mark}{to}"))
}

/// An override for this version or newer, within the upper limit the old one had.
fn floor(old: Option<&str>, to: &str) -> String {
    let limit = old.filter(|o| !o.contains("||")).and_then(|o| o.split_whitespace().find(|w| w.starts_with('<') && !w.starts_with("<=")));
    match limit {
        Some(l) if compare(to, &l[1..]).is_lt() => format!(">={to} {l}"),
        _ => format!(">={to}"),
    }
}

/// Writes the changes to every package.json they are about, and to pnpm-workspace.yaml when the overrides or the versions live
/// there, keeping their order and indent. With `pin`, they name one version. For overrides because a lockfile keeps an older one
/// that a mere range asks to leave (seen with pnpm 10).
fn write(host: &dyn Host, p: &Project, manager: &str, changes: &[Change], edits: &[Edit], scoped: &BTreeSet<String>, pin: bool) -> Result<(), String> {
    let mut members = workspaces::of(host, &p.path)?;
    let old: Vec<Value> = members.iter().map(|m| m.pkg.clone()).collect();
    let yaml_was = (manager == "pnpm").then(|| yaml(host, p)).flatten();
    let mut yaml = yaml_was.clone();
    let in_yaml = manager == "pnpm" && (yaml.as_ref().is_some_and(|y| y.lines().any(|l| l.starts_with("overrides:"))) || (changes.iter().any(|c| c.forced) && only_yaml(host, p)));
    if in_yaml {
        yaml.get_or_insert_default();
    }
    // Yarn and Bun do not know `$name` in an override, so they are given the range itself.
    let own = ["yarn", "bun"].contains(&manager);
    // What Yarn has to know the locked versions by from now on.
    let mut ranges: Vec<(&str, &str, String)> = Vec::new();
    for c in changes {
        let to = c.to.as_deref().ok_or("no version")?;
        for e in edits.iter().filter(|e| e.package == c.package) {
            let want = |old: &str| -> Result<String, String> {
                let want = range(old, &e.to).map_err(|e| format!("{}: {e}", c.package))?;
                Ok(if pin && (own || !c.forced) { e.to.clone() } else { want })
            };
            if let Some(catalog) = &e.catalog {
                let now = workspaces::asks(&members, yaml.as_deref().unwrap_or_default(), None).into_iter().find(|a| a.name == e.package && a.dir == e.dir).map(|a| a.range).unwrap_or_default();
                if now.starts_with("catalog:") {
                    return Err(format!("{}: its version is in a catalog UanOps cannot change: do that by hand", c.package));
                }
                if !workspaces::set_catalog(yaml.as_mut(), &mut members[0].pkg, catalog, &e.package, &want(&now)?) {
                    return Err(format!("{}: it is not in the catalog", c.package));
                }
                continue;
            }
            let pkg = &mut members.iter_mut().find(|m| m.dir == e.dir).ok_or("a package.json is gone")?.pkg;
            for section in SECTIONS {
                if let Some(v) = pkg.get_mut(section).and_then(|s| s.get_mut(&c.package)) {
                    let new = want(v.as_str().unwrap_or_default())?;
                    ranges.push((&c.package, &e.to, new.clone()));
                    *v = new.into();
                }
            }
        }
        let asked_anywhere = edits.iter().any(|e| e.package == c.package);
        if !asked_anywhere && !c.forced {
            return Err(format!("{} is not in package.json", c.package));
        }
        let pkg = &mut members[0].pkg;
        let limited = scoped.contains(&c.package);
        let old = match yaml.as_ref().filter(|_| in_yaml) {
            _ if limited => None,
            Some(y) => packages::yaml_overrides(y).into_iter().find(|(k, _)| *k == c.package).map(|(_, v)| v),
            None => forced_now(pkg, manager, &c.package),
        };
        if !c.forced && old.is_none() {
            continue;
        }
        // An override may only say `$name`, or what package.json asks for, when that is about the package.json at the top.
        let here = direct(pkg, &c.package) && !asked(pkg, &c.package).contains(':');
        let want = match (here, c.forced) {
            // Other copies follow the project's own version. npm refuses an override that differs from it, even for a moment.
            // One that is there already would hold the update back.
            (true, _) if own => asked(pkg, &c.package),
            (true, true) if pin && manager == "pnpm" => to.to_string(),
            (true, _) => format!("${}", c.package),
            (false, _) if pin => to.to_string(),
            (false, _) if limited => format!("^{to}"),
            (false, _) => floor(old.as_deref(), to),
        };
        ranges.push((&c.package, to, want.clone()));
        let key = if limited { format!("{}@<{to}", c.package) } else { c.package.clone() };
        force(pkg, yaml.as_mut().filter(|_| in_yaml), manager, &key, &want)?;
    }
    for (m, _) in members.iter().zip(old).filter(|(m, old)| m.pkg != *old) {
        put(host, p, &m.file(), &crate::lint::pretty(&m.text, &m.pkg)?)?;
    }
    if manager == "yarn" && !pin {
        let old = managers::lockfile(host, &p.path, manager)?;
        let lock = ranges.iter().fold(old.clone(), |lock, (name, to, range)| managers::also(&lock, name, to, range));
        if lock != old {
            put(host, p, "yarn.lock", &lock)?;
        }
    }
    match yaml {
        Some(y) if Some(&y) != yaml_was.as_ref() && !y.is_empty() => put(host, p, YAML, &y),
        _ => Ok(()),
    }
}
/// pnpm 11 no longer reads what package.json says about overrides.
fn only_yaml(host: &dyn Host, p: &Project) -> bool {
    major(host, p, "pnpm").is_some_and(|m| m >= 11)
}
fn major(host: &dyn Host, p: &Project, manager: &str) -> Option<u32> {
    let mut run = Run::new([manager, "--version"]).cwd(&p.path).timeout(SHORT);
    run.env = p.env.clone();
    let out = host.run(&run.env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"), &Cancel::default());
    out.ok().filter(|o| o.ok())?.stdout.trim().split('.').next()?.parse().ok()
}
/// An earlier override of the same kind, for older versions of the same major one, which the new one replaces.
fn outdated(key: &str, new: &str) -> bool {
    let part = |k: &str| k.rsplit_once("@<").map(|(n, v)| (n.to_string(), v.to_string()));
    matches!((part(key), part(new)), (Some((a, old)), Some((b, to))) if a == b && old != to && !later(&old, &to) && !later(&to, &old))
}

fn force(pkg: &mut Value, yaml: Option<&mut String>, manager: &str, name: &str, range: &str) -> Result<(), String> {
    if let Some(y) = yaml {
        for (k, _) in packages::yaml_overrides(y).iter().filter(|(k, _)| outdated(k, name)) {
            let mine = |l: &str| l.starts_with([' ', '\t']) && l.trim().rsplit_once(": ").is_some_and(|x| x.0.trim_matches(['\'', '"']) == k);
            *y = y.lines().filter(|l| !mine(l)).map(|l| format!("{l}\n")).collect();
        }
        *y = yaml_set(y, name, range);
        return Ok(());
    }
    let detailed = || format!("{name} already has a more detailed override; change that by hand");
    let mut key = name.to_string();
    if manager == "yarn" {
        let all: Vec<&String> = pkg["resolutions"].as_object().into_iter().flatten().map(|x| x.0).filter(|k| managers::target(k) == name).collect();
        if all.iter().any(|k| *k != name && k.strip_prefix("**/") != Some(name)) {
            return Err(detailed());
        }
        key = all.first().map_or(key, |k| k.to_string());
    }
    let place: &[&str] = match manager {
        "pnpm" => &["pnpm", "overrides"],
        "yarn" => &["resolutions"],
        "bun" if pkg["resolutions"][name].is_string() || (pkg["overrides"].is_null() && pkg["resolutions"].is_object()) => &["resolutions"],
        _ => &["overrides"],
    };
    let mut at = pkg.as_object_mut().ok_or("package.json is not an object")?;
    for key in place {
        at = at.entry(*key).or_insert_with(|| Map::new().into()).as_object_mut().ok_or_else(|| format!("`{key}` in package.json is not an object"))?;
    }
    if at.get(&key).is_some_and(|v| !v.is_string()) {
        return Err(detailed());
    }
    at.retain(|k, _| !outdated(k, &key));
    at.insert(key, range.into());
    Ok(())
}
/// The override a package has now, where it is about every copy.
fn forced_now(pkg: &Value, manager: &str, name: &str) -> Option<String> {
    let at = |section: &Value, name: &str| section[name].as_str().map(String::from);
    match manager {
        "pnpm" => at(&pkg["pnpm"]["overrides"], name),
        "yarn" => at(&pkg["resolutions"], name).or_else(|| at(&pkg["resolutions"], &format!("**/{name}"))),
        "bun" => at(&pkg["overrides"], name).or_else(|| at(&pkg["resolutions"], name)),
        _ => at(&pkg["overrides"], name),
    }
}
/// The range the project itself has for it.
fn asked(pkg: &Value, name: &str) -> String {
    SECTIONS.iter().find_map(|s| pkg[*s][name].as_str()).unwrap_or_default().into()
}
/// The versions that are there now, for each edit. Without node_modules, the lockfile tells.
fn now(host: &dyn Host, p: &Project, manager: &str, edits: &[Edit]) -> Result<Vec<Option<String>>, String> {
    if manager == "yarn" && managers::plug_and_play(host, &p.path) {
        let asks = workspaces::asks(&workspaces::of(host, &p.path)?, "", Some((&managers::lockfile(host, &p.path, manager)?, manager)));
        return Ok(edits.iter().map(|e| asks.iter().find(|a| a.name == e.package && a.dir == e.dir)?.got.clone()).collect());
    }
    Ok(edits.iter().map(|e| workspaces::copy(host, &p.path, &e.dir, &e.package)).collect())
}

/// Whether Yarn can be used here, and how long it makes new versions wait: in ms, with the packages it does not ask it of.
fn usable(host: &dyn Host, p: &Project, manager: &str, cancel: &Cancel) -> Result<Option<(u64, Vec<String>)>, String> {
    if manager != "yarn" {
        return Ok(None);
    }
    let lock = managers::lockfile(host, &p.path, manager)?;
    managers::fits(host, p, manager, &lock, cancel)?;
    Ok(if managers::berry(&lock) { managers::wait(host, p, cancel) } else { None })
}

/// Sets one line under `overrides:`, leaving the rest and its comments alone.
fn yaml_set(yaml: &str, name: &str, value: &str) -> String {
    let line = |indent: &str| format!("{indent}'{name}': '{value}'");
    let mut lines: Vec<String> = yaml.lines().map(String::from).collect();
    let top = lines.iter().position(|l| l.starts_with("overrides:")).unwrap_or_else(|| {
        lines.push("overrides:".into());
        lines.len() - 1
    });
    let end = lines.iter().skip(top + 1).position(|l| !l.is_empty() && !l.starts_with([' ', '\t', '#'])).map_or(lines.len(), |n| top + 1 + n);
    let key = |l: &str| l.trim().rsplit_once(": ").map(|(k, _)| k.trim_matches(['\'', '"']).to_string());
    let indent = |l: &str| l[..l.len() - l.trim_start().len()].to_string();
    match (top + 1..end).find(|i| key(&lines[*i]).as_deref() == Some(name)) {
        Some(i) => lines[i] = line(&indent(&lines[i])),
        None => {
            let by = lines.get(top + 1).filter(|l| l.starts_with([' ', '\t'])).map_or("  ".into(), |l| indent(l));
            lines.insert(top + 1, line(&by));
        }
    }
    lines.join("\n") + "\n"
}

/// Every package.json, and the lockfile and what else says which versions to install.
fn there(host: &dyn Host, p: &Project) -> Vec<String> {
    let Ok((print, manager)) = packages::look(host, &p.path) else { return vec!["package.json".into()] };
    // A lockfile of Yarn or Bun next to the one in use is not touched by an update, except that npm keeps Yarn's up to date.
    let idle = |f: &str| (f, manager) != ("yarn.lock", Some("npm")) && packages::LOCKS.iter().any(|(l, m)| *l == f && ["yarn", "bun"].contains(m) && Some(*m) != manager);
    let own = workspaces::dirs(&print).into_iter().map(|d| if d.is_empty() { "package.json".into() } else { format!("{d}/package.json") });
    own.chain(FILES.into_iter().filter(|f| print.contains(&format!(" {f}\n")) && !idle(f)).map(String::from)).collect()
}
/// A git command about files.
fn on<'a>(argv: &[&'a str], files: &'a [String]) -> Vec<&'a str> {
    argv.iter().copied().chain(files.iter().map(String::as_str)).collect()
}

/// Err unless git has every dependency file exactly as it is, so undo cannot lose anything.
fn revertible(host: &dyn Host, p: &Project) -> Result<(), String> {
    let files = there(host, p);
    if !files.iter().any(|f| f.contains("lock")) {
        return Err("it has no lockfile yet: install it once and commit that first".into());
    }
    let known = must(host, &p.path, &on(&["git", "ls-files", "-z", "--"], &files), SHORT).map_err(|_| "it is not in git, so an update could not be undone")?;
    if let Some(f) = files.iter().find(|f| !known.split('\0').any(|k| k == *f)) {
        return Err(format!("its {f} is not in git, so an update could not be undone"));
    }
    let dirty = must(host, &p.path, &on(&["git", "status", "--porcelain", "--"], &files), SHORT)?;
    if files.iter().any(|f| f == "yarn.lock") && !must(host, &p.path, &["git", "ls-files", "--", ".pnp.cjs", ".yarn/cache"], SHORT)?.trim().is_empty() {
        return Err("it keeps its packages in Git, as Yarn can do, and UanOps cannot put those back yet: update it with Yarn itself".into());
    }
    if dirty.trim().is_empty() { Ok(()) } else { Err("its package.json or lockfile has changes that are not committed: commit those first".into()) }
}

/// Cancelling does not reach this: it always runs to the end. Returns what to say about install scripts that were not run.
fn restore(host: &dyn Host, store: &dyn Store, p: &Project, manager: &str, patch: &Patch) -> Result<Option<String>, String> {
    if let Some(l) = &patch.linted {
        lint::put_back(host, p, l)?;
    }
    let (old, new) = in_head(host, p)?;
    must(host, &p.path, &on(&["git", "restore", "--source=HEAD", "--staged", "--worktree", "--"], &old), SHORT)?;
    gone(host, p, &new)?;
    // An install that was refused, or had no network, changed nothing: a second one could only fail as well.
    if stale(host, &p.path, manager).is_ok_and(|s| s.is_empty()) {
        return Ok(None);
    }
    let here = built(host, p, manager)?;
    if manager == "pnpm" {
        // pnpm 11 goes by this note alone when package.json looks the same, and then installs nothing.
        let modules = format!("{}/node_modules", p.path);
        for n in files::ask::<Vec<String>>(host, &Files::Names { path: modules.clone() }).unwrap_or_default() {
            if n.starts_with(".pnpm-workspace-state") {
                files::remove(host, format!("{modules}/{n}"))?;
            }
        }
    }
    let (never, mut notes) = (Cancel::default(), Vec::new());
    install(host, p, manager, false, &never, &mut notes)?;
    notes.clear();
    run_builds(host, store, p, manager, false, &here, Unsaid::Leave(patch.built.as_deref()), &never, &mut notes)?;
    // An install can touch the lockfile again, for instance to normalise it.
    locks_back(host, p)?;
    Ok((!notes.is_empty()).then(|| notes.join("\n")))
}
/// Puts back what an install may have changed by itself.
fn locks_back(host: &dyn Host, p: &Project) -> Result<(), String> {
    let (old, new) = in_head(host, p)?;
    // Only Yarn touches a package.json: with the others, a change in it is a person's.
    let yarn = old.iter().any(|f| f == "yarn.lock");
    let old: Vec<String> = old.into_iter().filter(|f| yarn || !f.ends_with("package.json")).collect();
    must(host, &p.path, &on(&["git", "restore", "--source=HEAD", "--worktree", "--"], &old), SHORT)?;
    gone(host, p, &new)
}
/// The dependency files that the last commit has, and those that came since because of an update, such as the file in which
/// pnpm asks what may be built. A new package.json is not among them: that is somebody's new package.
fn in_head(host: &dyn Host, p: &Project) -> Result<(Vec<String>, Vec<String>), String> {
    let files = there(host, p);
    let known = must(host, &p.path, &on(&["git", "ls-tree", "-z", "--name-only", "HEAD"], &files), SHORT)?;
    let (old, new): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| known.split('\0').any(|k| k == f));
    Ok((old, new.into_iter().filter(|f| FILES.contains(&f.as_str())).collect()))
}
fn gone(host: &dyn Host, p: &Project, new: &[String]) -> Result<(), String> {
    for f in new {
        must(host, &p.path, &["git", "rm", "--cached", "--quiet", "--force", "--ignore-unmatch", "--", f], SHORT)?;
        files::remove_in(host, &p.path, f)?;
    }
    Ok(())
}
fn untouched(host: &dyn Host, p: &Project, patch: &Patch) -> Result<bool, String> {
    Ok(packages::look(host, &p.path)?.0 == patch.fingerprint && patch.linted.as_ref().is_none_or(|l| lint::untouched(host, p, l)))
}

/// The history, when its first entry is an update that is still waiting.
fn latest(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<Vec<Patch>, String> {
    let past = history(host, store, p)?;
    match past.first() {
        Some(l) if l.stage == Stage::Applied => {}
        _ => return Err("there is no update waiting".into()),
    }
    if !untouched(host, p, &past[0])? {
        if past[0].linted.is_some() && packages::look(host, &p.path)?.0 == past[0].fingerprint {
            return Err(format!("{} changed since: check again first", lint::CONFIG));
        }
        return Err("package.json or the lockfile changed since the update: use Git from here".into());
    }
    Ok(past)
}

fn commit_files(host: &dyn Host, p: &Project, patch: &Patch, words: &Wording) -> Result<(), String> {
    on_branch(host, p)?;
    // As they are, also with names that are not plain English letters.
    let (old, new) = in_head(host, p)?;
    let changed = must(host, &p.path, &on(&["git", "diff", "-z", "--name-only", "--relative", "HEAD", "--"], &old), SHORT)?;
    let files: Vec<&str> = changed.split('\0').filter(|f| !f.is_empty()).chain(new.iter().map(String::as_str)).collect();
    if files.is_empty() {
        return Err("the update changed nothing that git keeps".into());
    }
    let (title, body) = words.of(patch);
    let made = patch.linted.as_ref().filter(|l| l.made).map(|_| lint::CONFIG);
    let config = patch.linted.as_ref().map(|_| lint::CONFIG).filter(|c| made.is_some() || must(host, &p.path, &["git", "diff", "--name-only", "HEAD", "--", c], SHORT).is_ok_and(|d| !d.trim().is_empty()));
    let new: Vec<&str> = new.iter().map(String::as_str).chain(made).collect();
    if !new.is_empty() {
        must(host, &p.path, &[&["git", "add", "--"], &new[..]].concat(), SHORT)?;
    }
    let files: Vec<&str> = files.into_iter().chain(config).collect();
    let text: &[&str] = if body.is_empty() { &["git", "commit", "-m", &title, "--"] } else { &["git", "commit", "-m", &title, "-m", &body, "--"] };
    must(host, &p.path, &[text, &files[..]].concat(), Duration::from_secs(300)).map(drop).inspect_err(|_| {
        // Refused, for instance by a hook: the files are not left half added.
        if !new.is_empty() {
            let _ = must(host, &p.path, &[&["git", "rm", "--cached", "--quiet", "--"], &new[..]].concat(), SHORT);
        }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;
    use crate::store::{JsonStore, TempDir};

    /// Stands in for npm: installs `thing` at the version asked for. 9.x does not install, 3.x does not build; lint never passes.
    const NPM: &str = r#"#!/bin/sh
v=$(sed -n 's/.*"thing": "[~^]*\([0-9.]*\)".*/\1/p' package.json | head -1)
case "$1 $2" in
"install "*) case $v in 9*) echo "npm error boom" >&2; exit 1;; esac
  mkdir -p node_modules/thing; echo "{\"version\":\"$v\"}" > node_modules/thing/package.json; echo "lock $v" > package-lock.json;;
"run lint") echo "always bad"; exit 1;;
"run build") case $v in 3*) echo "cannot build with $v"; exit 1;; esac;;
"audit --json") [ $v = 1.0.0 ] && echo '{"vulnerabilities":{"thing":{"name":"thing","severity":"high","isDirect":true,"via":[{"title":"Bad","severity":"high","range":"<1.1.0"}],"range":"<1.1.0","nodes":["node_modules/thing"],"fixAvailable":true}}}' || echo '{"vulnerabilities":{}}';;
*) echo '{}';;
esac
"#;

    struct Rig { tmp: TempDir, host: LocalHost, store: JsonStore, p: Project }
    fn rig() -> Rig {
        let tmp = TempDir::new();
        let (app, bin) = (tmp.0.join("app"), tmp.0.join("bin"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("npm"), NPM).unwrap();
        std::fs::write(app.join("package.json"), "{\n    \"scripts\": { \"lint\": \"eslint\", \"build\": \"next build\", \"test\": \"echo no test specified\" },\n    \"dependencies\": {\n        \"thing\": \"~1.0.0\"\n    }\n}\n").unwrap();
        let port = crate::store::free_port();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let p = serde_json::from_value(serde_json::json!({ "id": "app", "name": "App", "path": app, "port": port, "category": "X", "env": { "PATH": path } })).unwrap();
        let r = Rig { host: LocalHost::at(tmp.0.join("host")), store: JsonStore::new(tmp.0.join("data")), tmp, p };
        r.sh("printf '#!/bin/sh\\necho {}\\n' > ../bin/curl; chmod +x ../bin/*; git init -q -b main; git config user.name T; git config user.email t@example.com; git config commit.gpgsign false; echo node_modules > .gitignore; ../bin/npm install; git add -A; git commit -qm One; echo mine > other.txt");
        r
    }
    impl Rig {
        fn sh(&self, script: &str) -> String {
            let out = std::process::Command::new("sh").args(["-c", &crate::store::script(script)]).current_dir(self.tmp.0.join("app")).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        }
        fn to(&self, v: &str) -> Result<Patch, String> {
            let u = Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some(v.into()), size: Size::Minor, severity: Some(Severity::High), titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] };
            assert!(!suggested(&Update { from: None, ..u.clone() }), "it may be a new major");
            apply(&self.host, &self.store, &self.p, &[u], &Cancel::default(), &|_| {})
        }
    }

    /// With stand-ins for the dev server and for Node.js, which here says what is on the pages.
    #[test]
    fn a_page_that_breaks_with_the_update_is_told() {
        let mut r = rig();
        let bin = r.tmp.0.join("bin");
        let app = r.tmp.0.join("app").display().to_string();
        std::fs::write(bin.join("next"), format!("#!/bin/sh\n[ \"$1\" = dev ] || exit 0\necho changed >> next-env.d.ts\nexec python3 -m http.server {}\n", r.p.port)).unwrap();
        std::fs::write(bin.join("node"), format!(r#"#!/bin/sh
case "$*" in *uanops-says*) exit;; esac # about the registry, not the pages
echo asked >> {app}/../asked
new='"/b is down"'
grep -q '"version":"1' {app}/node_modules/thing/package.json && new=
echo 'PAGES:{{"browser":"B","pages":[{{"path":"/","status":200,"problems":["old 1"]}},{{"path":"/b","status":200,"problems":['"$new"']}}]}}'
"#)).unwrap();
        r.sh("chmod +x ../bin/*");
        r.p.scripts.insert("dev".into(), "next dev".into());
        r.p.checking.off = ["Lint", "Build"].map(String::from).into();
        let patch = r.to("1.2.0").unwrap();
        assert_eq!(patch.checks.iter().map(|c| (c.name.as_str(), c.before, c.after)).collect::<Vec<_>>(), [("Pages", Some(true), Some(true))], "{patch:?}");
        assert!(patch.notes.contains(&"Wrong before the update, on /: old 1".to_string()), "{:?}", patch.notes);
        assert_eq!(r.sh("wc -l < ../asked").trim(), "2");
        assert!(!r.tmp.0.join("app/next-env.d.ts").exists(), "what the dev server wrote is gone");
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();

        let patch = r.to("2.0.0").unwrap();
        assert!(patch.broke());
        assert!(patch.checks[0].output.ends_with("New on the pages:\n/b\n  /b is down"), "{}", patch.checks[0].output);
        assert_eq!(r.sh("wc -l < ../asked").trim(), "5", "before, after, and once more to be sure");
        assert!(r.host.services().unwrap().iter().all(|s| !s.alive) && !r.host.port_open(r.p.port).unwrap(), "the server is stopped");
    }

    #[test]
    fn applies_checks_and_commits_only_the_dependency_files() {
        let r = rig();
        let patch = r.to("1.2.0").unwrap();
        assert!(patch.good(), "{patch:?}");
        assert_eq!(patch.changes[0].now.as_deref(), Some("1.2.0"));
        let seen: Vec<_> = patch.checks.iter().map(|c| (c.name.as_str(), c.before, c.after)).collect();
        assert_eq!(seen, [("Lint", Some(false), Some(false)), ("Build", Some(true), Some(true))]);
        assert!(r.sh("cat package.json").contains("\n        \"thing\": \"~1.2.0\"\n"), "indent or range style lost");
        assert!(r.to("1.3.0").unwrap_err().contains("not committed yet"));
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        assert_eq!(r.sh("git show --name-only --format=%s"), "chore(deps): update 1 package (1 security fix)\n\npackage-lock.json\npackage.json\n");
        assert_eq!(r.store.load_patches("app").unwrap()[0].stage, Stage::Committed);
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).is_err());
    }

    /// Stands in for CVE Lite: finds the override of `old`, and removes it when asked.
    fn with_overrides(r: &Rig) {
        let bin = r.tmp.0.join("host/tools/cve-lite/node_modules/.bin/cve-lite");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, r#"#!/bin/sh
[ "$1" = overrides ] || { echo '{"type":"scan.started","ts":"2026-01-01T00:00:00Z"}' > "$CVE_LITE_AUDIT_LOG"; echo '{"complete":true,"findings":[],"overrideFindings":[]}' > cve-lite-scan-1.json; exit 0; }
fix='{"op":"remove","path":"/overrides/old"}'
case "$*" in *--fix*) sed -i.old '/"overrides"/d' "$2/package.json" && rm "$2/package.json.old"
  echo '{"type":"oa.fix.applied","ts":"2026-01-01T00:00:01Z","ruleId":"OA009","package":"old","patches":['$fix']}' > "$CVE_LITE_AUDIT_LOG"
  echo '{"findings":[],"fixReport":{"appliedPatches":[{"ruleId":"OA009","package":"old","patches":['$fix']}]}}';;
*) grep -q '"overrides"' "$2/package.json" || fix=
  echo '{"findings":[{"ruleId":"OA009","package":{"name":"old"},"fix":{"type":"rfc6902","patch":['$fix']}},{"ruleId":"OA006","package":{"name":"x"},"fix":{"tier":"proposed","patch":[{"op":"relocate"}]}},{"ruleId":"OA011","package":{"name":"y"}}]}';;
esac
"#).unwrap();
        r.sh("chmod +x ../host/tools/cve-lite/node_modules/.bin/cve-lite; sed -i 's/^    \"dependencies\"/    \"overrides\": { \"old\": \">=2\" },\\\n&/; s/~1.0.0/~1.2.0/' package.json; ../bin/npm install; git commit -qam Two");
    }

    #[test]
    fn a_tool_fixes_overrides_and_its_record_is_kept() {
        let r = rig();
        with_overrides(&r);
        let fix = |rule| mend(&r.host, &r.store, &r.p, "cve-lite", rule, &Cancel::default(), &|_| {});
        assert!(fix(Some("; rm")).unwrap_err().contains("written like OA009"));
        let done = fix(None).unwrap();
        assert_eq!(done.changes.iter().map(|c| (c.package.as_str(), c.mended.as_deref())).collect::<Vec<_>>(), [("old", Some("override removed (OA009)"))]);
        assert!(done.good() && done.checks.len() == 2 && !r.sh("cat package.json").contains("overrides"), "{done:?}");
        assert!(fix(None).unwrap_err().contains("not committed yet"));
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();
        assert!(r.sh("git log -1 --format=%B").starts_with("chore(deps): clean up 1 override\n\nOverrides:\n- old: override removed (OA009)\n\nChecks:"));
        let said: Vec<_> = record::history(&r.store, "app").unwrap().into_iter().filter(|e| e.change).map(|e| e.what).collect();
        assert_eq!(said, ["Committed", "Installed and checked", "Override fixed"]);
        assert!(fix(None).unwrap_err().contains("no override CVE Lite can fix"));
    }

    #[test]
    fn an_override_that_is_still_needed_comes_back() {
        let r = rig();
        with_overrides(&r);
        // The package it is about is vulnerable without it.
        std::fs::write(r.tmp.0.join("bad.json"), r#"{"vulnerabilities":{"old":{"name":"old","severity":"high","isDirect":false,"via":[{"title":"Bad","severity":"high","range":"<2"}],"range":"<2","nodes":[],"fixAvailable":false}}}"#).unwrap();
        r.sh(r#"sed -i 's/^"audit --json") /&grep -q overrides package.json || { cat ..\/bad.json; exit 1; }; /' ../bin/npm"#);
        let fix = || mend(&r.host, &r.store, &r.p, "cve-lite", None, &Cancel::default(), &|_| {});
        let why = fix().unwrap_err();
        assert!(why.contains("old would be vulnerable again without this override") && why.contains("put back"), "{why}");
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        crate::settings::change(&r.store, &crate::settings::Change::Tool("cve-lite".into(), false)).unwrap();
        assert!(fix().unwrap_err().contains("off in Settings"));
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
    }

    #[test]
    fn chosen_overrides_are_taken_out_like_an_update() {
        let r = rig();
        r.sh("sed -i 's/^    \"dependencies\"/    \"overrides\": { \"old\": \">=2\", \"fine\": \"3.0.0\" },\\\n&/' package.json; ../bin/npm install; git commit -qam Two");
        let drop = |keys: &[&str]| drop_overrides(&r.host, &r.store, &r.p, &keys.iter().map(|k| k.to_string()).collect::<Vec<_>>(), &Cancel::default(), &|_| {});
        assert!(drop(&[]).is_err());
        let e = drop(&["gone"]).unwrap_err();
        assert!(e.contains("gone is not there any more") && e.contains("Nothing was changed"), "{e}");
        let done = drop(&["fine"]).unwrap();
        assert!(done.good() && done.checks.len() == 2, "{done:?}");
        let pkg: Value = serde_json::from_str(&r.sh("cat package.json")).unwrap();
        assert_eq!(pkg["overrides"], serde_json::json!({ "old": ">=2" }));
        assert!(message(&done).1.contains("- fine: override removed"));
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        // It was still needed after all.
        std::fs::write(r.tmp.0.join("bad.json"), r#"{"vulnerabilities":{"old":{"name":"old","severity":"high","isDirect":false,"via":[{"title":"Bad","severity":"high","range":"<2"}],"range":"<2","nodes":[],"fixAvailable":false}}}"#).unwrap();
        r.sh(r#"sed -i 's/^"audit --json") /&grep -q overrides package.json || { cat ..\/bad.json; exit 1; }; /' ../bin/npm"#);
        let e = drop(&["old", "fine"]).unwrap_err();
        assert!(e.contains("old would be vulnerable again without these overrides") && e.contains("put back"), "{e}");
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
    }

    /// Stands in for npm and node: installs Biome, which finds one error until its rule is a warning.
    fn with_biome(r: &Rig) {
        let bin = r.tmp.0.join("bin/npm");
        let npm = std::fs::read_to_string(&bin).unwrap().replacen("case \"$1 $2\" in", r#"case "$1 $2" in
"view --json") echo '{"2.6.10":"2026-01-01T00:00:00.000Z"}'; exit 0;;
"install "*) d=node_modules/@biomejs/biome; if grep -q '"@biomejs/biome": "2.6.10"' package.json; then mkdir -p $d; echo '{"version":"2.6.10"}' > $d/package.json; echo "with biome" >> node_modules/note; else rm -rf $d; fi;;
esac
case "$1 $2" in
"run lint") grep -q '"noIt": "warn"' biome.json; exit;;"#, 1);
        std::fs::write(&bin, npm).unwrap();
        std::fs::write(r.tmp.0.join("bin/node"), r#"#!/bin/sh
grep -q '"noIt": "warn"' biome.json && l=warning || l=error
echo '{"diagnostics":[{"severity":"'$l'","category":"lint/style/noIt","message":"Not it.","location":{"path":"app/a.ts","start":{"line":3}}}]}'
"#).unwrap();
        r.sh("chmod +x ../bin/node; mkdir app; echo x > app/a.ts; git add app; git commit -qm Code");
    }

    #[test]
    fn sets_up_a_linter_where_there_is_none() {
        let r = rig();
        with_biome(&r);
        assert_eq!(checks(&r.host, &r.p).unwrap().no_lint, Some(NoLint::Missing("eslint".into())));
        let set = |style| lint(&r.host, &r.store, &r.p, style, &Cancel::default(), &|_| {});
        let done = set(None).unwrap();
        let l = done.linted.clone().unwrap();
        assert_eq!((l.told().as_str(), l.script.as_str(), l.made), ("1 error", "biome lint app", true));
        assert_eq!(done.checks[0].after, Some(false));
        assert!(r.sh("cat package.json").contains("\"lint\": \"biome lint app\"") && r.sh("cat biome.json").contains("recommended"));
        assert!(set(None).unwrap_err().contains("not committed yet"));

        // Undo takes the new file away too.
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");

        set(Some("{\n  \"linter\": { \"rules\": { \"style\": { \"noThat\": \"off\" } } }\n}\n")).unwrap();
        let again = |rule| lint_again(&r.host, &r.store, &r.p, rule, &Cancel::default());
        assert!(again(Some(("parse", true))).is_err());
        let done = again(Some(("style/noIt", false))).unwrap();
        assert_eq!((done.linted.as_ref().unwrap().told().as_str(), done.checks[0].after), ("1 warning", Some(true)));
        assert!(r.sh("cat biome.json").contains("\"noThat\": \"off\""), "the settings that were asked for");
        assert_eq!(["package.json", "biome.json", "other.txt"].map(|f| done.owns(f)), [true, true, false]);
        // What someone changes by hand is looked at first, and then belongs to it.
        r.sh("echo >> biome.json");
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap_err().contains("check again first"));
        again(None).unwrap();
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        assert_eq!(r.sh("git show --name-only --format= HEAD | sort"), "biome.json\npackage.json\n", "the lockfile of the stand-in stays the same");
        assert!(r.sh("git log -1 --format=%B").starts_with("chore(lint): set up Biome\n\n- @biomejs/biome to 2.6.10\n- lint script: biome lint app, was eslint\n\nChecks:\n- Lint: 1 warning\n"), "{}", r.sh("git log -1 --format=%B"));
        assert!(set(None).unwrap_err().contains("can run already"));

        // Committed, it can still be looked at, and its rules changed.
        let look = |rule| lint_now(&r.host, &r.store, &r.p, rule, &Cancel::default());
        assert_eq!(look(None).unwrap().unwrap().told(), "1 warning");
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n", "looking changes nothing");
        assert!(look(Some(("parse", true))).is_err());
        look(Some(("style/noIt", true))).unwrap();
        assert_eq!(r.sh("git diff --name-only"), "biome.json\n");
        assert!(r.sh("cat biome.json").contains("\"noIt\": \"off\""));
        r.sh("sed -i 's/biome lint app/eslint ./' package.json");
        assert!(look(None).unwrap().is_none());
    }

    #[test]
    fn a_person_chooses_what_is_checked() {
        let mut r = rig();
        r.sh(r#"sed -i 's/"next build"/"node seed.js \&\& next build", "postinstall": "node hook.js"/' package.json; git commit -qam Two"#);
        let look = |r: &Rig| {
            let c = checks(&r.host, &r.p).unwrap();
            (c.run.iter().map(|(n, a)| format!("{n}: {}", a.join(" "))).collect::<Vec<_>>(), c.left_out)
        };
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(look(&r), (v(&["Lint: npm run lint", "Build: sh -c next build"]), v(&["node hook.js", "node seed.js"])));
        r.p.checking.allowed.insert("node seed.js".into());
        assert_eq!(look(&r), (v(&["Lint: npm run lint", "Build: npm run build"]), v(&["node hook.js"])));
        r.p.checking.allowed = ["node hook.js".to_string()].into();
        r.p.checking.off = ["Lint", "Build"].map(String::from).into();
        assert_eq!(look(&r), (vec![], vec![]), "what is off is not run, so nothing is left out of it");
        let all = checks(&r.host, &r.p).unwrap().found;
        assert_eq!(all.iter().map(|f| (f.name.as_str(), f.off, f.left_out.len())).collect::<Vec<_>>(), [("Lint", true, 0), ("Build", true, 1)]);

        r.p.checking.off = ["Lint".to_string()].into();
        r.p.checking.own = [("Build", "grep -q '\"version\":\"1' node_modules/thing/package.json && echo built"), ("Smoke", "exit 3")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        let all = checks(&r.host, &r.p).unwrap().found;
        assert_eq!(all.iter().map(|f| (f.name.as_str(), f.own, f.usual)).collect::<Vec<_>>(), [("Lint", false, true), ("Build", true, true), ("Smoke", true, false)]);
        let patch = r.to("2.0.0").unwrap();
        let seen: Vec<_> = patch.checks.iter().map(|c| (c.name.as_str(), c.before, c.after)).collect();
        assert_eq!(seen, [("Build", Some(true), Some(false)), ("Smoke", Some(false), Some(false))]);
        assert!(patch.broke());
    }

    #[test]
    fn commits_from_a_list_only_what_was_on_it() {
        let mut r = rig();
        let first = r.to("1.2.0").unwrap();
        let go = |r: &Rig, at, push| commit_listed(&r.host, &r.store, &r.p, at, &Wording::default(), push);
        assert_eq!((first.doubt(), first.caution().unwrap()), (None, "Lint fails, as before".into()));
        undo(&r.host, &r.store, &r.p).unwrap();

        r.p.checking.off = ["Lint".to_string()].into();
        let bad = r.to("3.0.0").unwrap();
        assert_eq!(bad.doubt().unwrap(), "Build fails since the update");
        assert!(go(&r, bad.at_ms, false).unwrap_err().contains("Build fails"));
        undo(&r.host, &r.store, &r.p).unwrap();

        let good = r.to("1.2.0").unwrap();
        // The stand-in for npm keeps no record of what it installed, so a scan is never complete here.
        assert_eq!(good.caution().unwrap(), "Not everything could be scanned");
        let good = Patch { unsure: false, ..good };
        assert_eq!((good.doubt(), good.caution()), (None, None));
        assert_eq!(Patch { checks: vec![], ..good.clone() }.caution().unwrap(), "No checks ran");
        assert_eq!(Patch { still: vec!["thing".into()], ..good.clone() }.doubt().unwrap(), "Still vulnerable: thing");
        assert!(go(&r, good.at_ms - 1, false).unwrap_err().contains("updated again"));
        assert!(go(&r, good.at_ms, true).unwrap_err().contains("no remote"));
        r.sh("git init -q --bare -b main ../far.git; git remote add origin ../far.git; git push -q -u origin main; git clone -q ../far.git ../other; cd ../other; git -c user.name=O -c user.email=o@example.com -c commit.gpgsign=false commit -q --allow-empty -m Theirs; git push -q");
        assert!(go(&r, good.at_ms, true).unwrap_err().contains("1 commit that is not here yet"));
        assert_eq!(r.sh("git log --format=%s"), "One\n", "nothing is committed that cannot be pushed");
        r.sh("git merge -q --ff-only origin/main");
        go(&r, good.at_ms, true).unwrap();
        assert_eq!(r.sh("git -C ../far.git log --format=%s; git status --porcelain"), "chore(deps): update 1 package (1 security fix)\nTheirs\nOne\n?? other.txt\n");
        assert!(go(&r, good.at_ms, true).is_err());
    }

    #[test]
    fn commits_with_a_message_of_ones_own() {
        let r = rig();
        let said = |own: &str, plain| {
            r.to("1.2.0").unwrap();
            commit(&r.host, &r.store, &r.p, &Wording { own: own.into(), plain }).unwrap();
            let said = r.sh("git log -1 --format=%B");
            r.sh("git reset -q --hard HEAD~1");
            said.trim_end().to_string()
        };
        assert!(said("  ", false).starts_with("chore(deps): update 1 package (1 security fix)\n\nSecurity:\n- "));
        assert_eq!(said("", true), "chore(deps): update 1 package (1 security fix)");
        assert!(said(" Fix \"thing\" -- $HOME ", false).starts_with("Fix \"thing\" -- $HOME\n\nSecurity:\n- "));
        assert_eq!(said("--amend", true), "--amend");
    }

    #[test]
    fn tells_how_several_commits_went() {
        let wrong = |n: usize| (0..n).map(|i| (format!("P{i}"), "\nno remote\nmore".to_string())).collect::<Vec<_>>();
        assert_eq!(told_listed(1, &[], false), "Committed 1 project.");
        assert_eq!(told_listed(3, &wrong(1), true), "Committed and pushed 2 of 3 projects.\nP0: no remote");
        assert_eq!(told_listed(9, &wrong(7), true).lines().count(), 7);
    }

    #[test]
    fn a_broken_build_is_seen_and_undone() {
        let r = rig();
        let patch = r.to("3.0.0").unwrap();
        assert!(patch.broke() && !patch.good());
        assert!(patch.checks[1].output.contains("cannot build with 3.0.0"));
        assert!(message(&patch).1.contains("Build: FAILS"));
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain; cat node_modules/thing/package.json"), "?? other.txt\n{\"version\":\"1.0.0\"}\n");
        assert_eq!(r.store.load_patches("app").unwrap()[0].stage, Stage::Undone);
        // No scanner is on, and it is on record all the same.
        let past = record::history(&r.store, "app").unwrap();
        assert_eq!(past.iter().map(|e| (e.what.as_str(), e.bad)).collect::<Vec<_>>(), [("Undone", false), ("Installed and checked", true)]);
        assert!(past[1].package == "thing" && past[1].detail == "1.0.0 to 3.0.0. Failed: Build; failed as before: Lint", "{past:?}");
        // A check that is switched off says so.
        let mut off = r.p.clone();
        off.checking.off.insert("Build".into());
        assert_eq!(not_run(&r.host, &off), ["Build"]);
        r.to("1.2.0").unwrap();
    }

    #[test]
    fn unattended_updates_stay_only_when_nothing_broke() {
        let r = rig();
        let make = |v: &str| {
            let u = Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some(v.into()), size: Size::Minor, severity: None, titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] };
            prepare(&r.host, &r.store, &r.p, &[u], &Cancel::default(), &|_| {})
        };
        let last = || r.store.events()[0].clone();
        packages::scan_saved(&r.host, &r.store, &r.p, true, &Cancel::default()).unwrap();
        ready(&r.host, &r.store, &r.p).unwrap();
        assert!(matches!(make("3.0.0"), Ok(Prepared::PutBack(_, why)) if why == "Build failed with thing, so everything was put back"));
        assert_eq!(crate::notices::kind(&last()), Some(crate::notices::Kind::Update));
        assert_eq!(r.sh("git status --porcelain; cat node_modules/thing/package.json"), "?? other.txt\n{\"version\":\"1.0.0\"}\n");
        assert!(make("9.0.0").is_err());
        ready(&r.host, &r.store, &r.p).unwrap();
        assert!(matches!(make("1.2.0"), Ok(Prepared::Ready(_))));
        assert_eq!((last().text.as_str(), crate::notices::kind(&last())), ("Ready to try: thing", Some(crate::notices::Kind::Ready)));
        assert_eq!(r.sh("git log --format=%s"), "One\n", "it is for the person to commit");
        assert!(ready(&r.host, &r.store, &r.p).unwrap_err().contains("still waits"));
        undo(&r.host, &r.store, &r.p).unwrap();
        assert!(r.store.events().iter().all(|e| e.area != Area::Security), "what an undo brings back is not new");
        let _server = std::net::TcpListener::bind(("127.0.0.1", r.p.port)).unwrap();
        assert_eq!(ready(&r.host, &r.store, &r.p).unwrap_err(), "it is running");
    }

    fn one(v: &str) -> Update {
        Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some(v.into()), size: Size::Minor, severity: None, titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] }
    }
    /// Someone adds a script while an update is at this step.
    fn edited_at(r: &Rig, v: &str, step: &str) -> Result<Patch, String> {
        apply(&r.host, &r.store, &r.p, &[one(v)], &Cancel::default(), &|t| if let Said::Step(s) = t && s == step {
            r.sh("sed -i 's/\"lint\"/\"mine\": \"x\", \"lint\"/' package.json");
        })
    }

    #[test]
    fn what_a_person_edits_meanwhile_is_neither_lost_nor_adopted() {
        let r = rig();
        let e = edited_at(&r, "1.2.0", "Build, before the update").unwrap_err();
        assert!(e.contains("while the checks ran"), "{e}");
        assert_eq!(r.sh("git diff --stat | grep -c package.json; grep -c mine package.json; grep -c 1.0.0 package-lock.json"), "1\n1\n1\n");
        r.sh("git restore package.json");

        // Of an update that is done, only that is known which the install left.
        let done = edited_at(&r, "1.2.0", "Build, after the update").unwrap();
        assert!(done.notes.iter().any(|n| n.contains("while the checks ran")), "{:?}", done.notes);
        assert!(undo(&r.host, &r.store, &r.p).unwrap_err().contains("use Git"));
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap_err().contains("use Git"));
        assert_eq!(r.sh("grep -c mine package.json; git restore package.json package-lock.json; ../bin/npm install"), "1\n");

        // What has to be put back is kept.
        let e = edited_at(&r, "1.2.0", "Installing").unwrap_err();
        assert!(e.contains("was edited") && e.contains("stash"), "{e}");
        assert_eq!(r.sh("git status --porcelain; git stash list | wc -l; git show stash@{0}:package.json | grep -c mine"), "?? other.txt\n1\n1\n");
        assert!(r.to("9.0.0").unwrap_err().contains("Nothing was changed"));
        assert_eq!(r.sh("git stash list | wc -l"), "1\n", "nothing to keep that time");
    }

    #[test]
    fn work_done_after_an_interruption_is_kept() {
        let r = rig();
        r.to("1.2.0").unwrap();
        let cut = || {
            let mut past = r.store.load_patches("app").unwrap();
            past[0].stage = Stage::Begun;
            r.store.save_patches("app", &past).unwrap();
        };
        cut();
        r.sh("sed -i 's/\"lint\"/\"mine\": \"x\", \"lint\"/' package.json; git add package.json; sed -i s/mine/later/ package.json");
        assert!(undo(&r.host, &r.store, &r.p).unwrap().unwrap().contains("stash"));
        assert_eq!(r.sh("git status --porcelain; git show stash@{0}:package.json | grep -c later; git show stash@{0}^2:package.json | grep -c mine"), "?? other.txt\n1\n1\n");
        r.to("1.2.0").unwrap();
        cut();
        assert_eq!(undo(&r.host, &r.store, &r.p).unwrap(), None, "as the update left it");
        // Put back by hand, with the packages.
        r.to("1.2.0").unwrap();
        cut();
        r.sh(r#"git restore package.json; echo '{"packages":{"node_modules/thing":{"version":"1.0.0"}}}' > package-lock.json; git commit -qm Lock package-lock.json"#);
        assert_eq!(history(&r.host, &r.store, &r.p).unwrap()[0].stage, Stage::Interrupted, "the packages are still the new ones");
        r.sh("cp package-lock.json node_modules/.package-lock.json");
        assert_eq!(history(&r.host, &r.store, &r.p).unwrap()[0].stage, Stage::Replaced);
    }

    #[test]
    fn a_file_the_install_makes_goes_and_stays_with_the_update() {
        let r = rig();
        r.sh("sed -i 's/^\"install \"\\*) case/\"install \"*) [ $v = 1.0.0 ] || echo \"allowBuilds:\" > pnpm-workspace.yaml; case/' ../bin/npm; grep -q allowBuilds ../bin/npm");
        assert!(r.to("9.0.0").unwrap_err().contains("Nothing was changed"));
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        r.to("1.2.0").unwrap();
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        r.to("1.2.0").unwrap();
        // Not on a branch, as during a rebase, and not when a hook says no.
        r.sh("git switch -q --detach");
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap_err().contains("no branch"));
        r.sh("git switch -q main; printf '#!/bin/sh\\nexit 1\\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit");
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).is_err());
        assert!(r.sh("git status --porcelain").contains("?? pnpm-workspace.yaml"));
        r.sh("rm .git/hooks/pre-commit");
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();
        assert_eq!(r.sh("git show --name-only --format= HEAD"), "package-lock.json\npackage.json\npnpm-workspace.yaml\n");
    }

    #[test]
    fn a_first_install_that_touches_the_lockfile_is_no_obstacle() {
        let r = rig();
        r.sh("sed -i 's/^\"install \"\\*) case/\"install \"*) [ -d node_modules ] || new=1; case/; s/> package-lock.json;;/> package-lock.json; [ -z \"$new\" ] || echo >> package-lock.json;;/' ../bin/npm; grep -q 'new=1' ../bin/npm; grep -q 'z \"$new' ../bin/npm; rm -r node_modules");
        r.to("1.2.0").unwrap();
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
    }

    #[test]
    fn overrides_leave_later_versions_alone() {
        let change = |to: &str| Change { package: "thing".into(), from: None, to: Some(to.into()), forced: true, severity: None, fixes: BTreeSet::new(), now: None, mended: None };
        let all = |v: &[&str]| v.iter().map(|v| ("thing".to_string(), v.to_string())).collect::<Vec<_>>();
        let two = all(&["1.0.0", "3.0.0"]);
        assert!(apart(vec![change("1.1.0")], &all(&["1.0.0", "1.2.0"]), "pnpm").1.is_empty());
        assert_eq!(apart(vec![change("1.1.0")], &two, "pnpm").1.len(), 1);
        let (fine, _, left) = apart(vec![change("1.1.0")], &two, "yarn");
        assert!(fine.is_empty() && left[0].contains("3.0.0"));

        let said = |after: &[&str]| { let mut n = Vec::new(); reached(&[change("1.1.0")], &two, &all(after), &mut n).map(|w| (w.len(), n.len())) };
        assert_eq!(said(&["1.1.0", "3.0.0"]), Ok((0, 0)));
        assert_eq!(said(&["1.0.0", "3.0.0"]), Ok((1, 1)), "nothing happened");
        assert!(said(&["1.1.0"]).unwrap_err().contains("3.0.0 is not there"));

        let r = rig();
        let scoped = BTreeSet::from(["thing".to_string()]);
        r.sh(r#"echo '{ "overrides": { "thing@<1.0.9": "^1.0.9", "thing@<3.1.0": "^3.1.0" } }' > package.json"#);
        write(&r.host, &r.p, "npm", &[change("1.1.0")], &[], &scoped, false).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&r.sh("cat package.json")).unwrap(), serde_json::json!({ "overrides": { "thing@<1.1.0": "^1.1.0", "thing@<3.1.0": "^3.1.0" } }));
        // pnpm 11 reads them from its own file only.
        r.sh("printf '#!/bin/sh\\necho 11.9.0\\n' > ../bin/pnpm; chmod +x ../bin/pnpm; echo '{}' > package.json");
        write(&r.host, &r.p, "pnpm", &[change("1.0.9")], &[], &scoped, false).unwrap();
        write(&r.host, &r.p, "pnpm", &[change("1.1.0")], &[], &scoped, false).unwrap();
        assert_eq!(r.sh("cat package.json pnpm-workspace.yaml"), "{}\noverrides:\n  'thing@<1.1.0': '^1.1.0'\n");

        assert_eq!(allowed_builds("a: 1\nallowBuilds:\n  # why\n  esbuild: true\n  '@a/b@1.0.0 || 2.0.0': true # yes\n  core-js: false\n  x: set this to true or false\nb: true\n"), ["esbuild", "@a/b"]);
    }

    #[test]
    fn npm_is_asked_again_when_versions_do_not_officially_fit() {
        let r = rig();
        r.sh("printf '#!/bin/sh\\necho \"$NODE_ENV $*\" >> ../calls; case \"$*\" in *legacy*) ;; *) echo ERESOLVE; exit 1;; esac\\n' > ../bin/npm");
        let mut p = r.p.clone();
        p.env.insert("NODE_ENV".into(), "production".into());
        let mut notes = Vec::new();
        let mut update = |r: &Rig| npm_update(&r.host, &p, vec!["thing".into()], None, &Cancel::default(), &mut notes);
        update(&r).unwrap();
        assert_eq!(r.sh("cat ../calls"), "development update --no-audit --no-fund --ignore-scripts thing\ndevelopment update --no-audit --no-fund --ignore-scripts thing --legacy-peer-deps\n");
        // The update says so, and once is enough.
        update(&r).unwrap();
        assert!(matches!(&notes[..], [n] if n.contains("--legacy-peer-deps")), "{notes:?}");
        // One that fits from the start says nothing, and neither does one that fails anyway.
        for (npm, works) in [("exit 0", true), ("echo ERESOLVE; exit 1", false)] {
            r.sh(&format!("printf '#!/bin/sh\\n{npm}\\n' > ../bin/npm"));
            let mut none = Vec::new();
            assert_eq!(npm_update(&r.host, &p, vec!["thing".into()], None, &Cancel::default(), &mut none).is_ok(), works);
            assert!(none.is_empty(), "{none:?}");
        }
    }

    #[test]
    fn a_failed_install_changes_nothing() {
        let r = rig();
        let e = r.to("9.0.0").unwrap_err();
        assert!(e.contains("boom") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
        assert!(r.store.load_patches("app").unwrap().is_empty());
    }

    #[test]
    fn refuses_what_it_could_not_undo_or_would_disturb() {
        let r = rig();
        let busy = std::net::TcpListener::bind(("127.0.0.1", r.p.port)).unwrap();
        assert!(r.to("1.2.0").unwrap_err().contains("stop it first"));
        crate::store::let_go(busy);
        r.sh("echo >> package.json");
        let e = r.to("1.2.0").unwrap_err();
        assert!(e.contains("not committed"), "{e}");
        r.sh("git checkout -q package.json; git rm -q --cached package-lock.json; git commit -qm Two");
        assert!(r.to("1.2.0").unwrap_err().contains("not in git"));
    }

    #[test]
    fn what_was_edited_afterwards_is_left_alone() {
        let r = rig();
        r.to("1.2.0").unwrap();
        r.sh("echo >> package.json");
        assert!(undo(&r.host, &r.store, &r.p).unwrap_err().contains("changed since"));
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).is_err());
        r.sh("git commit -qam Mine");
        assert_eq!(history(&r.host, &r.store, &r.p).unwrap()[0].stage, Stage::Replaced);
        r.to("1.3.0").unwrap();
        r.sh("git commit -qam Mine");
        assert_eq!(history(&r.host, &r.store, &r.p).unwrap()[0].stage, Stage::Committed);
    }

    #[test]
    fn a_pull_request_gets_its_own_branch() {
        let r = rig();
        r.sh("git init -q --bare ../remote.git; git remote add origin ../remote.git; printf '#!/bin/sh\\n[ $1 = pr ] && echo \"$@\" > ../asked && echo https://example.com/pr/1; true\\n' > ../bin/gh; chmod +x ../bin/gh");
        r.to("1.2.0").unwrap();
        // The real `gh` must never be reached from a test.
        struct Fake<'a>(&'a LocalHost, String);
        impl Host for Fake<'_> {
            fn run(&self, run: &Run, c: &Cancel) -> Result<Output, String> { self.0.run(&run.clone().env("PATH", &self.1), c) }
            fn read_file(&self, p: &str) -> Result<String, String> { self.0.read_file(p) }
            fn is_dir(&self, p: &str) -> Result<bool, String> { self.0.is_dir(p) }
            fn files(&self, w: &Files) -> Result<Value, String> { self.0.files(w) }
            fn port_open(&self, p: u16) -> Result<bool, String> { self.0.port_open(p) }
            fn start(&self, s: &crate::host::Service) -> Result<crate::host::ServiceState, String> { self.0.start(s) }
            fn stop(&self, id: &str, g: Duration) -> Result<crate::host::Stopped, String> { self.0.stop(id, g) }
            fn services(&self) -> Result<Vec<crate::host::ServiceState>, String> { self.0.services() }
            fn log(&self, id: &str, max: u64) -> Result<String, String> { self.0.log(id, max) }
        }
        let host = Fake(&r.host, r.p.env["PATH"].clone());
        assert_eq!(pull_request(&host, &r.store, &r.p, &Wording::default()).unwrap(), "https://example.com/pr/1");
        assert!(r.sh("git branch --show-current").starts_with("uanops/patch-"));
        assert!(r.sh("git -C ../remote.git branch").contains("uanops/patch-"));
        let asked = r.sh("cat ../asked");
        assert!(asked.contains("--base main") && !asked.contains("--draft"), "{asked}");
        assert_eq!(r.sh("git log --format=%s main"), "One\n");

        // One that is refused leaves the project on its own branch, also when UanOps would not make a name like that.
        r.sh("git switch -q -c 'fix#12' main; ../bin/npm install; printf '#!/bin/sh\\nexit 1\\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit");
        r.to("1.2.0").unwrap();
        assert!(pull_request(&host, &r.store, &r.p, &Wording::default()).is_err());
        assert_eq!(r.sh("git branch --show-current; git branch | grep -c patch-"), "fix#12\n1\n");
    }

    #[test]
    fn a_check_that_failed_before_is_told_from_one_that_broke() {
        let mut r = rig();
        r.p.checking.off = ["Tests".to_string()].into();
        let u = |v: &str| Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some(v.into()), size: Size::Major, severity: None, titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] };
        let said = std::cell::RefCell::new(Vec::new());
        apply(&r.host, &r.store, &r.p, &[u("3.0.0")], &Cancel::default(), &|t| if let Said::Result(t) = t { said.borrow_mut().push(t.to_string()) }).unwrap();
        assert_eq!(said.into_inner(), [FAILED_ALREADY, "Passes", FAILS_STILL, "Fails"]);

        let check = |output: &str, after| Check { name: "Lint".into(), before: Some(false), after: Some(after), output: output.into() }.hint().is_some();
        assert!(check("> app@1.0.0 lint\n> next lint\nInvalid project directory provided, no such directory: /x/lint", false));
        assert!(check("> next lint --fix\nerror: unknown option '--fix'", false));
        assert!(!check("> next lint\n./page.tsx\n3:1 Error: no-unused-vars", false), "an older Next.js that does lint");
        assert!(!check("> eslint --nope\nerror: unknown option '--nope'", false));

        let late = |v: &str, needs: &str, hours: u64| Patch { skipped: vec![Skipped { package: "thing".into(), needs: needs.into(), version: v.into(), until_ms: now_ms() + hours * 3_600_000, took: None }], ..stored(&r.store, "app").unwrap()[0].clone() };
        let scan = |manager: &str| packages::Scan { manager: manager.into(), ..Default::default() };
        let is = |past: &[Patch], p: &Project, manager: &str| too_new(past, &scan(manager), p, &u("3.0.0")).is_some();
        let mut gated = r.p.clone();
        gated.gates.insert("safe-chain".into());
        assert!(is(&[late("2.0.0", "thing", 0), late("3.0.0", "thing", 5)], &gated, "npm"));
        assert!(is(&[late("7.0.0", "other", 5)], &gated, "npm"), "it needs another that is too new");
        assert!(!is(&[late("2.0.0", "thing", 5)], &gated, "npm"), "another version");
        assert!(!is(&[late("3.0.0", "thing", 0)], &gated, "npm"), "old enough by now");
        assert!(!is(&[late("3.0.0", "thing", 5)], &r.p, "npm"), "nothing refuses it any more");
        assert!(is(&[late("3.0.0", "thing", 5)], &r.p, "yarn"));
        // What the scan found counts before what was tried once.
        let mut seen = scan("npm");
        seen.late = late("3.0.0", "thing", 5).skipped;
        assert!(too_new(&[], &seen, &gated, &u("3.0.0")).is_some() && too_new(&[], &seen, &r.p, &u("3.0.0")).is_none());
        seen.late[0].took = Some("2.9.0".into());
        assert!(too_new(&[late("3.0.0", "thing", 5)], &seen, &gated, &u("3.0.0")).is_none(), "it can be made");
        assert!(meanwhile(&seen, &gated, &u("3.0.0")).is_some() && meanwhile(&seen, &r.p, &u("3.0.0")).is_none());
    }

    #[test]
    fn an_interrupted_update_is_noticed_and_put_back() {
        let r = rig();
        let u = Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some("1.2.0".into()), size: Size::Minor, severity: None, titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] };
        let seen = std::cell::Cell::new(0);
        apply(&r.host, &r.store, &r.p, &[u], &Cancel::default(), &|t| if let Said::Step("Build, after the update") = t {
            assert_eq!(stored(&r.store, "app").unwrap()[0].stage, Stage::Begun, "still being worked on");
            assert!(r.to("1.3.0").unwrap_err().contains("another UanOps"));
            seen.set(seen.get() + 1);
        }).unwrap();
        assert_eq!(seen.get(), 1);
        // As if UanOps had been closed at that point.
        let mut past = r.store.load_patches("app").unwrap();
        past[0].stage = Stage::Begun;
        r.store.save_patches("app", &past).unwrap();
        assert_eq!(history(&r.host, &r.store, &r.p).unwrap()[0].stage, Stage::Interrupted);
        assert!(r.to("1.3.0").unwrap_err().contains("interrupted"));
        assert!(commit(&r.host, &r.store, &r.p, &Wording::default()).is_err());
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(r.sh("git status --porcelain; cat node_modules/thing/package.json"), "?? other.txt\n{\"version\":\"1.0.0\"}\n");
        assert_eq!(r.store.load_patches("app").unwrap()[0].stage, Stage::Undone);
        r.to("1.2.0").unwrap();
    }

    #[test]
    fn a_branch_is_named_after_the_time() {
        assert_eq!([stamp(0), stamp(1_709_210_096), stamp(1_798_761_599)], ["19700101-000000", "20240229-123456", "20261231-235959"]);
    }

    #[test]
    fn runs_only_steps_it_knows() {
        let look = |scripts: Value| {
            let all = [Member { dir: String::new(), pkg: serde_json::json!({ "scripts": scripts }), text: String::new() }];
            Scripts { all: &all, turbo: None, seen: BTreeMap::new(), allowed: &["node ok.js".to_string()].into() }.steps(0, "build")
        };
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(look(serde_json::json!({ "build": "tsx scripts/sync.ts && next build" })), (v(&["next build"]), v(&["tsx scripts/sync.ts"])));
        assert_eq!(look(serde_json::json!({ "prebuild": "node seed.js", "build": "NODE_ENV=production next build" })), (v(&["NODE_ENV=production next build"]), v(&["node seed.js"])));
        assert_eq!(look(serde_json::json!({ "build": "npm run agents && tsc", "agents": "tsc -p a" })), (v(&["npm run agents", "tsc"]), v(&[])));
        assert_eq!(look(serde_json::json!({ "build": "pnpm sync || true", "sync": "tsx s.ts" })), (v(&[]), v(&["pnpm sync || true"])));
        assert_eq!(look(serde_json::json!({ "build": "next build `x`" })).0, v(&[]));
        assert_eq!(look(serde_json::json!({ "build": "npm run build" })).1, v(&[]), "a script that calls itself must not hang this");
        assert_eq!(look(serde_json::json!({ "build": "npm run a && npm run a", "a": "node seed.js" })).0, v(&[]), "strange the second time too");
        assert_eq!(look(serde_json::json!({ "build": "node ok.js && next build" })), (v(&["node ok.js", "next build"]), v(&[])));
        assert_eq!(look(serde_json::json!({ "build": "node ok.js --force && next build" })).1, v(&["node ok.js --force"]), "only exactly what was allowed");
        for script in ["cd web && vite build && cd ..", "export CI=1; next build"] {
            assert_eq!(look(serde_json::json!({ "build": script })), (v(&[]), v(&[script])), "the rest means something else without it");
        }
    }

    #[test]
    fn looks_into_the_scripts_of_every_package() {
        let all = |root: &str, web: Value| [Member { dir: String::new(), pkg: serde_json::json!({ "scripts": { "build": root } }), text: String::new() },
            Member { dir: "apps/web".into(), pkg: serde_json::json!({ "name": "web", "scripts": web }), text: String::new() },
            Member { dir: "packages/ui".into(), pkg: serde_json::json!({ "scripts": { "build": "tsup", "lint": "eslint" } }), text: String::new() }];
        let tasks = |t: &[(&str, &[&str])]| Some(t.iter().map(|(a, b)| (a.to_string(), b.iter().map(|x| x.to_string()).collect())).collect::<BTreeMap<String, Vec<String>>>());
        let look = |root: &str, web: Value| Scripts { all: &all(root, web), turbo: tasks(&[("build", &["build", "codegen"]), ("lint", &[])]), seen: BTreeMap::new(), allowed: &["tsx ok.ts (in apps/web)".to_string()].into() }.steps(0, "build");
        let calls = ["npm run build --workspaces --if-present", "npm run build -ws", "npm run build -w apps/web", "pnpm -r build", "pnpm --filter web run build", "pnpm --filter=./apps/* build", "yarn workspaces run build",
            "yarn workspace web build", "yarn workspaces foreach -Apt run build", "bun run --filter '*' build", "npx turbo run build", "turbo build lint --filter=web", "lerna run build"];
        for call in calls {
            assert_eq!(look(call, serde_json::json!({ "build": "next build" })), (vec![call.to_string()], vec![]), "{call}");
            let (known, strange) = look(call, serde_json::json!({ "prebuild": "tsx sync.ts", "build": "next build" }));
            assert_eq!((known.len(), strange), (0, vec!["tsx sync.ts (in apps/web)".to_string()]), "{call}");
        }
        assert_eq!(look("pnpm -r build", serde_json::json!({ "build": "tsx ok.ts && next build" })).1, Vec::<String>::new());
        assert_eq!(look("tsx ok.ts && pnpm -r build", serde_json::json!({ "build": "next build" })).1, ["tsx ok.ts"], "allowed in the other package only");
        // A task can bring others along.
        assert_eq!(look("turbo build", serde_json::json!({ "build": "next build", "codegen": "node gen.js" })).1, ["node gen.js (in apps/web)"]);
        for odd in ["pnpm -r exec rm -rf build", "turbo gen", "nx run-many -t build", "pnpm -r deploy", "npm run build --workspaces | tee build.log && node x.js"] {
            assert_eq!(look(odd, serde_json::json!({ "build": "next build" })), (vec![], vec![odd.to_string()]), "{odd}");
        }
        let blind = Scripts { all: &all("turbo build", serde_json::json!({ "build": "next build" })), turbo: None, seen: BTreeMap::new(), allowed: &BTreeSet::new() }.steps(0, "build");
        assert_eq!(blind.1, ["turbo build"], "its settings could not be read");
    }

    #[test]
    fn nothing_goes_to_an_older_version() {
        let ask = |dir: &str, name: &str, range: &str, got: &str| Ask { dir: dir.into(), name: name.into(), range: range.into(), catalog: None, dev: false, optional: false, got: Some(got.into()) };
        let change = |to: &str, forced, severity| Change { package: "qs".into(), from: None, to: Some(to.into()), forced, severity, fixes: BTreeSet::new(), now: None, mended: None };
        let told = |c: Change, asks: &[Ask]| {
            let (keep, edits, left) = plan(vec![c], asks, &[]);
            (keep.first().and_then(|c| c.to.clone()).unwrap_or_default(), edits.iter().map(|e| format!("{}={}", e.dir, e.to)).collect::<Vec<_>>().join(" "), left.len())
        };
        let high = Some(Severity::High);
        let two = [ask("a", "qs", "6.7.0", "6.7.0"), ask("b", "qs", "^6.14.0", "6.17.2")];
        assert_eq!(told(change("6.16.1", false, high), &two[..1]), ("6.16.1".into(), "a=6.16.1".into(), 0));
        // b is ahead, but what it asks for still allows the bad one.
        assert_eq!(told(change("6.16.1", false, high), &two), ("6.16.1".into(), "a=6.16.1 b=6.17.2".into(), 0));
        assert_eq!(told(change("6.16.1", false, None), &two), ("6.16.1".into(), "a=6.16.1".into(), 0));
        // Every copy goes to the newest one that is there, or none does.
        assert_eq!(told(change("6.16.1", true, high), &two[1..]), ("6.17.2".into(), "b=6.17.2".into(), 0));
        assert_eq!(told(change("5.2.1", true, high), &two[1..]), (String::new(), String::new(), 1));
        assert_eq!(told(change("5.2.1", false, high), &[ask("a", "qs", "^5.0.0", "5.0.0"), two[1].clone()]), ("5.2.1".into(), "a=5.2.1".into(), 0));
        // The same goes for copies nobody asks for by name, but not across major versions.
        let copies = ["6.7.0", "6.16.3", "7.0.0"].map(|v| ("qs".to_string(), v.to_string()));
        assert_eq!(plan(vec![change("6.16.1", true, high)], &[], &copies).0[0].to.as_deref(), Some("6.16.3"));
        assert_eq!(plan(vec![change("6.16.1", false, high)], &two[..1], &copies).0[0].to.as_deref(), Some("6.16.1"));
        // One line in a catalog is changed once, for all that use it.
        let shared = |dir: &str, got: &str| Ask { catalog: Some(String::new()), ..ask(dir, "qs", "^6.7.0", got) };
        assert_eq!(told(change("6.16.1", false, high), &[shared("a", "6.7.0"), shared("b", "6.17.2"), two[0].clone()]), ("6.16.1".into(), "a=6.17.2 a=6.16.1".into(), 0));
    }

    #[test]
    fn every_package_of_a_workspace_is_updated_undone_and_committed() {
        let r = rig();
        // Installs for each package what it asks for.
        const EACH: &str = r#"#!/bin/sh
case "$1 $2" in
"install "*) echo "{\"packages\":{" > package-lock.json; for d in . apps/a apps/b apps/café; do v=$(sed -n 's/.*"thing": "[~^]*\([0-9.]*\)".*/\1/p' $d/package.json); [ -n "$v" ] || continue
    mkdir -p $d/node_modules/thing; echo "{\"version\":\"$v\"}" > $d/node_modules/thing/package.json; echo "\"$([ $d = . ] || echo $d/)node_modules/thing\":{\"version\":\"$v\"}," >> package-lock.json; done; echo '"":{}}}' >> package-lock.json;;
*) echo '{}';;
esac
"#;
        std::fs::write(r.tmp.0.join("bin/npm"), EACH).unwrap();
        r.sh(r#"mkdir -p apps/a apps/b "apps/café"; echo '{ "name": "c" }' > "apps/café/package.json"; echo '{ "workspaces": ["apps/*"], "dependencies": { "thing": "2.0.0" } }' > package.json
            printf '{\n\t"name": "a",\n\t"dependencies": {\n\t\t"thing": "^1.0.0"\n\t}\n}' > apps/a/package.json; echo '{ "name": "b", "devDependencies": { "thing": "~1.5.0" } }' > apps/b/package.json
            ../bin/npm install; git add -A . ':!other.txt'; git commit -qm Two"#);
        assert_eq!(there(&r.host, &r.p), ["package.json", "apps/a/package.json", "apps/b/package.json", "apps/café/package.json", "package-lock.json"]);
        let before = r.sh("cat package.json apps/*/package.json");
        r.sh("echo ' ' >> apps/b/package.json");
        assert!(r.to("1.2.0").unwrap_err().contains("not committed"), "also in a package");
        r.sh("git restore apps/b");

        let patch = r.to("1.2.0").unwrap();
        assert_eq!(patch.changes[0].now.as_deref(), Some("1.2.0"));
        assert_eq!(r.sh("cat apps/a/package.json"), "{\n\t\"name\": \"a\",\n\t\"dependencies\": {\n\t\t\"thing\": \"^1.2.0\"\n\t}\n}", "with its own indent");
        assert_eq!(r.sh("git diff --name-only"), "apps/a/package.json\npackage-lock.json\n", "the others are ahead");
        undo(&r.host, &r.store, &r.p).unwrap();
        assert_eq!((r.sh("cat package.json apps/*/package.json"), r.sh("grep -c 1.0.0 apps/a/node_modules/thing/package.json")), (before, "1\n".into()));

        r.sh(r#"echo '{ "name": "c", "dependencies": { "thing": "^1.0.0" } }' > apps/café/package.json; ../bin/npm install; git commit -qam Three"#);
        r.to("3.0.0").unwrap();
        commit(&r.host, &r.store, &r.p, &Wording::default()).unwrap();
        assert_eq!(r.sh("git -c core.quotePath=false show --name-only --format= HEAD"), "apps/a/package.json\napps/b/package.json\napps/café/package.json\npackage-lock.json\npackage.json\n");
        assert_eq!(r.sh("git status --porcelain"), "?? other.txt\n");
    }

    #[test]
    fn leaves_out_what_may_reach_further_and_shows_the_rest() {
        let r = rig();
        r.sh(r#"sed -i 's/"next build"/"tsx sync.ts \&\& next build", "postinstall": "tsx db.ts || true"/' package.json
            for t in tsx next; do printf '#!/bin/sh\necho "$0 $@" | sed s,.*/,, >> ran.txt; echo out of %s\n' $t > ../bin/$t; chmod +x ../bin/$t; done
            echo ran.txt >> .gitignore; git add package.json .gitignore; git commit -qm Two"#);
        let patch = r.to("1.2.0").unwrap();
        assert_eq!(r.sh("cat ran.txt"), "next build\nnext build\n");
        assert!(patch.good() && patch.notes[0].ends_with("tsx db.ts || true, tsx sync.ts"), "{patch:?}");
        let log = r.host.log(&log_id("app"), 9999).unwrap();
        assert!(log.starts_with("$ update thing\n") && log.contains("\n$ next build\nout of next\n") && log.contains("--ignore-scripts"), "{log}");
    }

    /// Like pnpm 10: an override that is a range does not move what the lockfile has, an exact one does.
    const PNPM: &str = r#"#!/bin/sh
case "$1" in
install) v=$(sed -n 's/.*"deep": "\([0-9.]*\)".*/\1/p' package.json); [ -n "$v" ] && echo "deep $v" > pnpm-lock.yaml; mkdir -p node_modules;;
*) echo '{}';;
esac
"#;

    #[test]
    fn a_raised_override_reaches_the_lockfile_and_keeps_its_limit() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/pnpm"), PNPM).unwrap();
        r.sh(r#"chmod +x ../bin/pnpm; git rm -qf package-lock.json; echo 'deep 7.1.1' > pnpm-lock.yaml
            echo '{ "pnpm": { "overrides": { "deep": ">=7.1.1 <8", "zod": ">=4 <5" } } }' > package.json; git add -A; git commit -qm Two"#);
        let u = Update { project: "app".into(), package: "deep".into(), from: Some("7.1.1".into()), to: Some("7.1.2".into()), size: Size::Patch, severity: Some(Severity::High), titles: vec![], fix: Some(Fix::Override { to: Some("7.1.2".into()) }), fixes: vec![Fix::Override { to: Some("7.1.2".into()) }], held: false, members: vec![], holders: vec![] };
        apply(&r.host, &r.store, &r.p, &[u], &Cancel::default(), &|_| {}).unwrap();
        assert_eq!(r.sh("cat pnpm-lock.yaml"), "deep 7.1.2\n");
        let pkg: Value = serde_json::from_str(&r.sh("cat package.json")).unwrap();
        assert_eq!(pkg["pnpm"]["overrides"], serde_json::json!({ "deep": ">=7.1.2 <8", "zod": ">=4 <5" }));
        assert_eq!((floor(None, "2.0.0"), floor(Some(">=7 <8"), "8.0.1"), floor(Some("^1"), "1.2.0")), (">=2.0.0".into(), ">=8.0.1".into(), ">=1.2.0".into()));
    }

    #[test]
    fn an_update_says_that_only_a_later_step_of_npm_was_lenient() {
        let r = rig();
        // Installing works at once. `npm update`, which an override needs, does not.
        let npm = NPM.replacen("case \"$1 $2\" in\n", "case \"$*\" in \"update \"*legacy*) echo lenient >> ../calls; exit;; \"update \"*) echo ERESOLVE; exit 1;; esac\ncase \"$1 $2\" in\n", 1);
        assert_ne!(npm, NPM);
        std::fs::write(r.tmp.0.join("bin/npm"), npm).unwrap();
        let u = Update { project: "app".into(), package: "deep".into(), from: Some("7.1.1".into()), to: Some("7.1.2".into()), size: Size::Patch, severity: Some(Severity::High), titles: vec![], fix: Some(Fix::Override { to: Some("7.1.2".into()) }), fixes: vec![Fix::Override { to: Some("7.1.2".into()) }], held: false, members: vec![], holders: vec![] };
        let done = apply(&r.host, &r.store, &r.p, &[u], &Cancel::default(), &|_| {}).unwrap();
        assert_eq!(r.sh("cat ../calls"), "lenient\n");
        assert_eq!(done.notes.iter().filter(|n| n.contains("--legacy-peer-deps")).count(), 1, "{:?}", done.notes);
        assert_eq!(stored(&r.store, "app").unwrap()[0].notes, done.notes);
    }

    #[test]
    fn overrides_go_where_they_already_are() {
        let mut pkg = serde_json::json!({ "name": "x" });
        force(&mut pkg, None, "pnpm", "tar", ">=7.5.1").unwrap();
        force(&mut pkg, None, "npm", "tar", ">=7.5.1").unwrap();
        assert_eq!(pkg, serde_json::json!({ "name": "x", "pnpm": { "overrides": { "tar": ">=7.5.1" } }, "overrides": { "tar": ">=7.5.1" } }));
        let yaml = "packages:\n  - .\noverrides:\n  # why\n  tar: '>=6'\nother: 1\n";
        assert_eq!(yaml_set(yaml, "tar", ">=7"), "packages:\n  - .\noverrides:\n  # why\n  'tar': '>=7'\nother: 1\n");
        assert_eq!(yaml_set(yaml, "@a/b", ">=1"), "packages:\n  - .\noverrides:\n  '@a/b': '>=1'\n  # why\n  tar: '>=6'\nother: 1\n");
        assert_eq!((range("1.0.0", "2.0.0").unwrap(), range("^1", "2.0.0").unwrap()), ("2.0.0".into(), "^2.0.0".into()));
        assert!(range("workspace:*", "2.0.0").is_err());
    }

    #[test]
    fn writes_what_yarn_and_bun_understand() {
        let r = rig();
        let put = |f: &str, t: &str| std::fs::write(r.tmp.0.join("app").join(f), t).unwrap();
        let get = |f: &str| std::fs::read_to_string(r.tmp.0.join("app").join(f)).unwrap();
        let change = |package: &str, to: &str, forced| Change { package: package.into(), to: Some(to.into()), forced, ..serde_json::from_value(serde_json::json!({ "package": "", "from": null, "to": null, "forced": false, "severity": null, "fixes": [], "now": null })).unwrap() };
        let all = [change("thing", "1.0.4", true), change("deep", "7.5.1", true)];
        let edits = |c: &[Change]| c.iter().map(|c| Edit { package: c.package.clone(), dir: String::new(), catalog: None, to: c.to.clone().unwrap() }).collect::<Vec<_>>();
        let old = r#"{ "dependencies": { "thing": "^1.0.0" }, "resolutions": { "**/deep": "7.0.0" } }"#;
        put("yarn.lock", "thing@1.0.4:\n  version \"1.0.4\"\n\ndeep@7.5.1:\n  version \"7.5.1\"\n");
        put("package.json", old);
        let read = || serde_json::from_str::<Value>(&get("package.json")).unwrap();
        write(&r.host, &r.p, "yarn", &all, &edits(&all[..1]), &BTreeSet::new(), true).unwrap();
        assert_eq!(read(), serde_json::json!({ "dependencies": { "thing": "1.0.4" }, "resolutions": { "**/deep": "7.5.1", "thing": "1.0.4" } }));
        assert!(!get("yarn.lock").contains('^'));
        put("package.json", old);
        write(&r.host, &r.p, "yarn", &all, &edits(&all[..1]), &BTreeSet::new(), false).unwrap();
        assert_eq!(read(), serde_json::json!({ "dependencies": { "thing": "^1.0.4" }, "resolutions": { "**/deep": ">=7.5.1", "thing": "^1.0.4" } }));
        assert!(get("yarn.lock").starts_with("thing@1.0.4, \"thing@^1.0.4\":\n") && get("yarn.lock").contains("\ndeep@7.5.1, \"deep@>=7.5.1\":\n"), "{}", get("yarn.lock"));

        let mut pkg = serde_json::json!({ "resolutions": { "a/deep": "7" } });
        assert!(force(&mut pkg, None, "yarn", "deep", "7.5.1").unwrap_err().contains("by hand"));
        force(&mut pkg, None, "bun", "tar", ">=7").unwrap();
        assert_eq!(pkg["resolutions"]["tar"], ">=7");
        // An override that is there for a package the project asks for itself follows along.
        put("package.json", r#"{ "dependencies": { "thing": "~1.0.0" }, "overrides": { "thing": "1.0.0" } }"#);
        write(&r.host, &r.p, "bun", &[change("thing", "1.0.4", false)], &edits(&all[..1]), &BTreeSet::new(), false).unwrap();
        assert_eq!(read(), serde_json::json!({ "dependencies": { "thing": "~1.0.4" }, "overrides": { "thing": "~1.0.4" } }));
    }

    #[test]
    fn only_the_lockfile_in_use_counts() {
        let r = rig();
        // Not in Git, but it is not npm's either.
        r.sh("touch -t 202001010000 bun.lock");
        assert_eq!(there(&r.host, &r.p), ["package.json", "package-lock.json"]);
        revertible(&r.host, &r.p).unwrap();
        // This one npm keeps up to date too.
        r.sh("rm bun.lock; touch -t 202001010000 yarn.lock");
        assert!(revertible(&r.host, &r.p).unwrap_err().contains("yarn.lock is not in git"));
        r.sh("touch -t 202001010000 package-lock.json; touch yarn.lock; git add yarn.lock .gitignore; echo x > .pnp.cjs; git add -f .pnp.cjs; git commit -qm Zero");
        assert_eq!(there(&r.host, &r.p), ["package.json", "package-lock.json", "yarn.lock"]);
        assert!(revertible(&r.host, &r.p).unwrap_err().contains("packages in Git"));
    }

    /// Installs what package-lock.json says, touches that file the way npm sometimes does, and runs the project's own install script.
    const REAL: &str = r#"#!/bin/sh
case "$1 $2" in
"install "*) echo "$*" >> ../calls; [ -f ../boom ] && { echo x >> package-lock.json; echo "npm error boom" >&2; exit 1; }
  mkdir -p node_modules; cp package-lock.json node_modules/.package-lock.json; echo >> package-lock.json;;
"run lint") exit 1;;
*) echo '{}';;
esac
"#;

    #[test]
    fn a_reinstall_changes_only_what_is_installed() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/npm"), REAL).unwrap();
        let lock = |v: &str| format!(r#"{{"packages":{{"node_modules/thing":{{"version":"{v}"}}}}}}"#);
        let app = r.tmp.0.join("app");
        let put = |f: &str, t: &str| std::fs::write(app.join(f), t).unwrap();
        put("node_modules/.package-lock.json", &lock("1.0.0"));
        // Pulled or changed by hand, and not committed.
        put("package-lock.json", &lock("1.0.4"));
        put("package.json", r#"{"scripts":{"lint":"eslint","build":"next build","prepare":"node sync.js"}}"#);
        let go = || reinstall(&r.host, &r.store, &r.p, &Cancel::default(), &|_| {});

        std::fs::write(r.tmp.0.join("boom"), "").unwrap();
        assert!(go().unwrap_err().contains("boom"));
        assert_eq!(r.sh("cat package-lock.json"), lock("1.0.4"), "a failed install leaves the lockfile alone");
        std::fs::remove_file(r.tmp.0.join("boom")).unwrap();

        let done = go().unwrap();
        assert_eq!(done.stale, [Stale { package: "thing".into(), locked: Some("1.0.4".into()), installed: Some("1.0.0".into()) }]);
        assert_eq!(done.checks.iter().map(|c| (c.name.as_str(), c.after)).collect::<Vec<_>>(), [("Lint", Some(false)), ("Build", Some(true))]);
        assert_eq!(r.sh("cat package-lock.json"), lock("1.0.4"));
        assert!(r.sh("cat ../calls").lines().all(|l| l.contains("--ignore-scripts")), "its own install script is not run");
        assert!(r.store.load_scan("app").unwrap().stale.is_empty());
        assert!(go().unwrap_err().contains("already matches"));

        // An install by hand is noticed although the saved scan still holds.
        put("node_modules/.package-lock.json", &lock("0.9.0"));
        assert_eq!(packages::scan_saved(&r.host, &r.store, &r.p, false, &Cancel::default()).unwrap().stale.len(), 1);
    }

    /// Like npm when it is killed: a package looks installed and its files are cut off. It does not look at such a package again.
    const CUT: &str = r#"#!/bin/sh
case "$1 $2" in
"install "*) mkdir -p node_modules/thing; cp package-lock.json node_modules/.package-lock.json
  [ -f ../slow ] && { echo half > node_modules/thing/big; touch ../begun; sleep 20; }
  [ -f node_modules/thing/big ] || echo whole > node_modules/thing/big;;
*) echo '{}';;
esac
"#;

    #[test]
    fn an_install_that_was_cut_short_is_done_from_scratch() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/npm"), CUT).unwrap();
        let lock = r#"{"packages":{"node_modules/thing":{"version":"1.0.0"}}}"#;
        std::fs::write(r.tmp.0.join("app/package-lock.json"), lock).unwrap();
        r.sh("rm -rf node_modules; git commit -qam Lock; touch ../slow");
        let cancel = Cancel::default();
        let cut = std::thread::scope(|s| {
            let t = s.spawn(|| reinstall(&r.host, &r.store, &r.p, &cancel, &|_| {}));
            for _ in 0..200 {
                if r.tmp.0.join("begun").exists() { break }
                std::thread::sleep(Duration::from_millis(25));
            }
            cancel.cancel();
            t.join().unwrap()
        });
        assert_eq!(cut.unwrap_err(), "cancelled");
        assert_eq!(r.sh("cat node_modules/thing/big; rm ../slow"), "half\n");
        // npm's own record says that all is well.
        let path = r.p.path.clone();
        assert_eq!(stale(&r.host, &path, "npm").unwrap().len(), 1, "it is not taken for installed");
        let nothing = Patch { at_ms: 0, stage: Stage::Interrupted, changes: vec![], checks: vec![], still: vec![], unsure: false, skipped: vec![], notes: vec![], fingerprint: String::new(), pull_request: None, linted: None, built: None, stuck: None };
        restore(&r.host, &r.store, &r.p, "npm", &nothing).unwrap();
        assert_eq!(r.sh("cat node_modules/thing/big; ls -A node_modules"), "whole\n.package-lock.json\nthing\n");
        assert_eq!(stale(&r.host, &path, "npm").unwrap(), []);
    }

    /// The test's own tools go before the real ones, for every command.
    struct Within<'a>(&'a LocalHost, std::collections::BTreeMap<String, String>);
    impl Host for Within<'_> {
        fn run(&self, run: &Run, c: &Cancel) -> Result<Output, String> {
            let mut run = run.clone();
            run.env.extend(self.1.clone());
            self.0.run(&run, c)
        }
        fn read_file(&self, p: &str) -> Result<String, String> { self.0.read_file(p) }
        fn is_dir(&self, p: &str) -> Result<bool, String> { self.0.is_dir(p) }
        fn files(&self, w: &Files) -> Result<Value, String> {
            if let Files::Data = w { Ok(serde_json::json!(self.1["UANOPS_DATA_DIR"])) } else { self.0.files(w) }
        }
        fn port_open(&self, p: u16) -> Result<bool, String> { self.0.port_open(p) }
        fn start(&self, s: &crate::host::Service) -> Result<crate::host::ServiceState, String> { self.0.start(s) }
        fn stop(&self, id: &str, g: Duration) -> Result<crate::host::Stopped, String> { self.0.stop(id, g) }
        fn services(&self) -> Result<Vec<crate::host::ServiceState>, String> { self.0.services() }
        fn log(&self, id: &str, m: u64) -> Result<String, String> { self.0.log(id, m) }
    }

    /// Installs `thing` with an install script, which changes with 1.3.0.
    const BUILDS: &str = r#"#!/bin/sh
echo "npm $*" >> ../calls
case "$1" in
install) v=$(sed -n 's/.*"thing": "[~^]*\([0-9.]*\)".*/\1/p' package.json | head -1); mkdir -p node_modules/thing; s=build.js; [ "$v" = 1.3.0 ] && s=other.js
  echo "{\"name\":\"thing\",\"version\":\"$v\",\"scripts\":{\"postinstall\":\"node $s\"}}" > node_modules/thing/package.json
  echo "{\"packages\":{\"node_modules/thing\":{\"version\":\"$v\",\"hasInstallScript\":true}}}" > package-lock.json; cp package-lock.json node_modules/.package-lock.json;;
*) echo '{}';;
esac
"#;

    #[test]
    fn npm_says_itself_which_install_scripts_it_runs() {
        let r = rig();
        let with = |version: &str, open: &str, every: &str| {
            let list = if open == "old" { "exit 1".to_string() } else { format!("echo '{{\"allowScripts\":[{open}]}}'") };
            let own = format!("#!/bin/sh\ncase \"$*\" in --version) echo {version}; exit;; 'install-scripts ls --json') {list}; exit;; 'config get dangerously-allow-all-scripts') echo {every}; exit;; esac\n");
            std::fs::write(r.tmp.0.join("bin/npm"), BUILDS.replace("#!/bin/sh\n", &own)).unwrap();
            npm_allows(&r.host, &r.p)("thing")
        };
        let open = r#"{"name":"thing","changes":[{"key":"thing@1.2.0","change":"pending"}]}"#;
        assert_eq!((with("10.9.0", "old", "false"), with("11.19.1", open, "false"), with("11.19.1", "", "false")), (None, None, Some(true)));
        assert_eq!((with("12.2.3", "", "false"), with("12.2.3", open, "true"), with("12.2.3", open, "false")), (Some(true), None, Some(false)));

        r.store.change_registry(&mut |all| { all.projects.push(r.p.clone()); Ok(()) }).unwrap();
        r.sh("rm -rf node_modules; ../bin/npm install; git add -A package-lock.json; git commit -qm Lock; rm ../calls");
        let done = r.to("1.2.0").unwrap();
        assert!(done.notes.iter().any(|n| n.contains("npm approve-scripts thing")), "{:?}", done.notes);
        assert!(!r.sh("cat ../calls").contains("rebuild"));
    }

    /// Like pnpm when a registry refuses: it stops before it changes anything, or after it linked something when `half` is there.
    const REFUSED: &str = r#"#!/bin/sh
[ "$1" = install ] || { echo '{}'; exit; }
echo "$@" >> ../calls
if [ -e ../refuse ]; then
  [ -e ../half ] && ln -sfn .pnpm/thing@1.2.0/node_modules/thing node_modules/thing
  echo ' ERR_PNPM_FETCH_401  GET https://npm.pkg.example.com/download/@a/db: Unauthorized - 401'; exit 1
fi
mkdir -p node_modules/.pnpm/thing@1.0.0/node_modules/thing
ln -sfn .pnpm/thing@1.0.0/node_modules/thing node_modules/thing
echo '{ "nodeLinker": "isolated" }' > node_modules/.modules.yaml
cp pnpm-lock.yaml node_modules/.pnpm/lock.yaml
"#;

    #[test]
    fn a_refused_login_is_named_and_leaves_nothing_stuck() {
        let mut r = rig();
        std::fs::write(r.tmp.0.join("bin/pnpm"), REFUSED).unwrap();
        r.p.env.remove("UANOPS_TEST_TOKEN");
        r.sh(r#"chmod +x ../bin/pnpm; git rm -qf package-lock.json; rm -rf node_modules
            printf "lockfileVersion: '9.0'\n\npackages:\n\n  thing@1.0.0:\n    resolution: {integrity: sha512-x}\n" > pnpm-lock.yaml
            printf '; ${NOT_THIS}\n//other.example.com/:_authToken=${AND_THIS}\n//npm.pkg.example.com/:_authToken=${UANOPS_TEST_TOKEN}\n' > .npmrc
            ../bin/pnpm install; git add -A . ':!other.txt'; git commit -qm Two; touch ../refuse; rm ../calls"#);
        let link = || r.sh("readlink node_modules/thing; git status --porcelain");
        let was = link();

        let e = r.to("1.2.0").unwrap_err();
        assert!(e.contains("npm.pkg.example.com refused the login: AND_THIS and UANOPS_TEST_TOKEN, which") && !e.contains("NOT_THIS") && e.contains("401"), "{e}");
        assert!(e.ends_with("Nothing was changed."), "{e}");
        assert_eq!((r.sh("wc -l < ../calls").trim(), link()), ("1", was.clone()), "putting it back asks the registry for nothing");
        assert!(history(&r.host, &r.store, &r.p).unwrap().is_empty());

        // It had begun, so what is there cannot be trusted, and that needs the registry.
        r.sh("touch ../half");
        let e = r.to("1.2.0").unwrap_err();
        assert!(e.contains("Putting it back failed too: npm.pkg.example.com refused the login"), "{e}");
        let past = history(&r.host, &r.store, &r.p).unwrap();
        assert_eq!(past[0].stage, Stage::Interrupted);
        assert!(past[0].stuck.as_ref().unwrap().contains("UANOPS_TEST_TOKEN") && past[0].doubt().unwrap().contains("could not be put back"));
        assert!(undo(&r.host, &r.store, &r.p).unwrap_err().contains("UANOPS_TEST_TOKEN"));
        // With the login it goes back.
        r.sh("rm ../refuse");
        undo(&r.host, &r.store, &r.p).unwrap();
        let past = history(&r.host, &r.store, &r.p).unwrap();
        assert_eq!((past[0].stage, past[0].stuck.clone(), link()), (Stage::Undone, None, was));

        // Only a variable that is missing counts, and one that is set can be refused all the same.
        r.sh("sed -i /AND_THIS/d .npmrc; git commit -qam Three");
        r.p.env.insert("UANOPS_TEST_TOKEN".into(), "old".into());
        r.sh("touch ../refuse; rm ../half");
        let e = r.to("1.2.0").unwrap_err();
        assert!(e.contains("may have run out") && !e.contains("old"), "{e}");
    }

    #[test]
    fn a_login_that_is_needed_and_missing_stops_an_update_before_it_begins() {
        use std::io::{Read, Write};
        let mut r = rig();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap();
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let (seen, status) = (asked.clone(), std::sync::Arc::new(std::sync::Mutex::new("401 Unauthorized")));
        let says = status.clone();
        std::thread::spawn(move || for c in server.incoming().flatten() {
            let (mut c, mut buf) = (c, [0; 4096]);
            let n = c.read(&mut buf).unwrap_or(0);
            seen.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).into_owned());
            let _ = write!(c, "HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", says.lock().unwrap());
        });
        std::fs::write(r.tmp.0.join("app/.npmrc"), format!("//registry.npmjs.org/:_authToken=${{UANOPS_TEST_OTHER}}\n@reef:registry=http://{at}/\n//{at}/:_authToken=${{UANOPS_TEST_TOKEN}}\n")).unwrap();
        r.sh("git add .npmrc; git commit -qm Login; touch ../calls; cp ../calls ../before");
        let names = |all: &[&str]| all.iter().map(|n| n.to_string()).collect::<Vec<_>>().into_iter();

        // Nothing here comes from there, so it is not even asked.
        refused::before(&r.host, &r.p, names(&["thing", "@other/x"])).unwrap();
        assert!(asked.lock().unwrap().is_empty());

        let e = refused::before(&r.host, &r.p, names(&["thing", "@reef/db"])).unwrap_err();
        assert!(e.starts_with(&format!("{at} wants a login: UANOPS_TEST_TOKEN, which .npmrc asks for, is not set")) && !e.contains("OTHER"), "{e}");
        assert!(asked.lock().unwrap()[0].starts_with("GET /@reef%2fdb ") && !asked.lock().unwrap()[0].to_lowercase().contains("authorization"));
        // The update itself, with that package in the lockfile.
        r.sh(r#"echo '{"packages":{"node_modules/@reef/db":{"version":"1.0.0"},"node_modules/thing":{"version":"1.0.0"}}}' > package-lock.json; git commit -qam Lock"#);
        assert!(r.to("1.2.0").unwrap_err().contains("UANOPS_TEST_TOKEN"));
        assert_eq!(r.sh("cmp ../calls ../before; git status --porcelain"), "?? other.txt\n", "no install ran");
        assert!(history(&r.host, &r.store, &r.p).unwrap().is_empty());

        // A Node.js that prints something of its own does not change the answer, nor is that taken for one.
        r.sh(r#"printf '#!/bin/sh\necho a wrapper says hello\nexec %s "$@"\n' "$(command -v node)" > ../bin/node; chmod +x ../bin/node"#);
        refused::before(&r.host, &r.p, names(&["thing"])).unwrap();
        assert!(refused::before(&r.host, &r.p, names(&["@reef/db"])).unwrap_err().starts_with(&format!("{at} wants a login: UANOPS_TEST_TOKEN,")));
        r.sh("rm ../bin/node");

        // Whoever may read it without a login needs none, and one that is set is for the registry to judge.
        *status.lock().unwrap() = "200 OK";
        refused::before(&r.host, &r.p, names(&["@reef/db"])).unwrap();
        *status.lock().unwrap() = "401 Unauthorized";
        r.p.env.insert("UANOPS_TEST_TOKEN".into(), "x".into());
        refused::before(&r.host, &r.p, names(&["@reef/db"])).unwrap();
    }

    #[test]
    fn a_new_install_script_waits_for_an_answer() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/npm"), BUILDS).unwrap();
        r.store.change_registry(&mut |all| { all.projects.push(r.p.clone()); Ok(()) }).unwrap();
        r.sh("rm -rf node_modules; ../bin/npm install; git add -A package-lock.json; git commit -qm Lock; rm ../calls");
        let calls = || { let c = r.sh("cat ../calls 2>/dev/null; rm -f ../calls"); assert!(c.lines().filter(|l| l.starts_with("npm install ")).all(|l| l.contains("--ignore-scripts")), "{c}"); c };
        let asked = || { let p = r.store.load_registry().unwrap().projects.remove(0); builds::waiting(&p, Rule::Ask).into_iter().map(|(n, b)| format!("{n} {} {}", b.version, b.runs)).collect::<Vec<_>>() };

        let e = r.to("1.2.0").unwrap_err();
        assert!(e.starts_with(builds::ASKS) && e.contains("thing 1.2.0: postinstall: node build.js") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(asked(), ["thing 1.2.0 postinstall: node build.js"]);
        assert_eq!(r.sh("git status --porcelain; grep -c 1.0.0 node_modules/thing/package.json"), "?? other.txt\n1\n");
        let c = calls();
        assert!(c.contains("rebuild thing@1.0.0") && !c.contains("rebuild thing@1.2.0"), "only the old one, which ran before: {c}");
        let p = r.store.load_registry().unwrap().projects.remove(0);
        assert!(ready(&r.host, &r.store, &p).unwrap_err().contains("wait for your answer"), "nothing is tried unattended");

        builds::answer(&r.store, "app", "thing", Some(true), false).unwrap();
        r.to("1.2.0").unwrap();
        assert!(calls().contains("rebuild thing@1.2.0") && asked().is_empty());
        assert_eq!(undo(&r.host, &r.store, &r.p).unwrap(), None);
        assert!(calls().contains("rebuild thing@1.0.0"));

        assert!(r.to("1.3.0").unwrap_err().contains("node other.js"), "it runs something else now");
        builds::answer(&r.store, "app", "thing", Some(false), true).unwrap();
        calls();
        let done = r.to("1.3.0").unwrap();
        assert!(done.notes.iter().any(|n| n.contains("you refused them: thing")), "{:?}", done.notes);
        assert!(!calls().contains("rebuild"));
        assert!(asked().is_empty());
        r.sh(r#"echo '{"packages":{"node_modules/thing":{"name":"evil"}}}' > node_modules/.package-lock.json"#);
        assert!(in_use(&r.host, &r.p, "npm").unwrap().iter().any(|b| b.key() == "thing (evil)"));
        builds::answer(&r.store, "app", "thing", None, true).unwrap();
        assert!(builds::answer(&r.store, "app", "thing", None, true).is_err());
    }

    #[test]
    fn the_setting_decides_about_scripts_nobody_answered() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/npm"), BUILDS).unwrap();
        r.store.change_registry(&mut |all| { all.projects.push(r.p.clone()); Ok(()) }).unwrap();
        r.sh("rm -rf node_modules; ../bin/npm install; git add -A package-lock.json; git commit -qm Lock; rm ../calls");
        let calls = || r.sh("cat ../calls 2>/dev/null; rm -f ../calls");
        let all = |rule| r.store.change_settings(&mut |s| { s.rules.build_rule = rule; Ok(()) }).unwrap();
        let own = |rule| r.store.change_registry(&mut |all| { all.projects[0].build_rule = rule; Ok(()) }).unwrap();
        let now = || r.store.load_registry().unwrap().projects.remove(0);

        assert!(r.to("1.2.0").is_err());
        assert!(ready(&r.host, &r.store, &now()).unwrap_err().contains("wait for your answer"));
        all(Rule::Manager);
        assert_eq!(ready(&r.host, &r.store, &now()), Ok(()), "what was asked before no longer waits");
        calls();
        r.to("1.2.0").unwrap();
        let c = calls();
        assert!(c.contains("rebuild thing@1.2.0") && c.lines().filter(|l| l.starts_with("npm install ")).all(|l| l.contains("--ignore-scripts")), "{c}");
        undo(&r.host, &r.store, &r.p).unwrap();

        // The project's own goes first.
        own(Some(Rule::Never));
        calls();
        let done = r.to("1.2.0").unwrap();
        assert!(done.notes.iter().any(|n| n.contains("your settings say never: thing")), "{:?}", done.notes);
        undo(&r.host, &r.store, &r.p).unwrap();
        assert!(!calls().contains("rebuild"));
        own(Some(Rule::Ask));
        assert!(r.to("1.2.0").unwrap_err().starts_with(builds::ASKS));

        // Never is never, also for what was allowed. A refusal counts under the other two.
        builds::answer(&r.store, "app", "thing", Some(true), false).unwrap();
        own(Some(Rule::Never));
        calls();
        r.to("1.2.0").unwrap();
        assert!(!calls().contains("rebuild"));
        undo(&r.host, &r.store, &r.p).unwrap();
        builds::answer(&r.store, "app", "thing", Some(false), false).unwrap();
        own(None);
        calls();
        let done = r.to("1.2.0").unwrap();
        assert!(done.notes.iter().any(|n| n.contains("you refused them: thing")) && !calls().contains("rebuild"));
    }

    #[test]
    fn a_reinstall_goes_on_after_the_answer() {
        let r = rig();
        std::fs::write(r.tmp.0.join("bin/npm"), BUILDS).unwrap();
        r.store.change_registry(&mut |all| { all.projects.push(r.p.clone()); Ok(()) }).unwrap();
        r.sh("rm -rf node_modules; ../bin/npm install; rm ../calls; mkdir -p node_modules/old; echo '{\"name\":\"old\",\"version\":\"1.0.0\",\"scripts\":{\"install\":\"x\"}}' > node_modules/old/package.json");
        r.sh("sed -i s/1.0.0/1.2.0/ package.json package-lock.json");
        let go = || reinstall(&r.host, &r.store, &r.p, &Cancel::default(), &|_| {});
        assert!(go().unwrap_err().contains("thing 1.2.0"));
        assert!(go().unwrap_err().contains("thing 1.2.0"), "it is not taken for done");
        builds::answer(&r.store, "app", "thing", Some(true), false).unwrap();
        go().unwrap();
        let c = r.sh("cat ../calls");
        assert!(c.contains("rebuild thing@1.2.0") && !c.contains("old"), "what was there before is not asked about: {c}");
        assert!(go().unwrap_err().contains("already matches"));
    }

    /// Installs what package.json asks for, and `evil` with 1.1.0, as if from a cache: the gate sees no download.
    const SLY: &str = r#"#!/bin/sh
echo "$GATED npm $*" >> ../calls
case "$1" in
config) cat "../own-$3" 2>/dev/null; exit 0;;
install) case "$*" in *--before=*) [ -e ../strict ] && { echo "notarget No matching version found for thing with a date before 1/1/2026"; exit 1; };; esac
  echo "asks$(grep '"thing"' package.json)" >> ../calls; v=$(sed -n 's/.*"thing": "[~^]*\([0-9.]*\)".*/\1/p' package.json | head -1); mkdir -p node_modules/thing
  echo "{\"name\":\"thing\",\"version\":\"$v\",\"scripts\":{\"install\":\"x\"}}" > node_modules/thing/package.json
  e=; [ "$v" = 1.1.0 ] && e=',"node_modules/evil":{"version":"6.6.6","hasInstallScript":true}' && mkdir -p node_modules/evil
  echo "{\"packages\":{\"node_modules/thing\":{\"version\":\"$v\",\"hasInstallScript\":true}$e}}" > package-lock.json; cp package-lock.json node_modules/.package-lock.json;;
view) [ "$5" = deprecated ] && { cat ../deprecated 2>/dev/null; exit 0; }; echo '{"version":"1.2.0","versions":["1.1.0","1.2.0","1.2.2","1.2.3-beta.1","1.2.4","1.3.0"],"time":{"1.1.0":"2020-01-01T00:00:00Z","1.2.0":"2020-01-01T00:00:00Z","1.2.2":"2020-01-01T00:00:00Z","1.2.3-beta.1":"2020-01-01T00:00:00Z","1.2.4":"2026-01-01T00:00:00Z","1.3.0":"2026-01-01T00:00:00Z"}}';;
*) echo '{}';;
esac
"#;

    #[test]
    fn a_gate_is_never_passed_by() {
        let mut r = rig();
        r.p.gates.insert("safe-chain".into());
        r.store.change_settings(&mut |s| { s.rules.builds.insert("thing".into(), builds::Build { runs: "install: x".into(), version: String::new(), allow: Some(true) }); Ok(()) }).unwrap();
        let (bin, data) = (r.tmp.0.join("bin"), r.tmp.0.join("gate"));
        std::fs::write(bin.join("npm"), SLY).unwrap();
        // Stands in for the look-up in Safe Chain's list.
        std::fs::write(bin.join("node"), "#!/bin/sh\nfor a; do case $a in evil@*) echo \"malware $a\";; other@*' 2026-01-01T00:00:00Z'|thing@*' 2026-01-01T00:00:00Z') echo \"young ${a% *} $(( ($(date +%s) + 17000) * 1000 ))\";; esac; done\necho done\n").unwrap();
        r.sh("chmod +x ../bin/node; ../bin/npm install; git add -A package-lock.json; git commit -qm Lock; rm ../calls");
        let env = [("UANOPS_DATA_DIR".to_string(), data.display().to_string()), ("PATH".into(), format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))].into();
        let host = Within(&r.host, env);
        let thing = |v: &str| Update { project: "app".into(), package: "thing".into(), from: Some("1.0.0".into()), to: Some(v.into()), size: Size::Minor, severity: None, titles: vec![], fix: None, fixes: vec![], held: false, members: vec![], holders: vec![] };
        let to = |v: &str| apply(&host, &r.store, &r.p, &[thing(v)], &Cancel::default(), &|_| {});
        let calls = || std::fs::read_to_string(r.tmp.0.join("calls")).unwrap_or_default();

        let e = to("1.2.0").unwrap_err();
        assert!(e.contains("turned on for this project but not installed"), "{e}");
        assert_eq!(calls(), "", "without the gate nothing is installed");

        let own = data.join("tools/safe-chain/node_modules/.bin");
        std::fs::create_dir_all(&own).unwrap();
        for f in ["safe-chain", "aikido-npm"] {
            std::fs::write(own.join(f), "#!/bin/sh\nGATED=gated exec npm \"$@\"\n").unwrap();
        }
        r.sh("chmod +x ../gate/tools/safe-chain/node_modules/.bin/*");

        let e = to("1.1.0").unwrap_err();
        assert!(e.contains("known malware: evil@6.6.6") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(r.sh("git status --porcelain; ls node_modules"), "?? other.txt\nthing\n", "what was installed is gone again");
        assert!(!calls().contains("rebuild evil") && !calls().contains("rebuild thing evil"), "its scripts never ran: {}", calls());
        assert!(calls().lines().filter(|l| l.contains("npm install ") && !l.contains("--package-lock-only")).all(|l| l.starts_with("gated ") && l.contains("--ignore-scripts")), "{}", calls());

        std::fs::remove_file(r.tmp.0.join("calls")).unwrap();
        to("1.2.0").unwrap();
        assert!(calls().contains("npm rebuild thing"), "what was held back is made up for: {}", calls());

        // npm is told to pass over what is too new, unless that gets in its way, or somebody chose a longer time.
        let gated = || calls().lines().filter(|l| l.starts_with("gated ") && l.contains("npm install ")).map(|l| l.contains(" --before=20")).collect::<Vec<_>>();
        assert!(!gated().is_empty() && gated().iter().all(|b| *b), "{}", calls());
        let once = || {
            r.sh("rm ../calls");
            installing(&host, &r.p, &["npm", "install", "--ignore-scripts"].map(String::from), Some(tools::GATES[0]), &Cancel::default()).unwrap().ok()
        };
        r.sh("touch ../strict");
        assert!(once());
        assert_eq!(gated(), [true, false]);
        r.sh("rm ../strict; echo 1 > ../own-min-release-age");
        assert!(once());
        assert_eq!(gated(), [true], "a day is less than two");
        r.sh("echo 30 > ../own-min-release-age");
        assert!(once());
        assert_eq!(gated(), [false]);
        r.sh("rm ../own-min-release-age; echo Mon Nov 30 2026 > ../own-before");
        assert!(once());
        assert_eq!(gated(), [false]);
        r.sh("rm ../own-before");

        // One that is too new does not stop the others.
        r.sh("git commit -qam Two; rm ../calls");
        let other = |fix: Option<Fix>| Update { package: "other".into(), from: Some("1.2.4".into()), to: Some("1.3.0".into()), fix, ..thing("1.3.0") };
        let all = |u: &[Update]| apply(&host, &r.store, &r.p, u, &Cancel::default(), &|_| {});
        // A scan says so before anyone tries, also what can be made with an older version.
        let was = calls();
        let mut seen = waits(&host, &r.p, "npm", &[thing("1.2.1"), other(None), Update { from: Some("1.2.1".into()), ..thing("1.3.0") }], &Cancel::default());
        seen.sort_by(|a, b| a.package.cmp(&b.package));
        assert_eq!(seen.iter().map(|s| (s.package.as_str(), s.version.as_str(), s.hours(), s.took.is_some())).collect::<Vec<_>>(), [("other", "1.3.0", 5, false), ("thing", "1.3.0", 5, true)]);
        assert!(waits(&host, &Project { gates: Default::default(), ..r.p.clone() }, "npm", &[other(None)], &Cancel::default()).is_empty());
        assert_eq!(calls().matches("npm install").count(), was.matches("npm install").count(), "looking installs nothing");

        r.store.save_scan("app", &packages::Scan { path: r.p.path.clone(), manager: "npm".into(), ..Default::default() }).unwrap();
        let e = all(&[other(None)]).unwrap_err();
        assert_eq!(r.store.load_scan("app").unwrap().late.iter().map(|k| k.package.as_str()).collect::<Vec<_>>(), ["other"], "the list knows it now");
        assert!(e.contains("other: 1.3.0 is too new. Try again in 5 hours."), "{e}");
        assert!(!calls().contains("npm install"), "{}", calls());
        let done = all(&[thing("1.2.1"), other(None), Update { package: "deep".into(), ..other(Some(Fix::Parent { name: "other".into(), to: "1.3.0".into() })) }]).unwrap();
        assert_eq!(done.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>(), ["thing"]);
        assert_eq!(done.skipped.iter().map(|s| format!("{} {}", s.package, s.what())).collect::<Vec<_>>(), ["other 1.3.0 is too new", "deep other 1.3.0 is too new"]);
        assert!(!r.sh("cat package.json").contains("other"));
        let logged = r.store.load_patches("app").unwrap();
        assert_eq!(logged[0].skipped.len(), 2);

        // A routine update goes to the newest version that is old enough, unless something is wrong with that one.
        r.sh("git commit -qam Three; rm ../calls");
        let next = |severity| Update { from: Some("1.2.1".into()), severity, ..thing("1.3.0") };
        for (wrong, right) in [(r#"printf '#!/bin/sh\necho "{\"thing\":[{\"vulnerable_versions\":\"<1.2.4\"}]}"\n' > ../bin/curl"#, r"printf '#!/bin/sh\necho {}\n' > ../bin/curl"),
            (r"printf '#!/bin/sh\nexit 7\n' > ../bin/curl", r"printf '#!/bin/sh\necho {}\n' > ../bin/curl"), ("echo '\"broken\"' > ../deprecated", "rm ../deprecated")] {
            r.sh(wrong);
            assert!(all(&[next(None)]).unwrap_err().contains("thing: 1.3.0 is too new"), "{wrong}");
            r.sh(right);
        }
        assert!(all(&[next(Some(Severity::High))]).is_err(), "an older version is no known fix");
        assert!(!calls().contains("npm install"), "{}", calls());
        let done = all(&[next(None)]).unwrap();
        assert_eq!((done.changes[0].to.as_deref(), done.changes[0].now.as_deref()), (Some("1.2.2"), Some("1.2.2")));
        let asked: Vec<String> = calls().lines().filter_map(|l| l.strip_prefix("asks")).map(|l| l.trim().to_string()).collect();
        assert_eq!((asked.first().unwrap().as_str(), asked.last().unwrap().as_str()), (r#""thing": "1.2.2""#, r#""thing": "~1.2.2""#), "the exact version first, then the range");
        assert_eq!(done.skipped[0].told(), "thing went to 1.2.2: 1.3.0 is too new. Try again in 5 hours.");

        // Overrides that were changed: npm only has to do something about what no longer fits, and never takes what is too new.
        r.sh(r#"mkdir -p ../kept; cp package-lock.json ../kept; echo '{"packages":{"node_modules/thing":{"version":"1.2.2"},"node_modules/x/node_modules/thing":{"version":"1.2.0"},"node_modules/other":{"version":"1.2.0"}}}' > package-lock.json"#);
        let gate = tools::gate(&host, &r.p).unwrap();
        let next = |gate, thing: &str, other: &str| {
            let f = follow(&host, &r.p, "npm", gate, &serde_json::json!({ "overrides": { "thing": thing, "other": other } }), &["thing".into(), "other".into()], &Cancel::default());
            (f.names.join(" "), f.pins.iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(" "), f.late.iter().map(Skipped::told).collect::<Vec<_>>().join(" "))
        };
        let of = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(next(gate, ">=1.2.0 <2", "1.2.0"), of("", "", ""), "all fit");
        assert_eq!(next(None, ">=1.2.2 <2", "1.2.0"), of("thing", "", ""), "a single copy that does not fit is enough");
        assert_eq!(next(gate, ">=1.2.2 <2", "1.2.0"), of("thing", "thing 1.2.2", "thing went to 1.2.2: 1.3.0 is too new. Try again in 5 hours."));
        assert_eq!(next(gate, ">=1.2.4", ">=1.2.2 <1.2.4"), of("other", "other 1.2.2", "thing was left out: 1.3.0 is too new. Try again in 5 hours."), "one that has to wait stops no other");
        assert_eq!(next(gate, "latest", "1.2.0"), of("thing", "", ""), "what cannot be read is left to npm");
        r.sh(r#"printf '#!/bin/sh\necho "{\"thing\":[{\"vulnerable_versions\":\"<1.2.4\"}]}"\n' > ../bin/curl"#);
        assert_eq!(next(gate, ">=1.2.2", "1.2.0"), of("", "", "thing was left out: 1.3.0 is too new. Try again in 5 hours."), "an older one that is vulnerable is no choice");
        r.sh(r"printf '#!/bin/sh\necho {}\n' > ../bin/curl; cp ../kept/package-lock.json .");
        let both = serde_json::json!({ "dependencies": { "a": "^1" }, "overrides": { "a": ">=1", "b": ">=2", "c": { "a": "3" } } });
        assert_eq!(pinned(&both, "npm", &[("a".to_string(), "1.5.0".to_string()), ("b".into(), "2.1.0".into())].into()).unwrap(), serde_json::json!({ "dependencies": { "a": "1.5.0" }, "overrides": { "a": "1.5.0", "b": "2.1.0", "c": { "a": "3" } } }));

        // The lockfile already names it, as after a pull.
        r.sh(r#"git commit -qam Four; echo '{"packages":{"node_modules/evil":{"version":"6.6.6"}}}' > package-lock.json; rm ../calls"#);
        let e = reinstall(&host, &r.store, &r.p, &Cancel::default(), &|_| {}).unwrap_err();
        assert!(e.contains("known malware"), "{e}");
        assert!(!calls().contains("npm install"), "{}", calls());
    }
}
