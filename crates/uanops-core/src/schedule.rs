//! What UanOps does without being asked: scans, updates left ready to try, and a weekly summary. Whoever holds
//! [`Store::lock_schedule`] does it: the window while it is open, else [`crate::wake`]'s hourly call.
//! Nothing here ever commits or pushes.
use crate::events::{Area, Event, How, note};
use crate::host::{Cancel, Host};
use crate::hosts::Hosts;
use crate::notices::{self, Kind, kind};
use crate::online;
use crate::packages::{HOUR, Scan, Severity, Update, now_ms, scan_all, scan_saved, updates};
use crate::patch::{self, Patch, Prepared, Said, Stage};
use crate::registry::{Prepare, Project};
use crate::settings::Settings;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const DAY: u64 = 24 * HOUR;

/// What was done when. Only who holds the lock writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// None while it is turned off, so that turning it on does not start it at once.
    prepared_ms: Option<u64>,
    summed_ms: Option<u64>,
    tried: BTreeMap<String, Tried>,
}
/// The updates a project was last given. The same ones are not made again: they broke something, or the person undid them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Tried {
    what: String,
    /// When they did not even install, which may have been the network.
    again_ms: Option<u64>,
}

#[derive(Debug, Default, PartialEq)]
struct Due {
    scan: Vec<Project>,
    prepare: Vec<Project>,
    summary: bool,
}

/// The last time it was `hour` o'clock, on a Monday if `weekly`. `offset_ms` is how far local time is ahead.
fn slot(now: u64, offset_ms: i64, hour: u64, weekly: bool) -> u64 {
    let local = now as i64 + offset_ms - (hour * HOUR) as i64;
    let mut day = local.div_euclid(DAY as i64);
    if weekly {
        // The first of January 1970 was a Thursday.
        day -= (day + 3).rem_euclid(7);
    }
    (day * DAY as i64 + (hour * HOUR) as i64 - offset_ms).max(0) as u64
}

fn due(s: &Settings, m: &mut Memory, projects: &[Project], scanned: &dyn Fn(&str) -> Option<u64>, now: u64, offset_ms: i64) -> Due {
    let time = |last: &mut Option<u64>, on: bool, weekly: bool| {
        let begun = last.filter(|_| on);
        *last = on.then_some(begun.unwrap_or(now));
        begun.is_some_and(|t| t < slot(now, offset_ms, s.hour.min(23), weekly))
    };
    let mut prepare: Vec<Project> = projects.iter().filter(|p| p.prepare != Prepare::Off).cloned().collect();
    if !time(&mut m.prepared_ms, !prepare.is_empty(), false) {
        prepare.clear();
    }
    Due {
        scan: projects.iter().filter(|p| s.is_due(scanned(&p.id))).cloned().collect(),
        prepare,
        summary: time(&mut m.summed_ms, s.summary && !s.webhook.url.is_empty(), true),
    }
}

fn wanted(p: &Project, u: &Update) -> bool {
    let routine = || u.severity.is_none() && u.size != crate::packages::Size::Major && u.from.is_some() && u.to.is_some() && patch::change(u).is_ok();
    match p.prepare {
        Prepare::Off => false,
        Prepare::Security => patch::suggested(u),
        Prepare::Routine => patch::suggested(u) || routine(),
    }
}

