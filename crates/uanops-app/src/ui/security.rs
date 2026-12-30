//! Vulnerabilities across every project, one row per problem.

use super::live::{ago, capital, count, method, notice, open, progress, severity_color};
use super::patch::Which;
use super::table::{cell, sort, th, words};
use super::*;
use crate::live::{gate_all, install_tool, scan};
use uanops_core::tools::{Fared, GATES, Hygiene, SCANNERS};
use uanops_core::packages::{Fix, Problem, Severity, Size, Update, compare};

struct Finding { level: usize, title: &'static str, package: &'static str, count: u32, projects: usize, fix: &'static str, seen_by: &'static str }
const LEVELS: [&str; 3] = ["Critical", "High", "Moderate"];
/// Counts add up to the dashboard's 47: 5 critical, 15 high, 27 moderate.
#[rustfmt::skip]
const FINDINGS: [Finding; 9] = [
    Finding { level: 0, title: "Login check can be bypassed in middleware", package: "next", count: 3, projects: 3, fix: "16.5.2", seen_by: "pnpm audit, Grype, CVE Lite" },
    Finding { level: 0, title: "Server requests to internal addresses", package: "next", count: 2, projects: 2, fix: "16.5.2", seen_by: "pnpm audit, Grype" },
    Finding { level: 1, title: "Crafted HTML can hang the parser", package: "parse5", count: 9, projects: 7, fix: "8.1.1", seen_by: "pnpm audit, CVE Lite" },
    Finding { level: 1, title: "Token accepted with the wrong algorithm", package: "hono", count: 4, projects: 4, fix: "4.9.9", seen_by: "pnpm audit, Grype, CVE Lite" },
    Finding { level: 1, title: "Path escape when serving static files", package: "hono", count: 2, projects: 2, fix: "4.9.9", seen_by: "Grype" },
    Finding { level: 2, title: "Slow pattern when parsing version ranges", package: "semver", count: 14, projects: 11, fix: "7.8.6", seen_by: "pnpm audit, Grype" },
    Finding { level: 2, title: "Dev server exposes files outside the project", package: "vite", count: 8, projects: 8, fix: "7.3.8", seen_by: "pnpm audit" },
    Finding { level: 2, title: "Dev server answers requests from any site", package: "vite", count: 4, projects: 3, fix: "7.3.8", seen_by: "CVE Lite" },
    Finding { level: 2, title: "Prototype pollution when reading a workbook", package: "xlsx", count: 1, projects: 1, fix: "", seen_by: "pnpm audit" },
];

