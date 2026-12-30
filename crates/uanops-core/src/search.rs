//! "Where do we have this?" across all projects, from what their last scans stored: by package or by vulnerability.
//! A project is only called not affected when its scan can tell. Everything else is unknown, with the reason.
use crate::packages::{Advisory, Fix, Scan, Severity, compare};
use serde::Serialize;
use std::collections::BTreeSet;

/// Scans of one round end at different times. Older by more than this, a scan may not have known the vulnerability.
const ROUND_MS: u64 = 24 * 3600 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing { Affected, Unknown, NotAffected }

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub project: String,
    pub standing: Standing,
    /// Which package, in which versions. Empty when it does not have it, or that is not known.
    pub copies: Vec<(String, String)>,
    /// What to do when it is affected; why it is not known when it is not.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Vulnerability {
    /// All numbers it goes by.
    pub ids: Vec<String>,
    pub title: String,
    pub severity: Severity,
    pub url: Option<String>,
    pub packages: Vec<String>,
    /// Affected ones first, then unknown ones.
    pub projects: Vec<Hit>,
    /// Scanned completely, and without any of the packages.
    pub without: usize,
}

/// Whether this is the number of a vulnerability and not the name of a package.
pub fn is_id(text: &str) -> bool {
    let t = text.trim().to_ascii_lowercase();
    // `cve-lite-cli` is a package.
    t.strip_prefix("cve-").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())) || t.strip_prefix("ghsa-").is_some_and(|r| !r.is_empty())
}

fn ids(a: &Advisory) -> impl Iterator<Item = &str> {
    a.id().into_iter().chain(a.cves.iter().map(String::as_str))
}

/// None when no scan reports it. That does not mean that no project is affected.
pub fn vulnerability(projects: &[(&str, Option<&Scan>)], id: &str) -> Option<Vulnerability> {
    let id = id.trim();
    let all = || projects.iter().filter_map(|(_, s)| *s).flat_map(|s| s.findings.iter().flat_map(move |f| f.advisories.iter().map(move |a| (s, f, a))));
    let named: Vec<&Advisory> = all().map(|x| x.2).filter(|a| ids(a).any(|i| i.eq_ignore_ascii_case(id))).collect();
    // One scan may know it by its GHSA number only, another by its CVE too.
    let meant = |a: &Advisory| named.iter().any(|n| std::ptr::eq(*n, a) || n.same(a));
    let seen: Vec<_> = all().filter(|(_, _, a)| meant(a)).collect();
    let worst = seen.iter().max_by_key(|x| x.2.severity)?.2;
    let packages: BTreeSet<&str> = seen.iter().map(|x| x.1.package.as_str()).collect();
    let bad: BTreeSet<(&str, &str)> = seen.iter().filter_map(|x| Some((x.1.package.as_str(), x.1.current.as_deref()?))).collect();
    let first = seen.iter().map(|x| x.0.scanned_ms).min()?;

    let (mut out, mut without) = (Vec::new(), 0);
    for (project, scan) in projects {
        let hit = |standing, copies, note: String| Hit { project: project.to_string(), standing, copies, note };
        let Some(scan) = scan else {
            out.push(hit(Standing::Unknown, Vec::new(), "Not scanned".into()));
            continue;
        };
        let mut copies: Vec<(String, String)> = scan.deps.iter().filter(|d| packages.contains(d.name.as_str())).map(|d| (d.name.clone(), d.version.clone().unwrap_or_default())).collect();
        copies.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| compare(&b.1, &a.1)).then_with(|| a.cmp(b)));
        copies.dedup();
        let here: Vec<_> = scan.findings.iter().filter(|f| f.advisories.iter().any(&meant)).collect();
        if !here.is_empty() {
            let mut fixes: Vec<String> = here.iter().map(|f| match &f.fix {
                Fix::None => "No fix yet".into(),
                Fix::Update { to } | Fix::Override { to } => format!("Fixed in {}", to.as_deref().unwrap_or("the latest version")),
                Fix::Parent { name, to } => format!("Fixed with {name} {to}"),
            }).collect();
            fixes.sort();
            fixes.dedup();
            // Of several copies, only those the scan means, when it says so.
            let current: BTreeSet<(&str, &str)> = here.iter().filter_map(|f| Some((f.package.as_str(), f.current.as_deref()?))).collect();
            if here.iter().all(|f| f.current.is_some()) {
                copies = current.into_iter().map(|(a, b)| (a.into(), b.into())).collect();
            }
            out.push(hit(Standing::Affected, copies, fixes.join(", ")));
        } else if copies.iter().any(|(n, v)| bad.contains(&(n.as_str(), v.as_str()))) {
            out.push(hit(Standing::Unknown, copies, "Has a version that is affected elsewhere. Scan it again".into()));
        } else if !scan.problems.is_empty() {
            out.push(hit(Standing::Unknown, copies, "Its scan is not complete".into()));
        } else if copies.is_empty() {
            without += 1;
        } else if copies.iter().any(|c| c.1.is_empty()) {
            out.push(hit(Standing::Unknown, copies, "Its version is not locked".into()));
        } else if scan.scanned_ms + ROUND_MS < first {
            out.push(hit(Standing::Unknown, copies, "Last scanned before this was found. Scan it again".into()));
        } else {
            out.push(hit(Standing::NotAffected, copies, String::new()));
        }
    }
    out.sort_by(|a, b| (a.standing, &a.project).cmp(&(b.standing, &b.project)));
    let mut names: Vec<String> = seen.iter().flat_map(|x| ids(x.2)).map(String::from).collect();
    names.sort();
    names.dedup();
    Some(Vulnerability { ids: names, title: worst.title.clone(), severity: worst.severity, url: worst.url.clone(), packages: packages.into_iter().map(String::from).collect(), projects: out, without })
}

