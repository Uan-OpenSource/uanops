//! The site of a project that is archived: whether it is online, and what becomes known about its packages while nobody has
//! its folder any more. Nothing here ever takes a site down.
use crate::alarms;
use crate::backup::pack;
use crate::events::{Area, How, note, note_vulnerable};
use crate::host::pack::Pack;
use crate::host::{Cancel, Host};
use crate::hosts::Hosts;
use crate::packages::{self, HOUR, LOCKS, Severity, now_ms};
use crate::registry::{HostId, Project};
use crate::store::Store;
use crate::{stale, vercel};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Versions = BTreeMap<String, BTreeSet<String>>;

/// What UanOps can find out by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub enum Found {
    /// Vercel names an address for production. `page` is where the project is managed.
    Online { url: String, page: String },
    /// Vercel has no production of it.
    Offline,
    /// Never taken for a no.
    Unknown { why: String },
}
/// For the person who is about to archive it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Look {
    #[serde(flatten)]
    pub found: Found,
    /// How many of the latest deployments are previews that are online. They do not hold anything up.
    pub previews: usize,
    /// How many packages could be watched.
    pub packages: usize,
    /// What could not be watched, or why nothing could.
    pub blind: Option<String>,
}

/// What the person says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Offline,
    /// With the address, which may be empty when Vercel or nobody knows it.
    Keep(String),
}

/// As it is remembered of an archived project. One from before 0.1.39 has none: nobody asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub enum Online {
    No {
        at_ms: u64,
        /// The person said so. Else Vercel did.
        said: bool,
    },
    Yes(Box<Watch>),
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub url: String,
    /// Everything the lockfile named when it was archived.
    pub versions: Versions,
    /// What is not watched, or why nothing is.
    pub blind: Option<String>,
    pub tried_ms: u64,
    /// The last time there was an answer.
    pub checked_ms: Option<u64>,
    /// Why there was none the last time.
    pub problem: Option<String>,
    pub found: Vec<Known>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Known {
    pub package: String,
    pub version: String,
    pub severity: Severity,
    pub title: String,
    pub url: Option<String>,
}
impl Watch {
    /// Every `hours`, or once a day when scans are turned off: nobody else looks at it any more. An hour after no answer.
    pub fn is_due(&self, hours: u64, now: u64) -> bool {
        let hours = if hours == 0 { 24 } else { hours.min(24 * 30) };
        !self.versions.is_empty() && match self.checked_ms.filter(|_| self.problem.is_none()) {
            Some(t) => t + hours * HOUR <= now,
            None => self.tried_ms + HOUR <= now,
        }
    }
    pub fn worst(&self) -> Option<Severity> {
        self.found.iter().map(|k| k.severity).max()
    }
}

/// `ask`: the person has turned Vercel on. Without that it is not asked.
pub fn find(host: &dyn Host, p: &Project, ask: bool) -> (Found, usize) {
    let unknown = |why: &str| (Found::Unknown { why: why.into() }, 0);
    if vercel::linked(host, &p.path).is_none() {
        return unknown(if p.not_on_vercel { "you said that it is not on Vercel, but it can be somewhere else" } else { "its folder is not linked to Vercel" });
    }
    if !ask {
        return unknown("its folder is linked to Vercel, but Vercel is turned off in Settings");
    }
    match vercel::online(host, p) {
        Err(why) => unknown(&why),
        Ok(None) => (Found::Offline, 0),
        Ok(Some((url, page))) => {
            // Without an answer to this one there is only less to say.
            let previews = vercel::deployments(host, p).map_or(0, |all| all.iter().filter(|d| d.target != "production" && d.stage == vercel::Stage::Ready).count());
            (if url.is_empty() { Found::Offline } else { Found::Online { url, page } }, previews)
        }
    }
}

pub(crate) fn look(host: &dyn Host, p: &Project, ask: bool) -> Look {
    let (found, previews) = find(host, p, ask);
    let (versions, blind) = versions(host, &p.path);
    Look { found, previews, packages: versions.len(), blind }
}