pub enum Told<'a> {
    /// Archived projects were looked up again.
    Watched,
    ScanBegun(&'a Project),
    Scanned(&'a Project, Result<Scan, String>),
    /// Its packages are about to be changed.
    Begun(&'a Project),
    Step(&'a Project, Said<'a>),
    Ended(&'a Project, Result<Patch, String>),
}

/// What a run came to.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub scanned: usize,
    /// Archived projects whose site is online.
    pub watched: usize,
    pub ready: Vec<String>,
    /// Projects left as they were, and why.
    pub left: Vec<String>,
    pub summary: bool,
}

/// Does what is due, or with `now` everything that is turned on. The caller holds the lock.
/// The window makes the scans itself, to show how far they are.
pub fn run(hosts: &Hosts, store: &dyn Store, scans: bool, now: bool, cancel: &Cancel, tell: &(dyn Fn(Told) + Sync)) -> Result<Report, String> {
    let (settings, projects) = (store.load_settings()?, store.load_registry()?.projects);
    let old = store.load_schedule()?;
    let mut m = old.clone();
    let mut due = due(&settings, &mut m, &projects, &|id| store.load_scan(id).map(|s| s.scanned_ms), now_ms(), crate::wake::offset_ms());
    if now {
        due.scan = projects.clone();
        due.prepare = projects.iter().filter(|p| p.prepare != Prepare::Off).cloned().collect();
    }
    // Written first: something that ends UanOps halfway must not be begun again every hour.
    if !due.prepare.is_empty() {
        m.prepared_ms = Some(now_ms());
    }
    if due.summary {
        m.summed_ms = Some(now_ms());
    }
    m.tried.retain(|id, _| projects.iter().any(|p| p.id == *id));
    if m != old {
        store.save_schedule(&m)?;
    }

    let mut report = Report::default();
    if scans && !due.scan.is_empty() {
        report.scanned = due.scan.len();
        scan_all(hosts, store, &due.scan, true, cancel, &|p| tell(Told::ScanBegun(p)), &|p, r| tell(Told::Scanned(p, r)));
    }
    // Nobody else looks at these, so they are looked at also when scans are turned off.
    report.watched = online::check_due(hosts, store, settings.scan_hours, now, cancel)?;
    if report.watched > 0 {
        tell(Told::Watched);
    }
    for p in &due.prepare {
        if cancel.is_set() {
            break;
        }
        let r = hosts.get(&p.host).and_then(|h| prepare(h.as_ref(), store, p, &mut m, cancel, tell));
        match r {
            Ok(Some(what)) => report.ready.push(format!("{}: {what}", p.name)),
            Ok(None) => {}
            Err(e) => report.left.push(format!("{}: {}", p.name, e.lines().next().unwrap_or_default())),
        }
        store.save_schedule(&m)?;
    }
    if !report.left.is_empty() {
        let n = report.left.len();
        note(store, Area::Packages, None, How::Done, &format!("Left {n} {} as {} when preparing updates", if n == 1 { "project" } else { "projects" }, if n == 1 { "it was" } else { "they were" }), &report.left.join("\n"));
    }
    if due.summary {
        report.summary = true;
        let waiting: Vec<String> = projects.iter().filter(|p| patch::stored(store, &p.id).is_ok_and(|a| a.first().is_some_and(|l| l.stage == Stage::Applied))).map(|p| p.name.clone()).collect();
        let scans: Vec<(&Project, Option<Scan>)> = projects.iter().map(|p| (p, store.load_scan(&p.id))).collect();
        notices::send_summary(store, &settings.webhook, &summary(&scans, &waiting, &store.events(), now_ms().saturating_sub(7 * DAY)));
    }
    Ok(report)
}

/// The names of what is ready to try, None when there was nothing to do, or why it was left.
fn prepare(host: &dyn Host, store: &dyn Store, p: &Project, m: &mut Memory, cancel: &Cancel, tell: &dyn Fn(Told)) -> Result<Option<String>, String> {
    patch::ready(host, store, p)?;
    let scan = scan_saved(host, store, p, false, cancel).map_err(|e| format!("could not be scanned: {e}"))?;
    let all: Vec<Update> = updates(p, &scan).into_iter().filter(|u| wanted(p, u)).collect();
    if all.is_empty() {
        return Ok(None);
    }
    let what = all.iter().map(|u| format!("{}@{}", u.package, u.to.as_deref().unwrap_or("?"))).collect::<Vec<_>>().join(" ");
    if m.tried.get(&p.id).is_some_and(|t| t.what == what && t.again_ms.is_none_or(|a| a > now_ms())) {
        return Err("the same updates were tried before and not kept".into());
    }
    tell(Told::Begun(p));
    let r = patch::prepare(host, store, p, &all, cancel, &|s| tell(Told::Step(p, s)));
    let again_ms = match &r {
        Ok(Prepared::Ready(_) | Prepared::PutBack(..)) => Some(None),
        // Nothing was tried: it only has to get older.
        Ok(Prepared::TooNew(_)) => None,
        Err(_) if cancel.is_set() => None,
        Err(_) => Some(Some(now_ms() + 3 * DAY)),
    };
    if let Some(again_ms) = again_ms {
        m.tried.insert(p.id.clone(), Tried { what, again_ms });
    }
    let r = match r {
        Ok(Prepared::Ready(done)) => Ok(done),
        Ok(Prepared::PutBack(_, why)) => Err(why),
        Ok(Prepared::TooNew(e)) | Err(e) => Err(e),
    };
    tell(Told::Ended(p, r.clone()));
    r.map(|d| Some(d.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>().join(", ")))
}

fn summary(scans: &[(&Project, Option<Scan>)], waiting: &[String], events: &[Event], since: u64) -> String {
    let many = |n: usize, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
    let all: Vec<(&str, &Scan)> = scans.iter().filter_map(|(p, s)| Some((p.id.as_str(), s.as_ref()?))).collect();
    let problems = crate::packages::problems(all.iter().copied());
    let critical = problems.iter().filter(|p| p.advisory.severity == Severity::Critical).count();
    let hit = all.iter().filter(|(_, s)| !s.findings.is_empty()).count();
    let outdated: usize = all.iter().map(|(_, s)| s.outdated.len()).sum();
    let mut out = vec![
        if problems.is_empty() { format!("No known vulnerabilities in {}", many(all.len(), "project", "projects")) }
        else { format!("{}, {critical} critical, in {} of {}", many(problems.len(), "vulnerability", "vulnerabilities"), hit, many(all.len(), "project", "projects")) },
        many(outdated, "package has an update", "packages have updates"),
    ];
    if !waiting.is_empty() {
        out.push(format!("Ready to try: {}", waiting.join(", ")));
    }
    let week = |k: Kind| events.iter().filter(|e| e.at_ms >= since && kind(e) == Some(k)).count();
    for (n, one, more) in [(week(Kind::Server), "server problem", "server problems"), (week(Kind::Update), "update that went wrong", "updates that went wrong")] {
        if n > 0 {
            out.push(format!("{} this week", many(n, one, more)));
        }
    }
    let old = scans.iter().filter(|(_, s)| s.as_ref().is_none_or(|s| s.scanned_ms < since)).count();
    if old > 0 {
        out.push(format!("{} not scanned this week", many(old, "project was", "projects were")));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = HOUR as i64;

    #[test]
    fn a_slot_is_local_time() {
        // 2026-12-23, a Wednesday, 12:00 UTC.
        let noon = 1_798_027_200_000;
        assert_eq!(slot(noon, 0, 2, false), noon - 10 * HOUR);
        assert_eq!(slot(noon, 0, 20, false), noon - 16 * HOUR);
        assert_eq!(slot(noon, 0, 12, false), noon);
        // In New York it is 7:00, so 6:00 was an hour ago; in Tokyo it is 21:00.
        assert_eq!(slot(noon, -5 * H, 6, false), noon - HOUR);
        assert_eq!(slot(noon, 9 * H, 20, false), noon - HOUR);
        // Monday the 21st.
        assert_eq!(slot(noon, 0, 6, true), noon - 54 * HOUR);
        assert_eq!(slot(noon - 54 * HOUR - 1, 0, 6, true), noon - 54 * HOUR - 7 * DAY);
    }

    fn project(id: &str, prepare: Prepare) -> Project {
        let mut p: Project = serde_json::from_value(serde_json::json!({ "id": id, "name": id.to_uppercase(), "path": "/x", "port": 1, "category": "X" })).unwrap();
        p.prepare = prepare;
        p
    }

    #[test]
    fn begins_at_the_next_slot_and_runs_once() {
        let noon = 1_798_027_200_000;
        let all = [project("a", Prepare::Security), project("b", Prepare::Off)];
        let mut s = Settings { hour: 14, ..Settings::default() };
        let mut m = Memory::default();
        let at = |m: &mut Memory, s: &Settings, t: u64| due(s, m, &all, &|_| None, t, 0);
        assert!(at(&mut m, &s, noon).prepare.is_empty(), "just turned on");
        assert!(at(&mut m, &s, noon + HOUR).prepare.is_empty());
        // The computer was off at 14:00.
        let d = at(&mut m, &s, noon + 7 * HOUR);
        assert_eq!(d.prepare.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a"]);
        m.prepared_ms = Some(noon + 7 * HOUR);
        assert!(at(&mut m, &s, noon + 8 * HOUR).prepare.is_empty());
        assert_eq!(at(&mut m, &s, noon + 26 * HOUR).prepare.len(), 1);
        assert!(at(&mut m, &s, noon).scan.is_empty(), "scans are off");
        s.scan_hours = 24;
        assert_eq!(at(&mut m, &s, noon).scan.len(), 2);
        // A summary needs somewhere to go, and comes on the next Monday.
        s.summary = true;
        assert!(!at(&mut m, &s, noon).summary && m.summed_ms.is_none());
        s.webhook.url = "https://example.com".into();
        assert!(!at(&mut m, &s, noon).summary && !at(&mut m, &s, noon + 4 * DAY).summary);
        assert!(at(&mut m, &s, noon + 6 * DAY).summary);
        assert!(due(&s, &mut m, &[], &|_| None, noon, 0).prepare.is_empty() && m.prepared_ms.is_none(), "turned off again");
    }

    #[test]
    fn a_summary_counts_the_week() {
        let p = project("a", Prepare::Off);
        let e = |at_ms, area, how| Event { at_ms, area, project: None, how, text: "x".into(), detail: String::new(), severity: None };
        let all = [e(100, Area::Servers, How::Failed), e(5, Area::Servers, How::Failed), e(100, Area::Packages, How::Done)];
        assert_eq!(summary(&[(&p, None)], &["A".into()], &all, 50), "No known vulnerabilities in 0 projects\n0 packages have updates\nReady to try: A\n1 server problem this week\n1 project was not scanned this week");
    }
}