/// The newest version of a package, as far as a scan asked. Only what a project asks for itself is looked up.
pub fn newest<'a>(scans: impl IntoIterator<Item = &'a Scan>, package: &str) -> Option<String> {
    let mut best: Option<&str> = None;
    for s in scans {
        let known = s.outdated.iter().find(|o| o.name == package).map(|o| o.latest.as_str())
            // Asked for, and nothing newer was found.
            .or_else(|| s.problems.is_empty().then(|| s.deps.iter().find(|d| d.name == package && d.range.is_some())?.version.as_deref()).flatten());
        if let Some(v) = known.filter(|v| best.is_none_or(|b| compare(v, b).is_gt())) {
            best = Some(v);
        }
    }
    best.map(String::from)
}

/// Projects whose last scan cannot say whether they have a package: never scanned, or not completely.
pub fn unknown<'a>(projects: &[(&'a str, Option<&Scan>)]) -> Vec<(&'a str, &'static str)> {
    projects.iter().filter_map(|(id, s)| match s {
        None => Some((*id, "Not scanned")),
        Some(s) if !s.problems.is_empty() => Some((*id, "Its scan is not complete")),
        _ => None,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::{Dep, Finding, Outdated, Size};

    fn scan(at_days: u64, version: &str, cves: Option<&[&str]>) -> Scan {
        let dep = Dep { name: "ws".into(), version: Some(version.into()), range: None, dev: false, members: vec![] };
        let findings = cves.map(|cves| Finding { package: "ws".into(), severity: Severity::High, current: Some(version.into()), fix: Fix::Update { to: Some("2.0.0".into()) }, breaking: false, direct: false, via: vec![], holders: vec![],
            advisories: vec![Advisory { title: "Bad".into(), severity: Severity::High, url: Some("https://github.com/advisories/GHSA-aaaa-bbbb-cccc".into()), cves: cves.iter().map(|c| c.to_string()).collect(), seen_by: vec![], likely: None, used: None, early: false }] });
        Scan { scanned_ms: at_days * ROUND_MS, deps: vec![dep], findings: findings.into_iter().collect(), ..Scan::default() }
    }

    #[test]
    fn says_who_is_affected_and_never_clean_without_knowing() {
        let bad = scan(10, "1.0.0", Some(&["CVE-2026-1"]));
        // Knows it by its other number only.
        let other = scan(10, "1.1.0", Some(&[]));
        let fixed = scan(10, "2.0.0", None);
        let old = scan(3, "1.5.0", None);
        let same = scan(10, "1.0.0", None);
        let mut partly = scan(10, "2.0.0", None);
        partly.problems.push("npm audit failed".into());
        let mut none = scan(10, "2.0.0", None);
        none.deps.clear();
        let all = [("bad", Some(&bad)), ("fixed", Some(&fixed)), ("never", None), ("none", Some(&none)), ("old", Some(&old)), ("other", Some(&other)), ("partly", Some(&partly)), ("same", Some(&same))];
        for id in ["cve-2026-1", " GHSA-AAAA-bbbb-cccc"] {
            let v = vulnerability(&all, id).unwrap();
            let who: Vec<_> = v.projects.iter().map(|h| (h.project.as_str(), h.standing)).collect();
            use Standing::*;
            assert_eq!(who, [("bad", Affected), ("other", Affected), ("never", Unknown), ("old", Unknown), ("partly", Unknown), ("same", Unknown), ("fixed", NotAffected)]);
            assert_eq!((v.without, v.projects[0].note.as_str(), v.ids.len()), (1, "Fixed in 2.0.0", 2));
        }
        assert_eq!(vulnerability(&all, "CVE-2026-11"), None);
        assert_eq!(unknown(&all).iter().map(|u| u.0).collect::<Vec<_>>(), ["never", "partly"]);
    }

    #[test]
    fn knows_the_newest_version_only_where_it_was_asked_for() {
        let mut a = scan(1, "1.0.0", None);
        assert_eq!(newest([&a], "ws"), None);
        a.deps[0].range = Some("^1.0.0".into());
        assert_eq!(newest([&a], "ws").as_deref(), Some("1.0.0"));
        let mut b = a.clone();
        b.outdated.push(Outdated { name: "ws".into(), current: Some("1.0.0".into()), latest: "10.0.0".into(), size: Size::Major, dev: false });
        assert_eq!(newest([&a, &b], "ws").as_deref(), Some("10.0.0"));
        assert!(is_id("cve-2026-1") && is_id("GHSA-a") && !is_id("cve-lite-cli") && !is_id("ws"));
    }
}