/// Leaves out what npm's registry knows nothing about, and says so.
fn sort_out(all: impl IntoIterator<Item = (String, String)>, npmrc: &str) -> (Versions, Option<String>) {
    let (mut out, mut own) = (Versions::new(), BTreeSet::new());
    for (name, version) in all {
        if alarms::private(npmrc, &name) {
            own.insert(name);
        } else {
            out.entry(name).or_default().insert(version);
        }
    }
    let blind = if out.is_empty() && own.is_empty() {
        Some("its lockfile names no packages".into())
    } else {
        (!own.is_empty()).then(|| format!("not watched, because they are not from npm's registry: {}", own.into_iter().collect::<Vec<_>>().join(", ")))
    };
    (out, blind)
}
/// What the lockfile in a folder names.
pub(crate) fn versions(host: &dyn Host, folder: &str) -> (Versions, Option<String>) {
    let all = packages::look(host, folder).and_then(|(_, m)| m.ok_or("it has no lockfile".to_string())).and_then(|m| stale::locked(host, folder, m));
    match all {
        Ok(all) => sort_out(all, &host.read_file(&format!("{folder}/.npmrc")).unwrap_or_default()),
        Err(e) => (Versions::new(), Some(e)),
    }
}
/// The same for a project whose folder is gone. With several lockfiles, what any of them names.
fn archived(host: &dyn Host, file: &str) -> Result<(Versions, Option<String>), String> {
    let names = LOCKS.iter().map(|l| l.0.to_string()).chain([".npmrc".into()]).collect();
    let mut texts: BTreeMap<String, String> = pack(host, &Pack::Texts { file: file.into(), names }, &Cancel::default())?;
    let npmrc = texts.remove(".npmrc").unwrap_or_default();
    let (mut all, mut bad) = (Vec::new(), None);
    for (name, manager) in LOCKS {
        match texts.get(name).map(|t| stale::locked_in(t, manager)) {
            Some(Ok(l)) => all.extend(l),
            Some(Err(e)) => bad = Some(e),
            None => {}
        }
    }
    if texts.is_empty() || all.is_empty() && bad.is_some() {
        return Ok((Versions::new(), Some(bad.unwrap_or("it has no lockfile that can be read from the archive".into()))));
    }
    let (v, blind) = sort_out(all, &npmrc);
    Ok((v, bad.or(blind)))
}

/// `https://` is what people leave out.
pub fn address(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let full = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let rest = full.strip_prefix("https://").or(full.strip_prefix("http://")).unwrap_or_default();
    if rest.is_empty() || rest.starts_with('/') || full.len() > 500 || full.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"') {
        return Err(format!("{t} is not a web address"));
    }
    Ok(full)
}

/// Whether it may go now. The address when it stays online, None when it is not.
pub(crate) fn agreed(found: &Found, answer: Option<&Answer>) -> Result<Option<String>, String> {
    match (found, answer) {
        (Found::Online { url, .. }, Some(Answer::Keep(to))) => Ok(Some(if to.trim().is_empty() { url.clone() } else { address(to)? })),
        (Found::Online { url, .. }, _) => Err(format!("its site is online at {url}. Take it down first, or say that it stays online")),
        (_, Some(Answer::Keep(to))) => address(to).map(Some),
        (Found::Offline, _) | (Found::Unknown { .. }, Some(Answer::Offline)) => Ok(None),
        (Found::Unknown { why }, None) => Err(format!("UanOps cannot tell whether it is online: {why}. Say whether it is")),
    }
}
pub(crate) fn remember(host: &dyn Host, folder: &str, found: &Found, answer: Option<&Answer>) -> Result<Online, String> {
    Ok(match agreed(found, answer)? {
        None => Online::No { at_ms: now_ms(), said: *found != Found::Offline },
        Some(url) => {
            let (versions, blind) = versions(host, folder);
            Online::Yes(Box::new(Watch { url, versions, blind, ..Default::default() }))
        }
    })
}