pub fn view(s: &State, p: &Pal) -> El {
    let tone = |level: usize| if level == 0 { p.bad } else if level == 1 { p.warn } else { p.muted };
    let total = |k: usize| FINDINGS.iter().filter(|f| k == 0 || f.level + 1 == k).map(|f| f.count).sum::<u32>();
    let mut filters = row().gap(6.0);
    for k in 0..=3 {
        let name = if k == 0 { "All" } else { LEVELS[k - 1] };
        filters = filters.child(lively(row().key(format!("sev-{k}"))).h(26.0).px(11.0).gap(6.0).center().radius(13.0)
            .fill(if s.sev == k { p.tint } else { p.surface }).border(1.0, edge(p)).focusable(true).role("button").label(name)
            .on_press(move |s: &mut State| s.sev = k)
            .child(t(name, inter(13.0, 500.0), p.text)).child(t(total(k).to_string(), SMALL, p.muted)));
    }

    const W: [f32; 5] = [84.0, 78.0, 62.0, 62.0, 96.0];
    let mut table = panel("Vulnerabilities", "One row per problem, wherever it appears", p)
        .child(line(p).h(28.0).child(t("Severity", SMALL, p.muted).w(W[0])).child(t("Problem", SMALL, p.muted).grow(1.0))
            .child(t("Package", SMALL, p.muted).w(W[1])).child(right(W[2], t("Projects", SMALL, p.muted)))
            .child(right(W[3], t("Findings", SMALL, p.muted))).child(t("Fixed in", SMALL, p.muted).w(W[4])));
    for (i, f) in FINDINGS.iter().enumerate().filter(|(_, f)| s.sev == 0 || f.level + 1 == s.sev) {
        table = table.child(line(p).key(format!("find-{i}")).fill(if s.finding == i { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(f.title).on_press(move |s: &mut State| s.finding = i)
            .child(row().w(W[0]).child(chip(LEVELS[f.level].into(), tone(f.level))))
            .child(t(f.title, inter(13.5, 500.0), p.text).grow(1.0).shrink().truncate()).child(body(f.package, p.text).w(W[1]))
            .child(right(W[2], body(f.projects.to_string(), p.muted))).child(right(W[3], body(f.count.to_string(), p.muted)))
            .child(if f.fix.is_empty() { body("No fix yet", p.warn) } else { body(f.fix, p.text) }.w(W[4])));
    }

    let mut sources = panel("Where this comes from", "Last scan 1:48 PM", p);
    for (name, what, state, color) in [("pnpm audit", "Known vulnerabilities", "34 projects", p.text), ("Grype", "Known vulnerabilities, second opinion", "34 projects", p.text),
        ("CVE Lite", "Fix plans", "31 projects, 3 timed out", p.warn), ("Dependency health", "Used but not declared", "34 projects, 6 notes", p.text)] {
        sources = sources.child(line(p).child(t(name, inter(13.5, 500.0), p.text).w(130.0)).child(body(what, p.muted).grow(1.0).shrink().truncate()).child(body(state, color)));
    }
    let mut pins = panel("Overrides", "208 pinned versions", p);
    for (what, n, act) in [("No longer change anything", 204, "Remove"), ("Pinned to an exact version", 3, "Review"), ("Still needed", 1, "")] {
        let mut r = line(p).child(body(what, p.text).grow(1.0)).child(body(n.to_string(), p.muted));
        r = if act.is_empty() { r.child(el().w(50.0)) } else { r.child(right(50.0, link(format!("pin-{n}"), act, p))) };
        pins = pins.child(r);
    }
    pins = pins.child(line(p).child(body("Accepted risks", p.text).grow(1.0)).child(body("2, next expires 14 Jan", p.muted)));

    let f = &FINDINGS[s.finding];
    let hit: Vec<&App> = if f.package == "xlsx" { s.apps.iter().filter(|x| x.name == "Asset Desk").collect() }
        else if f.level == 0 { s.apps.iter().filter(|x| x.critical > 0).take(f.projects).collect() }
        else { s.apps.iter().filter(|x| x.high > 0).take(f.projects).collect() };
    let mut side = col().w(290.0).h_full().px(20.0).py(18.0).gap(14.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(row().child(chip(LEVELS[f.level].into(), tone(f.level))))
        .child(t(f.title, inter(18.0, 600.0), p.text).w(250.0).wrap())
        .child(facts(p, vec![("Package", f.package.into(), p.text), ("Fixed in", if f.fix.is_empty() { "No fix yet".into() } else { f.fix.into() }, if f.fix.is_empty() { p.warn } else { p.text }),
            ("First seen", if f.level == 0 { "Today".into() } else { "9 Dec".into() }, p.text)]))
        .child(col().gap(3.0).child(t("Found by", SMALL, p.muted)).child(body(f.seen_by, p.text)));
    let mut list = col().gap(7.0).child(t("Affected projects", SMALL, p.muted));
    for x in hit {
        list = list.child(row().gap(8.0).items_center().child(dot(x.on, p)).child(body(x.name.clone(), p.text)));
    }
    side = side.child(list).child(el().grow(1.0));
    side = if f.fix.is_empty() {
        side.child(body("Nothing to install yet. Accept the risk for a set time, or replace the package.", p.muted).w(250.0).wrap())
            .child(primary("s-accept", "Accept risk until a date").h(38.0))
    } else {
        side.child(primary("s-fix", &format!("Update {} in {} projects", f.package, f.projects)).h(38.0)).child(secondary("s-accept", "Accept risk", p).h(34.0))
    };
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0)
        .child(header("Security", "47 findings in 12 projects, 22 are clear", p)
            .child(secondary("s-export", "Export", p)).child(secondary("s-scan", "Scan again", p)))
        .child(filters).child(table)
        .child(row().gap(12.0).child(sources.w(0.0).grow(1.25)).child(pins.w(0.0).grow(1.0)));
    row().child(main).child(side)
}

// ---- over real projects ----

const BANDS: [(&str, Severity, Severity); 4] = [("Critical", Severity::Critical, Severity::Critical), ("High", Severity::High, Severity::High), ("Moderate", Severity::Moderate, Severity::Moderate), ("Low", Severity::Info, Severity::Low)];

/// The updates that would fix a problem, one for each project that has it.
fn fixes<'a>(s: &'a State, x: &'a Problem) -> impl Iterator<Item = &'a Update> {
    s.groups.iter().filter(|g| g.package == x.package).flat_map(|g| &g.updates).filter(|u| x.projects.contains(&u.project))
}

/// The highest version any of them needs.
fn to<'a>(s: &'a State, x: &'a Problem) -> Option<&'a str> {
    fixes(s, x).filter_map(|u| u.to.as_deref()).max_by(|a, b| compare(a, b))
}

pub fn real(s: &State, p: &Pal) -> El {
    let w = [84.0, if table::room(table::aside(340.0)) > 700.0 { 170.0 } else { 100.0 }, 62.0, 116.0];
    let within = |x: &Problem, k: usize| k == 0 || (BANDS[k - 1].1..=BANDS[k - 1].2).contains(&x.advisory.severity);
    let mut filters = row().gap(6.0);
    for k in 0..=BANDS.len() {
        let name = if k == 0 { "All" } else { BANDS[k - 1].0 };
        filters = filters.child(lively(row().key(format!("sev-{k}"))).h(26.0).px(11.0).gap(6.0).center().radius(13.0)
            .fill(if s.sev == k { p.tint } else { p.surface }).border(1.0, edge(p)).focusable(true).role("button").label(name)
            .on_press(move |s: &mut State| s.sev = k)
            .child(t(name, inter(13.0, 500.0), p.text)).child(t(s.problems.iter().filter(|x| within(x, k)).count().to_string(), SMALL, p.muted)));
    }

    let mut rows = col();
    let mut all: Vec<(usize, &Problem)> = s.problems.iter().enumerate().filter(|(_, x)| within(x, s.sev)).collect();
    sort(s, "security", &mut all, |c, (_, a), (_, b)| match c {
        0 => a.advisory.severity.cmp(&b.advisory.severity),
        1 => words(&a.title(), &b.title()),
        2 => words(&a.package, &b.package),
        3 => a.projects.len().cmp(&b.projects.len()),
        _ => compare(to(s, a).unwrap_or(""), to(s, b).unwrap_or("")),
    });
    for (i, x) in all {
        let (key, a) = (x.key(), &x.advisory);
        let stuck = fixes(s, x).filter(|u| u.fix == Some(Fix::None)).count();
        let to = to(s, x);
        let major = fixes(s, x).any(|u| u.size == Size::Major);
        let held = fixes(s, x).all(|u| !u.holders.is_empty());
        let (fix, tone) = match to {
            _ if stuck == x.projects.len() => ("No fix yet".to_string(), p.warn),
            Some(v) if held => (format!("{v}, held back"), p.warn),
            Some(v) if major => (format!("{v}, new major"), p.warn),
            Some(v) => (v.to_string(), p.text),
            None => ("Through its parent".into(), p.text),
        };
        rows = rows.child(line(p).key(format!("problem-{i}")).fill(if s.problem.as_ref() == Some(&key) { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(x.title()).on_press(move |s: &mut State| s.problem = Some(key.clone()))
            .children(cell(w[0], chip(capital(a.severity.word()), severity_color(a.severity, p))))
            .child(t(x.title(), inter(13.5, 500.0), p.text).w(0.0).grow(1.0).shrink().truncate()).children(cell(w[1], body(x.package.clone(), p.text).shrink().truncate()))
            .child(right(w[2], body(x.projects.len().to_string(), p.muted))).child(el().w(6.0)).children(cell(w[3], body(fix, tone).shrink().truncate())));
    }
    let checked = s.scans.values().flatten().filter(|c| c.problems.is_empty()).count();
    if s.problems.iter().all(|x| !within(x, s.sev)) {
        let text = if s.scans.is_empty() { if s.scanning.is_some() { "The first scan takes about a minute." } else { "Not scanned yet." } }
            else if !s.problems.is_empty() { "None of this severity." } else if checked < s.apps.len() { "None found, but not every project could be checked." } else { "No known vulnerabilities." };
        rows = rows.child(line(p).child(body(text, p.muted)));
    }
    let h = |c: usize, label: &'static str, down: bool| th(s, "security", c, label, down, p);
    let table = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(30.0).px(14.0).gap(12.0).items_center().children(cell(w[0], h(0, "Severity", true))).child(row().w(0.0).grow(1.0).shrink().child(h(1, "Problem", false))).children(cell(w[1], h(2, "Package", false)))
            .child(right(w[2], h(3, "Projects", true))).child(el().w(6.0)).children(cell(w[3], h(4, "Fixed in", false))))
        .child(table::rest(rows, table::narrow()));

    let hit = s.apps.iter().filter(|a| s.problems.iter().any(|x| x.projects.contains(&a.id))).count();
    let clear = s.scans.values().flatten().filter(|c| c.problems.is_empty() && c.findings.is_empty()).count();
    let note = if s.scans.is_empty() { String::new() } else { format!("{} in {}, {clear} clear", count(s.problems.len(), "problem", "problems"), count(hit, "project", "projects")) };
    let again = s.scanning.is_none().then(|| secondary("scan", if s.scans.is_empty() { "Scan" } else { "Scan again" }, p).on_press(|s: &mut State| scan(s, true)));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(header("Security", &note, p).children(safety::runs(s, (0..s.apps.len()).collect(), p)).children(again))
        .children(s.notice.iter().map(|_| notice(s, p))).children(progress(s, p));
    let below = (!s.scans.is_empty()).then(|| row().gap(12.0).items_start().child(coverage(s, p).w(0.0).grow(1.0)).child(overrides(s, p).w(0.0).grow(1.0)));
    // There is not room for all of it at once in a narrow window, so it scrolls as one.
    let main = if table::narrow() {
        main.child(col().key("problems").grow(1.0).h(0.0).scroll(ScrollSpec::default()).child(col().gap(12.0).pb(4.0).children(patch::overview(s, p)).child(filters).child(table).children(below)))
    } else {
        main.children(patch::overview(s, p)).child(filters).child(table).children(below)
    };
    table::beside(main, side(s, p), 280.0, p)
}

/// What was looked at, and what could not be: a project that was not checked must not pass for a clean one.
fn coverage(s: &State, p: &Pal) -> El {
    let oldest = s.scans.values().flatten().map(|c| c.scanned_ms).min();
    let mut out = panel("What was checked", &oldest.map_or(String::new(), |t| format!("Oldest scan {}", ago(t))), p);
    // In a narrow window what it does takes two lines.
    let tall = || row().min_h(34.0).px(14.0).py(6.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line);
    let tool_row = |name: String, does: &str, end: El| tall().child(t(name, inter(13.5, 500.0), p.text).w(84.0)).child(body(does, p.muted).w(0.0).grow(1.0).shrink().wrap()).child(end);
    for (tool, name) in [("npm", "npm audit"), ("pnpm", "pnpm audit"), ("yarn", "Yarn"), ("bun", "Bun")] {
        let n = s.scans.values().flatten().filter(|c| c.manager == tool).count();
        if n > 0 {
            out = out.child(tool_row(name.into(), "Vulnerabilities", body(count(n, "project", "projects"), p.text)));
        }
    }
    for tool in SCANNERS.iter().map(|t| t.about()) {
        let fared = |f: Fared| s.scans.values().flatten().filter(|c| c.tools.get(tool.id) == Some(&f)).count();
        let (ran, lacking) = (fared(Fared::Ran), fared(Fared::NotInstalled));
        let end = match s.busy.get(tool.id) {
            Some(doing) => body(*doing, p.muted),
            None if s.settings.off.contains(tool.id) => link(format!("off-{}", tool.id), "Off", p).on_press(|s: &mut State| s.page = PREFERENCES),
            None if lacking > 0 && s.scanning.is_none() => link(format!("install-{}", tool.id), "Install", p).on_press(move |s: &mut State| install_tool(s, tool)),
            None if lacking > 0 => body("Not installed", p.muted),
            None => body(count(ran, "project", "projects"), p.text),
        };
        out = out.child(tool_row(tool.name.into(), if lacking > 0 { tool.network } else { tool.does }, end));
    }
    for tool in GATES.iter().map(|g| g.about()) {
        let lacking = s.scans.values().flatten().any(|c| c.tools.get(tool.id) == Some(&Fared::NotInstalled));
        let on = s.apps.iter().filter(|x| x.project.as_ref().is_some_and(|p| p.gates.contains(tool.id))).count();
        let end = match s.busy.get(tool.id) {
            Some(doing) => body(*doing, p.muted),
            None if lacking && s.scanning.is_none() => link(format!("install-{}", tool.id), "Install", p).on_press(move |s: &mut State| install_tool(s, tool)),
            None if lacking => body("Not installed", p.muted),
            None if on < s.apps.len() => link(format!("all-{}", tool.id), "Turn on for all", p).on_press(move |s: &mut State| gate_all(s, tool.id, true)),
            None => body(count(on, "project", "projects"), p.text),
        };
        let warn = lacking && on > 0;
        let says = if warn { format!("Blocks installs in {}", count(on, "project", "projects")) } else if lacking { tool.network.into() } else if on == 0 { "Stops malware, off".into() } else if on < s.apps.len() { format!("Stops malware in {}", count(on, "project", "projects")) } else { tool.does.to_string() };
        out = out.child(tall().child(t(tool.name, inter(13.5, 500.0), p.text).w(84.0)).child(body(says, if warn { p.warn } else { p.muted }).w(0.0).grow(1.0).shrink().wrap()).child(end));
    }
    let old = s.apps.iter().filter(|x| !patch::stale_in(s, x).is_empty()).count();
    if old > 0 {
        out = out.child(line(p).key("old-installs").hover(p.muted.alpha(0.14)).focusable(true).role("button").label("Projects with outdated installs").on_press(|s: &mut State| { s.page = PATCHES; s.package = None; })
            .child(t("Installs", inter(13.5, 500.0), p.text).w(84.0)).child(body("Differ from the lockfile", p.warn).w(0.0).grow(1.0).shrink().truncate()).child(body(count(old, "project", "projects"), p.text)));
    }
    let bad: Vec<(usize, &App)> = s.apps.iter().enumerate().filter(|(_, x)| x.scan_problem.is_some()).collect();
    for (i, x) in bad.iter().take(3) {
        out = out.child(line(p).key(format!("unchecked-{i}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(x.name.clone()).on_press(open(*i, project::SAFETY))
            .child(t(x.name.clone(), inter(13.5, 500.0), p.text).w(84.0).truncate()).child(body(x.scan_problem.clone().unwrap_or_default(), p.warn).w(0.0).grow(1.0).shrink().truncate()));
    }
    let more = bad.len().saturating_sub(3);
    out.children((more > 0).then(|| line(p).child(body(format!("{more} more not fully checked"), p.warn))))
}

/// Everything one rule found, by project.
struct Rule<'a> {
    first: &'a Hygiene,
    hits: Vec<(usize, Vec<&'a Hygiene>)>,
}
impl Rule<'_> {
    fn count(&self) -> usize {
        self.hits.iter().map(|(_, h)| h.len()).sum()
    }
    fn worst(&self) -> Severity {
        self.hits.iter().flat_map(|(_, h)| h).map(|h| h.severity).max().unwrap()
    }
    fn key(&self) -> String {
        format!("rule {}", self.first.rule)
    }
    /// A remark in brackets is about one package, not about the rule.
    fn title(&self) -> &str {
        self.first.message.split(" (").next().unwrap()
    }
}
/// Worst first, then the most frequent.
fn rules(s: &State) -> Vec<Rule<'_>> {
    let mut out: Vec<Rule> = Vec::new();
    for (i, a) in s.apps.iter().enumerate() {
        for h in super::safety::notes(s, a, s.scans.get(&a.id).and_then(|r| r.as_ref().ok())) {
            let at = match out.iter().position(|r| r.first.rule == h.rule) {
                Some(at) => at,
                None => {
                    out.push(Rule { first: h, hits: vec![] });
                    out.len() - 1
                }
            };
            match out[at].hits.last_mut().filter(|(j, _)| *j == i) {
                Some((_, list)) => list.push(h),
                None => out[at].hits.push((i, vec![h])),
            }
        }
    }
    out.sort_by(|a, b| (b.worst(), b.count(), &a.first.rule).cmp(&(a.worst(), a.count(), &b.first.rule)));
    out
}

fn overrides(s: &State, p: &Pal) -> El {
    let all: Vec<_> = s.scans.values().flatten().flat_map(|c| &c.overrides).collect();
    let out = panel("Overrides", &count(all.len(), "forced version", "forced versions"), p);
    let says = |text: &str| row().px(14.0).py(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t(text.to_string(), SMALL, p.muted).w(0.0).grow(1.0).shrink().wrap());
    let looked = s.scans.values().flatten().any(|c| SCANNERS.iter().any(|t| c.tools.get(t.about().id) == Some(&Fared::Ran)));
    let rules = rules(s);
    if looked && rules.is_empty() {
        return out.child(says(if all.is_empty() { "No project forces a version." } else { "Nothing wrong with them." }));
    }
    if looked {
        let mut list = col();
        for r in &rules {
            let key = r.key();
            list = list.child(line(p).key(key.clone()).fill(if s.problem.as_ref() == Some(&key) { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
                .focusable(true).role("button").label(r.title().to_string()).on_press(move |s: &mut State| s.problem = Some(key.clone()))
                .child(t(r.first.rule.clone(), SMALL, p.muted).w(44.0)).child(body(r.title(), p.text).w(0.0).grow(1.0).shrink().truncate())
                .children((r.worst() >= Severity::High).then(|| chip(capital(r.worst().word()), severity_color(r.worst(), p))))
                .child(right(34.0, body(r.count().to_string(), p.muted))));
        }
        return out.child(col().max_h(34.0 * 4.5).scroll(ScrollSpec { stick_bottom: false }).child(list));
    }
    let quiet = all.iter().filter(|o| o.quiet).count();
    let split = |what: &str, n: usize| line(p).child(body(what, p.text).w(0.0).grow(1.0).shrink().truncate()).child(body(n.to_string(), p.muted));
    out.child(split("For a package that is vulnerable now", all.len() - quiet)).child(split("No known vulnerability now", quiet))
        .child(says(if s.settings.off.contains("cve-lite") { "An override without a vulnerability may be what fixed it. CVE Lite can tell, but it is off in Settings." } else { "An override without a vulnerability may be what fixed it. CVE Lite can tell." }))
}

fn rule(s: &State, r: &Rule, side: El, inner: f32, p: &Pal) -> El {
    let mut list = col();
    for (i, hits) in &r.hits {
        let mut names: Vec<&str> = hits.iter().map(|h| h.package.as_str()).collect();
        names.dedup();
        list = list.child(col().key(format!("in-{i}")).py(7.0).gap(2.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(s.apps[*i].name.clone()).on_press(open(*i, project::SAFETY))
            .child(row().gap(10.0).child(underlined(&s.apps[*i].name, inter(13.5, 500.0), p.text, p).grow(1.0).shrink().truncate()).child(t(hits.len().to_string(), SMALL, p.muted)))
            .child(t(names.join(", "), SMALL, p.muted).w(inner).wrap()));
    }
    let read = r.first.url.clone().map(|url| link("read".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
    side.child(row().child(chip(capital(r.worst().word()), severity_color(r.worst(), p)))).child(t(r.title().to_string(), inter(18.0, 600.0), p.text).w(inner).wrap())
        .child(facts(p, vec![("Rule", r.first.rule.clone(), p.text), ("Packages", r.count().to_string(), p.text)])).children(read)
        .child(t("Projects and packages", SMALL, p.muted)).child(table::rest(list, table::narrow()))
        .child(body("Found by CVE Lite. UanOps shows these and does not change overrides by itself.", p.muted).w(inner).wrap())
}

fn side(s: &State, p: &Pal) -> El {
    const INNER: f32 = 300.0;
    let side = col().w(INNER + 40.0).h_full().px(20.0).py(18.0).gap(14.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line);
    if let Some(r) = rules(s).iter().find(|r| s.problem.as_ref() == Some(&r.key())) {
        return rule(s, r, side, INNER, p);
    }
    let Some(x) = s.problems.iter().find(|x| s.problem.as_ref() == Some(&x.key())) else {
        return side.child(t("Nothing selected", inter(19.0, 600.0), p.text)).child(body("Select a problem to see which projects have it and how it is fixed.", p.muted).w(INNER).wrap())
            .child(el().grow(1.0)).children(patch::several(s, Which::Suggested, p));
    };
    let a = &x.advisory;
    let mut about = vec![("Package", x.package.clone(), p.text)];
    if let Some(id) = a.id() {
        about.push(("Advisory", id.into(), p.text));
    }
    about.extend(a.cves.iter().take(2).map(|c| ("CVE", c.clone(), p.text)));
    if let Some(n) = a.likely {
        about.push(("Attack within 30 days", format!("{:.1}% likely", n as f32 / 10.0), if n >= 100 { p.warn } else { p.text }));
    }
    if a.early {
        about.push(("New", "Not in OSV yet".into(), p.warn));
    }
    if !a.seen_by.is_empty() {
        about.push(("Found by", a.seen_by.join(", "), p.text));
    }
    let read = a.url.clone().map(|url| link("read".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
    let (mut list, mut rows) = (col(), Vec::new());
    for id in &x.projects {
        let Some(i) = s.apps.iter().position(|a| a.id == *id) else { continue };
        let u = fixes(s, x).find(|u| u.project == *id);
        let step = u.map_or(String::new(), |u| match (&u.from, &u.to) { (Some(f), Some(to)) => format!("{f} to {to}"), (Some(f), None) => f.clone(), (None, Some(to)) => format!("To {to}"), _ => String::new() });
        let how = u.map_or(String::new(), |u| if let Some(w) = u.held_why().filter(|_| !u.held) { w } else { [if u.size == Size::Major { "New major version".into() } else { String::new() }, method(u)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". ") });
        rows.push((s.apps[i].name.clone(), [step.clone(), how.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". ")));
        list = list.child(col().key(format!("in-{i}")).py(7.0).gap(2.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(s.apps[i].name.clone()).on_press(open(i, project::PACKAGES))
            .child(row().gap(10.0).child(underlined(&s.apps[i].name, inter(13.5, 500.0), p.text, p).grow(1.0).shrink().truncate()).child(t(step, SMALL, p.muted)))
            .children((!how.is_empty()).then(|| t(how, SMALL, p.muted).w(INNER).wrap()))
            .child(row().pt(2.0).children(safety::run_links(s, i, p))));
    }
    let text = super::copy::problem(x, &rows);
    let nothing = fixes(s, x).all(|u| u.fix == Some(Fix::None));
    side.child(row().child(chip(capital(a.severity.word()), severity_color(a.severity, p)))).child(t(x.title(), inter(18.0, 600.0), p.text).w(INNER).wrap())
        .child(facts(p, about)).child(row().gap(16.0).items_center().children(read).child(copy("cp-problem", s, "Copy", "Copy this vulnerability and its projects", p, move |_| text.clone())))
        .child(t("Affected projects", SMALL, p.muted)).child(table::rest(list, table::narrow()))
        .children(if nothing { Some(body("There is no fixed version yet.", p.muted).w(INNER).wrap()) } else { patch::several(s, Which::Vulnerable(x.package.clone()), p) })
}