/// What the person says about one that is archived already.
pub fn answer(hosts: &Hosts, store: &dyn Store, at_ms: u64, says: &Answer) -> Result<(), String> {
    let a = store.load_archives()?.into_iter().find(|a| a.at_ms == at_ms).ok_or(GONE)?;
    let online = match says {
        Answer::Offline => Online::No { at_ms: now_ms(), said: true },
        Answer::Keep(to) => {
            let url = address(to)?;
            match a.online {
                Some(Online::Yes(w)) => Online::Yes(Box::new(Watch { url, ..*w })),
                _ => {
                    let (versions, blind) = archived(hosts.get(&a.host)?.as_ref(), &a.file)?;
                    Online::Yes(Box::new(Watch { url, versions, blind, ..Default::default() }))
                }
            }
        }
    };
    let off = matches!(online, Online::No { .. });
    set(store, at_ms, &|x| *x = Some(online.clone()))?;
    note(store, Area::Projects, Some(&a.id), How::Done, &format!("{} is archived, and its site is {}", a.name, if off { "not online. It is not watched" } else { "online and watched" }), "");
    if off { Ok(()) } else { check(hosts, store, at_ms, &Cancel::default()) }
}
const GONE: &str = "it is not among the archives any more";
fn set(store: &dyn Store, at_ms: u64, f: &dyn Fn(&mut Option<Online>)) -> Result<(), String> {
    store.change_archives(&mut |all| {
        f(&mut all.iter_mut().find(|a| a.at_ms == at_ms).ok_or(GONE)?.online);
        Ok(())
    })
}

/// Everything npm's registry knows about these versions.
pub(crate) fn known(host: &dyn Host, env: &BTreeMap<String, String>, versions: &Versions, cancel: &Cancel) -> Result<Vec<Known>, String> {
    let mut out = Vec::new();
    let all: Vec<(&String, &BTreeSet<String>)> = versions.iter().collect();
    // Windows takes no long commands.
    for part in all.chunks(200) {
        let ask: BTreeMap<_, _> = part.iter().copied().collect();
        let answer = packages::advisories(host, env, &serde_json::to_string(&ask).unwrap(), cancel)?;
        for (n, vs) in part {
            for a in answer[n.as_str()].as_array().into_iter().flatten() {
                for v in vs.iter().filter(|v| a["vulnerable_versions"].as_str().is_none_or(|r| alarms::allows(r, v).unwrap_or_else(|| packages::in_range(v, r)))) {
                    out.push(Known { package: n.to_string(), version: v.clone(), severity: Severity::parse(a["severity"].as_str().unwrap_or("")), title: a["title"].as_str().unwrap_or("Known vulnerability").into(), url: a["url"].as_str().map(String::from) });
                }
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Looks the versions up again. Err when there was no answer, which is remembered too: it is never taken for a clean one.
pub fn check(hosts: &Hosts, store: &dyn Store, at_ms: u64, cancel: &Cancel) -> Result<(), String> {
    let a = store.load_archives()?.into_iter().find(|a| a.at_ms == at_ms).ok_or(GONE)?;
    let Some(Online::Yes(w)) = a.online else { return Err("it is not watched".into()) };
    if w.versions.is_empty() {
        return Err(format!("it cannot be watched: {}", w.blind.unwrap_or_default()));
    }
    // From here: that does not have to start the distro the project was in.
    let r = hosts.get(&HostId::Local).and_then(|h| known(h.as_ref(), &BTreeMap::new(), &w.versions, cancel));
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let now = now_ms();
    set(store, at_ms, &|x| if let Some(Online::Yes(x)) = x {
        x.tried_ms = now;
        match &r {
            Ok(k) => (x.checked_ms, x.problem, x.found) = (Some(now), None, k.clone()),
            Err(e) => x.problem = Some(e.clone()),
        }
    })?;
    let found = r?;
    // What was known when it was archived is no news.
    let fresh: Vec<&Known> = found.iter().filter(|k| w.checked_ms.is_some() && !w.found.contains(k)).collect();
    if !fresh.is_empty() {
        let what = if fresh.len() == 1 { "1 new vulnerability".to_string() } else { format!("{} new vulnerabilities", fresh.len()) };
        let detail: Vec<String> = fresh.iter().map(|k| format!("{} in {} {}: {}", k.severity.word(), k.package, k.version, k.title)).collect();
        note_vulnerable(store, &a.id, fresh.iter().map(|k| k.severity).max(), &format!("{what} published, in the archived {} that is online", a.name), &detail.join("\n"));
    }
    Ok(())
}
/// Those whose turn it is. How many were looked up.
pub fn check_due(hosts: &Hosts, store: &dyn Store, hours: u64, all: bool, cancel: &Cancel) -> Result<usize, String> {
    let now = now_ms();
    let due: Vec<u64> = store.load_archives()?.iter().filter(|a| a.going.is_none() && matches!(&a.online, Some(Online::Yes(w)) if w.is_due(hours, now) || all && !w.versions.is_empty())).map(|a| a.at_ms).collect();
    for at in &due {
        if cancel.is_set() {
            break;
        }
        // What went wrong stands beside it in the list.
        let _ = check(hosts, store, *at, cancel);
    }
    Ok(due.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn online() -> Found { Found::Online { url: "https://shop.example".into(), page: "https://vercel.com/me/shop".into() } }

    #[test]
    fn nothing_goes_without_an_answer() {
        let keep = Answer::Keep(String::new());
        assert!(agreed(&online(), None).is_err() && agreed(&online(), Some(&Answer::Offline)).unwrap_err().contains("https://shop.example"), "Vercel knows better");
        assert_eq!(agreed(&online(), Some(&keep)), Ok(Some("https://shop.example".into())));
        let unknown = Found::Unknown { why: "no answer".into() };
        assert!(agreed(&unknown, None).unwrap_err().contains("no answer"), "silence is not a no");
        assert_eq!((agreed(&unknown, Some(&Answer::Offline)), agreed(&unknown, Some(&keep))), (Ok(None), Ok(Some(String::new()))));
        assert_eq!((agreed(&Found::Offline, None), agreed(&Found::Offline, Some(&Answer::Keep("shop.example".into())))), (Ok(None), Ok(Some("https://shop.example".into()))), "it can be somewhere else");
    }

    #[test]
    fn an_address_is_one() {
        assert_eq!((address(" shop.example/a "), address("http://x.example"), address("")), (Ok("https://shop.example/a".into()), Ok("http://x.example".into()), Ok(String::new())));
        for bad in ["file:///etc/passwd", "javascript://x", "a b.example", "https://", "x\".example"] { assert!(address(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn watched_as_often_as_the_rest_or_daily() {
        let now = 100 * 24 * HOUR;
        let w = |checked: Option<u64>, tried: u64, problem: bool| Watch { versions: [("a".to_string(), ["1.0.0".to_string()].into())].into(), checked_ms: checked.map(|h| now - h * HOUR), tried_ms: now - tried * HOUR, problem: problem.then(|| "x".into()), ..Default::default() };
        assert!(w(Some(25), 25, false).is_due(0, now) && !w(Some(23), 23, false).is_due(0, now), "daily when scans are off");
        assert!(w(Some(7), 7, false).is_due(6, now) && !w(Some(5), 5, false).is_due(6, now));
        assert!(w(None, 1, false).is_due(0, now) && w(Some(2), 1, true).is_due(0, now) && !w(Some(30), 0, true).is_due(0, now), "an hour after no answer");
        assert!(!Watch::default().is_due(6, now), "nothing to look up");
    }

    #[test]
    fn names_what_is_not_watched() {
        let of = |n: &str| (n.to_string(), "1.0.0".to_string());
        let (v, blind) = sort_out([of("a"), of("@me/db")], "@me:registry=https://npm.pkg.github.com\n");
        assert_eq!(v.into_keys().collect::<Vec<_>>(), ["a"]);
        assert!(blind.unwrap().contains("@me/db"));
        assert!(sort_out([], "").1.is_some());
    }
}
