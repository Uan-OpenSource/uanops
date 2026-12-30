//! One project's Security tab: what each tool found in it, and a tool that looks at it by itself.
use uanops_core::packages::{Advisory, Finding, Fix, Problem, Scan, Severity, Size, Update};
use uanops_core::alarms::{self, Mark, sorted};
use uanops_core::control::Setting;
use uanops_core::tools::{About, Fared, Hygiene, Paper, SCANNERS};
use super::live::{ago, capital, count, method, severity_color};
use super::project::{PACKAGES, scroll};
use super::table::{cell, sort, th, words};
use super::*;
use super::patch::{blocked, fix, plain_fixes};
use uanops_core::record::Entry;
use crate::live::{install_tool, mend, set, read_record, save_paper, scan_tool, show_record};

/// In a few words, what a tool found.
pub fn found(scan: &Scan, marks: &[Mark], tool: &About) -> String {
    let (bad, notes) = (scan.found_in(tool.name), sorted(&scan.hygiene, marks).0.len());
    let bad = if bad == 0 { "no vulnerable packages".into() } else { count(bad, "vulnerable package", "vulnerable packages") };
    if scan.tools.get(tool.id) == Some(&Fared::Nothing) { "nothing it can look at".into() } else if notes == 0 { bad } else { format!("{bad}, {}", count(notes, "override note", "override notes")) }
}

/// What the person called a false alarm in this project.
fn marks(x: &App) -> &[Mark] {
    x.project.as_ref().map_or(&[], |p| &p.false_alarms)
}
/// What was said about overrides, unless the tool that says it was turned off since. Apart from that, the false alarms.
#[allow(clippy::type_complexity)]
fn told<'a>(s: &State, x: &'a App, scan: Option<&'a Scan>) -> (Vec<&'a Hygiene>, Vec<(&'a Hygiene, &'a Mark)>) {
    scan.filter(|_| keeper(s).is_some()).map_or_else(Default::default, |c| sorted(&c.hygiene, marks(x)))
}
/// What counts of that.
pub(super) fn notes<'a>(s: &State, x: &'a App, scan: Option<&'a Scan>) -> Vec<&'a Hygiene> {
    told(s, x, scan).0
}

/// Whether a tool that judges overrides did so here.
pub(super) fn looked_over(s: &State, scan: &Scan) -> bool {
    keeper(s).is_some_and(|t| scan.tools.get(t.id) == Some(&Fared::Ran))
}

fn scan_of<'a>(s: &'a State, x: &App) -> Option<&'a Scan> {
    s.scans.get(&x.id).and_then(|r| r.as_ref().ok())
}

/// A button for each scanner: it looks at these projects, or is installed first. Grey while something is being scanned.
pub(super) fn runs(s: &State, picked: Vec<usize>, p: &Pal) -> Vec<El> {
    let lacks = |t: &About| picked.iter().any(|i| scan_of(s, &s.apps[*i]).is_some_and(|c| c.tools.get(t.id) == Some(&Fared::NotInstalled)));
    SCANNERS.iter().map(|t| t.about()).filter(|t| !s.settings.off.contains(t.id)).map(|t| {
        let (lacks, busy) = (lacks(t), s.scanning.is_some() || s.busy.contains_key(t.id));
        // What it does first, with what second: not everyone knows the tool by name.
        let name = if lacks { "Install" } else if busy { "Checking" } else { "Check security" };
        let e = button(&format!("run-{}", t.id), name, inter(13.5, 500.0), if busy { p.muted } else { p.text }, p.surface, 6.0).border(1.0, edge(p)).hover_border(p.muted)
            .gap(7.0).label(format!("{name} with {}", t.name)).child(super::t(t.name, SMALL, p.muted));
        let picked = picked.clone();
        if busy { gray(e) } else { e.on_press(move |s: &mut State| if lacks { install_tool(s, t) } else { scan_tool(s, &picked, t) }) }
    }).collect()
}
/// The same for one project in a list.
pub(super) fn run_links(s: &State, i: usize, p: &Pal) -> Vec<El> {
    let ran = |t: &About| scan_of(s, &s.apps[i]).is_some_and(|c| !matches!(c.tools.get(t.id), None | Some(Fared::NotInstalled | Fared::Off)));
    let all = SCANNERS.iter().map(|t| t.about()).filter(|t| s.scanning.is_none() && !s.settings.off.contains(t.id) && ran(t));
    all.map(|t| link(format!("run-{}-{i}", t.id), "Check again", p).label(format!("Check {} again with {}", s.apps[i].name, t.name)).on_press(move |s: &mut State| scan_tool(s, &[i], t))).collect()
}

/// Beside the list of projects: how safe this one is, and the button that looks again.
pub(super) fn brief(s: &State, i: usize, p: &Pal) -> El {
    let x = &s.apps[i];
    let scan = scan_of(s, x);
    let (says, tone) = match scan {
        _ if s.scanning_now.contains(&x.id) => ("Checking now".to_string(), p.muted),
        None => ("Not checked yet".into(), p.warn),
        Some(c) if x.fix() == 0 && !c.problems.is_empty() => ("Not everything could be checked".into(), p.warn),
        Some(_) if x.fix() == 0 => ("No known vulnerabilities".into(), p.good),
        Some(_) => (count(x.fix() as usize, "vulnerable package", "vulnerable packages"), x.risk_color(p)),
    };
    let when = scan.map(|c| SCANNERS.iter().map(|t| c.looked_ms(t.about().id)).max().unwrap_or(c.scanned_ms));
    col().gap(10.0)
        .child(row().items_center().child(t("Security", STRONG, p.text).grow(1.0)).children(when.map(|at| t(format!("Checked {}", ago(at)), SMALL, p.muted))))
        .child(row().gap(8.0).items_start().child(body(says, tone).w(0.0).grow(1.0).shrink().wrap()).children(scan.map(|_| link("see-security".into(), "Details", p).on_press(super::live::open(i, super::project::SAFETY)))))
        .children(runs(s, vec![i], p)).children(fix_button(s, i))
}

/// Installs the fixes that need no decision.
fn fix_button(s: &State, i: usize) -> Option<El> {
    let x = &s.apps[i];
    let n = plain_fixes(s, &x.id).count();
    (n > 0 && blocked(s, x).is_none()).then(|| primary("fix-packages", &format!("Fix {}", count(n, "package", "packages"))).on_press(move |s: &mut State| fix(s, i, None)))
}
/// Under a list: what can be done about it, and the button.
pub(super) fn foot(text: String, end: Option<El>, p: &Pal) -> El {
    row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(text, p.muted).w(0.0).grow(1.0).wrap()).children(end)
}
/// The tool that wrote the notes about overrides, when it can also fix them and is not turned off.
fn mender(s: &State, scan: Option<&Scan>) -> Option<&'static About> {
    SCANNERS.iter().filter(|t| t.mends()).map(|t| t.about()).find(|t| !s.settings.off.contains(t.id) && scan.is_some_and(|c| c.tools.get(t.id) == Some(&Fared::Ran)))
}

pub(super) fn view(s: &State, x: &App, p: &Pal) -> El {
    let main = if s.open.recorded && let Some(t) = keeper(s) {
        record(s, Some(t), "", p).h_full()
    } else {
        // Each as high as what is in it. Together too high, both scroll.
        col().w(0.0).grow(1.0).shrink().h_full().gap(12.0).child(table(s, x, p)).child(overrides(s, x, p).min_h(200.0).grow(1.0))
    };
    if table::narrow() {
        return scroll(col().gap(12.0).child(if s.open.recorded { main.h(420.0).min_h(420.0) } else { col().gap(12.0).child(table(s, x, p)).child(overrides(s, x, p)) }).child(looked(s, x, p)));
    }
    row().gap(12.0).items_start().child(main).child(col().w(340.0).h_full().gap(12.0).child(looked(s, x, p)))
}

fn table(s: &State, x: &App, p: &Pal) -> El {
    let w = [84.0, if table::room(table::aside(352.0)) > 700.0 { 150.0 } else { 110.0 }, 116.0];
    let scan = scan_of(s, x);
    let mut all: Vec<(&Finding, &Advisory)> = scan.iter().flat_map(|c| &c.findings).flat_map(|f| f.advisories.iter().map(move |a| (f, a))).collect();
    all.sort_by(|a, b| (b.1.severity, &a.0.package).cmp(&(a.1.severity, &b.0.package)));
    sort(s, "safety", &mut all, |c, a, b| match c {
        0 => a.1.severity.cmp(&b.1.severity),
        1 => words(&a.1.title, &b.1.title),
        2 => words(&a.0.package, &b.0.package),
        _ => words(&fixed(s, x, a.0).0, &fixed(s, x, b.0).0),
    });
    let mut rows = col();
    if s.scanning_now.contains(&x.id) {
        rows = rows.child(line(p).key("scanning").child(spinner(p)).child(body("Scanning this project", p.text)));
    } else if all.is_empty() {
        rows = rows.child(line(p).child(body(match scan {
            None if x.scan_problem.is_some() => "Could not be scanned.",
            None => "Not scanned yet.",
            Some(c) if !c.problems.is_empty() => "None found, but not everything could be checked.",
            Some(_) => "No known vulnerabilities.",
        }, p.muted)));
    }
    let many = all.len();
    // Its title, the headings, a few rows and the foot stay in view beside a long list of overrides.
    let low = 66.0 + 34.0 * many.clamp(1, 3) as f32 + if many > 0 { 62.0 } else { 0.0 };
    for (n, (f, a)) in all.into_iter().enumerate() {
        let one = Problem { package: f.package.clone(), advisory: a.clone(), projects: vec![] };
        let (key, on) = (one.key(), s.problem.as_ref() == Some(&one.key()));
        let (fix, tone) = fixed(s, x, f);
        rows = rows.child(line(p).key(format!("found-{n}")).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(one.title()).on_press(move |s: &mut State| s.problem = if on { None } else { Some(key.clone()) })
            .children(cell(w[0], chip(capital(a.severity.word()), severity_color(a.severity, p))))
            .child(t(one.title(), inter(13.5, 500.0), p.text).w(0.0).grow(1.0).shrink().truncate())
            .children(a.early.then(|| chip("New".into(), p.warn)))
            .child(body(format!("{} {}", f.package, f.current.as_deref().unwrap_or("")), p.text).w(w[1]).min_w(w[1]).truncate())
            .child(body(fix, if tone { p.warn } else { p.text }).w(w[2]).min_w(w[2]).truncate()))
            .children(on.then(|| more(s, x, f, &one, p)));
    }
    let h = |c: usize, label: &'static str, down: bool| th(s, "safety", c, label, down, p);
    panel("Vulnerabilities", &if many > 0 { many.to_string() } else { String::new() }, p).shrink().min_h(low)
        .children(super::live::incomplete(s, x, p))
        .child(row().h(28.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).children(cell(w[0], h(0, "Severity", true))).child(row().w(0.0).grow(1.0).shrink().child(h(1, "Problem", false)))
            .children(cell(w[1], h(2, "Package", false))).children(cell(w[2], h(3, "Fixed in", false))))
        .child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
        .children((many > 0).then(|| mending(s, x, p)))
}
/// What can be fixed right here, and what needs a decision first.
fn mending(s: &State, x: &App, p: &Pal) -> El {
    let (all, plain) = (x.fix() as usize, plain_fixes(s, &x.id).count());
    let choose = || link("to-packages".into(), "See Packages", p).on_press(|s: &mut State| s.tab = PACKAGES);
    if let Some(why) = blocked(s, x).filter(|_| plain > 0) {
        return foot(format!("{} can be fixed. {why}", count(plain, "package", "packages")), None, p);
    }
    let rest = all.saturating_sub(plain);
    let left = format!("{} no simple fix: a new major version, held back, too new, on hold or none yet.", if rest == 1 { "1 package has".into() } else { format!("{rest} packages have") });
    if plain == 0 {
        return foot(left, Some(choose()), p);
    }
    let does = "Installs the safe versions and runs your checks before and after. Nothing is committed.";
    foot(if rest > 0 { format!("{does} {left}") } else { does.into() }, fix_button(s, s.sel), p)
}

fn update<'a>(s: &'a State, x: &App, f: &Finding) -> Option<&'a Update> {
    s.groups.iter().filter(|g| g.package == f.package).flat_map(|g| &g.updates).find(|u| u.project == x.id)
}

/// The version that fixes it, and whether there is a catch.
fn fixed(s: &State, x: &App, f: &Finding) -> (String, bool) {
    let u = update(s, x, f);
    match (&f.fix, u.and_then(|u| u.to.clone())) {
        (Fix::None, _) => ("No fix yet".into(), true),
        (_, Some(v)) if u.is_some_and(|u| !u.holders.is_empty()) => (format!("{v}, held back"), true),
        (_, Some(v)) if u.is_some_and(|u| u.size == Size::Major) => (format!("{v}, new major"), true),
        (_, Some(v)) => (v, false),
        (Fix::Parent { name, .. }, None) => (format!("Through {name}"), false),
        (_, None) => ("The latest".into(), false),
    }
}

/// Below the row that is open: where it comes from, and what to do.
fn more(s: &State, x: &App, f: &Finding, one: &Problem, p: &Pal) -> El {
    let a = &one.advisory;
    let mut says = Vec::new();
    if a.early {
        // Its title is a whole sentence, which the row cuts off.
        says.push(("About", one.title()));
        says.push(("New", "Published as a CVE, but not in the OSV database yet. Other tools may not know it.".to_string()));
    }
    if f.direct {
        says.push(("Comes in", "Asked for by this project".to_string()));
    } else if !f.via.is_empty() {
        says.push(("Comes in", format!("Through {}", f.via.iter().filter(|v| **v != f.package).cloned().collect::<Vec<_>>().join(", then "))));
    }
    let how = update(s, x, f).map_or(String::new(), |u| u.held_why().filter(|_| !u.held).unwrap_or_else(|| method(u)));
    if !how.is_empty() {
        says.push(("Fix", how));
    }
    says.push(("Found by", a.seen_by.join(", ")));
    let ids: Vec<&str> = a.id().into_iter().chain(a.cves.iter().map(String::as_str)).collect();
    if !ids.is_empty() {
        says.push(("Known as", ids.join(", ")));
    }
    if let Some(files) = &a.used {
        says.push(("Used in", match &files[..] {
            [] => "No file of this project that CVE Lite found. A config file or script may still use it.".into(),
            [a, b, c, rest @ ..] if !rest.is_empty() => format!("{a}, {b}, {c} and {} more", rest.len()),
            all => all.join(", "),
        }));
    }
    if let Some(n) = a.likely {
        says.push(("Attacks", format!("{:.1}% likely within 30 days", n as f32 / 10.0)));
    }
    let read = a.url.clone().map(|url| link("read".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
    let i = s.sel;
    let name = f.package.clone();
    let now = (blocked(s, x).is_none() && plain_fixes(s, &x.id).any(|u| u.package == f.package)).then(|| link("fix-one".into(), "Fix this", p).on_press(move |s: &mut State| fix(s, i, Some(&name))));
    let text = super::copy::finding(x, f, says.iter().find(|w| w.0 == "Fix").map_or("", |w| &w.1));
    let give = copy("cp-finding", s, "Copy", "Copy this vulnerability", p, move |_| text.clone());
    let act = (f.fix != Fix::None).then(|| link("to-packages".into(), "Go to its update", p).on_press(|s: &mut State| s.tab = PACKAGES));
    col().px(14.0).pt(2.0).pb(11.0).gap(5.0).fill(p.tint)
        .children(says.into_iter().map(|(what, text)| row().gap(12.0).items_start().child(body(what, p.muted).w(84.0)).child(body(text, p.text).w(0.0).grow(1.0).wrap())))
        .child(row().pl(96.0).pt(3.0).gap(16.0).items_center().children(now).children(act).children(read).child(give))
}

/// Which tools looked at this project, when, and what they said.
fn looked(s: &State, x: &App, p: &Pal) -> El {
    let scan = scan_of(s, x);
    let mut out = panel("What looked at it", "", p);
    let part = |name: &str, at: Option<u64>, says: String, tone: Color, end: Option<El>| row().px(14.0).py(9.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(col().w(0.0).grow(1.0).gap(2.0).child(row().child(t(name.to_string(), inter(13.5, 500.0), p.text).grow(1.0)).children(at.map(|at| t(ago(at), SMALL, p.muted)))).child(body(says, tone).wrap())).children(end);
    if let Some(c) = scan {
        let name = match c.manager.as_str() { "yarn" => "Yarn".into(), "bun" => "Bun".into(), m => format!("{m} audit") };
        let n = c.found_in(&format!("{} audit", c.manager));
        // Its failures carry its name, those of the other tools theirs.
        let failed = c.problems.iter().any(|e| e.contains("audit"));
        let says = if failed { "Could not check everything".to_string() } else if n == 0 { "No vulnerable packages".into() } else { count(n, "vulnerable package", "vulnerable packages") };
        out = out.child(part(&name, Some(c.scanned_ms), says, if failed { p.warn } else { p.muted }, None));
    }
    for tool in SCANNERS.iter().map(|t| t.about()) {
        let (says, tone, end) = match (s.busy.get(tool.id), scan.and_then(|c| Some((c, *c.tools.get(tool.id)?)))) {
            (Some(doing), _) => (doing.to_string(), p.muted, None),
            _ if s.settings.off.contains(tool.id) => ("Off".into(), p.muted, Some(link(format!("off-{}", tool.id), "Settings", p).on_press(|s: &mut State| s.page = PREFERENCES))),
            (_, Some((_, Fared::NotInstalled))) => (format!("Not installed. {}", tool.network), p.warn, s.scanning.is_none().then(|| link(format!("install-{}", tool.id), "Install", p).on_press(move |s: &mut State| install_tool(s, tool)))),
            (_, Some((_, Fared::Failed))) => ("Did not finish".into(), p.warn, None),
            (_, Some((c, Fared::Ran | Fared::Nothing))) => {
                let old = c.base.is_some_and(|b| c.looked_ms(tool.id).saturating_sub(b) > uanops_core::tools::BASE_OLD_MS);
                let went = match c.base { Some(b) => format!(". Went by the database on this computer, from {}", ago(b)), None if !c.server.is_empty() => format!(". Asked {}", c.server.trim_start_matches("https://")), None => String::new() };
                (format!("{}{went}", capital(&found(c, marks(x), tool))), if old { p.warn } else { p.muted }, None)
            }
            _ => ("Has not looked yet".into(), p.muted, None),
        };
        let at = scan.filter(|c| end.is_none() && matches!(c.tools.get(tool.id), Some(Fared::Ran | Fared::Nothing | Fared::Failed))).map(|c| c.looked_ms(tool.id));
        let on = s.open.recorded;
        let end = end.or_else(|| keeper(s).filter(|t| t.id == tool.id && at.is_some()).map(|_| link("record".into(), if on { "Close log" } else { "Change log" }, p)
            .on_press(move |s: &mut State| { s.open.recorded = !on; if !on { read_record(s); } })));
        out = out.child(part(tool.name, at, says, tone, end));
    }
    out.children(scan.filter(|c| c.tools.get("cve-lite") == Some(&Fared::Ran)).map(|_| papers(s, p)))
}
/// What CVE Lite can write down for others.
fn papers(s: &State, p: &Pal) -> El {
    let i = s.sel;
    let each = Paper::ALL.into_iter().map(|w| {
        let e = link(format!("paper-{}", w.id()), if s.plugins.saving == Some(w) { "Saving" } else { w.name() }, p);
        if s.plugins.saving.is_some() { gray(e) } else { e.on_press(move |s: &mut State| save_paper(s, i, w)) }
    });
    col().px(14.0).py(10.0).gap(7.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(t("Save a report", inter(13.5, 500.0), p.text)).child(row().gap(8.0).items_center().children(each))
}

/// The tool that keeps a record, unless it is turned off.
fn keeper(s: &State) -> Option<&'static About> {
    SCANNERS.iter().filter(|t| t.mends()).map(|t| t.about()).find(|t| !s.settings.off.contains(t.id))
}
/// What was changed, by UanOps and by a tool that fixes things, or everything the tool saw too.
pub(super) fn record(s: &State, tool: Option<&'static About>, find: &str, p: &Pal) -> El {
    const MOST: usize = 300;
    let all: &[Entry] = match &s.open.record { Some(Ok(all)) => all, _ => &[] };
    let these: Vec<&Entry> = all.iter().filter(|e| e.change || s.open.everything)
        .filter(|e| { let f = find.trim().to_lowercase(); f.is_empty() || [&e.what, &e.package, &e.detail].iter().any(|t| t.to_lowercase().contains(&f)) }).collect();
    let mut rows = col();
    for (n, e) in these.iter().take(MOST).enumerate() {
        // Whole, however long: which check failed may come last.
        rows = rows.child(row().min_h(32.0).px(14.0).py(6.0).gap(12.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line).key(format!("record-{n}")).child(body(ago(e.at_ms), p.muted).w(84.0).truncate())
            .child(t(e.what.clone(), inter(13.5, 500.0), if e.bad { p.warn } else { p.text }).w(150.0).truncate())
            .child(body(e.package.clone(), p.text).w(130.0).truncate()).child(body(e.detail.clone(), p.muted).w(0.0).grow(1.0).shrink().wrap()));
    }
    if these.is_empty() {
        rows = rows.child(line(p).child(match &s.open.record {
            None => body("Reading", p.muted),
            Some(Err(e)) => body(e.clone(), p.bad),
            Some(Ok(all)) if all.is_empty() => body("Nothing yet. Updates, commits and what is undone appear here.", p.muted),
            Some(Ok(_)) if !find.trim().is_empty() => body("Nothing with that in it.", p.muted),
            Some(Ok(_)) => body("Nothing was changed yet.", p.muted),
        }));
    } else if these.len() > MOST {
        rows = rows.child(line(p).child(body(format!("{} older entries are in the file.", these.len() - MOST), p.muted)));
    }
    let more = s.open.everything;
    panel("Changes", tool.map_or("", |t| t.name), p).min_h(0.0).grow(1.0).shrink()
        .child(col().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).scroll(ScrollSpec { stick_bottom: false }).child(rows))
        .child(foot(if tool.is_some() || all.iter().any(|e| !e.change) { "What UanOps changed, and what security tools recorded." } else { "What UanOps changed." }.to_string(), Some(row().gap(16.0)
            .child(link("record-all".into(), if more { "Changes only" } else { "Show checks too" }, p).on_press(move |s: &mut State| s.open.everything = !more))
            .children(tool.map(|tool| link("record-file".into(), "Open its folder", p).on_press(move |s: &mut State| show_record(s, tool))))), p))
}

/// What is said about the versions this project forces, by rule.
fn overrides(s: &State, x: &App, p: &Pal) -> El {
    let scan = scan_of(s, x);
    let forced = scan.map_or(0, |c| c.overrides.len());
    let mut rules: Vec<(&Hygiene, Vec<&Hygiene>)> = Vec::new();
    let (counted, not) = told(s, x, scan);
    let tried = needed::written(s, x);
    let all = (!counted.is_empty() || !tried.is_empty()).then(|| {
        let text = super::copy::overrides(x, scan, &counted, &tried);
        copy("cp-overrides", s, "Copy all", "Copy everything about the overrides", p, move |_| text.clone())
    });
    let out = panel_with("Overrides and upkeep", &count(forced, "forced version", "forced versions"), all, p).min_h(0.0).shrink();
    let fixable = counted.iter().filter(|h| h.mend.is_some()).count();
    for h in counted {
        match rules.iter_mut().find(|(first, _)| first.rule == h.rule) {
            Some((_, all)) => all.push(h),
            None => rules.push((h, vec![h])),
        }
    }
    let worst = |all: &[&Hygiene]| all.iter().map(|h| h.severity).max().unwrap_or(Severity::Info);
    rules.sort_by(|a, b| (worst(&b.1), &a.0.rule).cmp(&(worst(&a.1), &b.0.rule)));
    if rules.is_empty() && not.is_empty() {
        let ran = SCANNERS.iter().any(|t| !s.settings.off.contains(t.about().id) && scan.is_some_and(|c| c.tools.get(t.about().id) == Some(&Fared::Ran)));
        let said = line(p).child(body(if ran && forced == 0 { "None." } else if ran { "Nothing wrong with them." } else { "Not checked by a security tool." }, p.muted));
        return out.children(needed::bar(s, x, forced, p)).child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(needed::answers(s, x, p)).child(said));
    }
    let tool = mender(s, scan).filter(|_| fixable > 0);
    let i = s.sel;
    let end = tool.map(|t| {
        let n = fixable;
        match blocked(s, x) {
            Some(why) => foot(format!("UanOps can fix {n}. {why}"), None, p),
            None => foot(format!("UanOps can fix {n}. Your checks run before and after."), Some(secondary("fix-overrides", &format!("Fix {n}"), p).on_press(move |s: &mut State| repair(s, i, t, None))), p),
        }
    });
    let mut list = col();
    for (first, all) in rules {
        let key = format!("rule {}", first.rule);
        let on = s.problem.as_ref() == Some(&key);
        let mut names: Vec<&str> = all.iter().map(|h| h.package.as_str()).collect();
        names.dedup();
        let text = super::copy::overrides(x, scan, &all, "");
        // A remark in brackets is about one package, not about the rule.
        let title = first.message.split(" (").next().unwrap_or_default().to_string();
        list = list.child(col().key(key.clone()).px(14.0).py(9.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(title.clone()).on_press(move |s: &mut State| s.problem = if on { None } else { Some(key.clone()) })
            .child(row().gap(12.0).items_start().children(cell(84.0, chip(capital(worst(&all).word()), severity_color(worst(&all), p))))
                .child(col().w(0.0).grow(1.0).shrink().gap(3.0).child(t(title, inter(13.5, 500.0), p.text).w_full().wrap()).child(t(names.join(", "), SMALL, p.muted).w_full().wrap()))
                .child(t(first.rule.clone(), SMALL, p.muted))));
        if on {
            let read = first.url.clone().map(|url| link("read-rule".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
            let n = all.iter().filter(|h| h.mend.is_some()).count();
            let rule = first.rule.clone();
            let only = tool.filter(|_| n > 0 && blocked(s, x).is_none()).map(|t| link("fix-rule".into(), &format!("Fix {}", if n == 1 { "this one".into() } else { format!("these {n}") }), p).on_press(move |s: &mut State| repair(s, i, t, Some(rule.clone()))));
            let again = (n == 0 && all.iter().any(|h| h.reinstall) && blocked(s, x).is_none()).then(|| link("fix-reinstall".into(), "Reinstall packages", p).on_press(move |s: &mut State| { s.tab = PACKAGES; crate::live::reinstall(s, i) }));
            // Never leave a person looking for a button that is not there.
            let why = if n > 0 || again.is_some() || all.iter().all(|h| h.evidence.as_ref().is_some_and(|e| e.proven)) { None } else { blocked(s, x).filter(|_| all.iter().any(|h| h.mend.is_some() || h.reinstall)).or(Some("There is no button for this one, because it needs a choice only you can make.")) };
            list = list.child(col().pl(110.0).pr(14.0).pb(11.0).gap(8.0).fill(p.tint).children(all.iter().filter(|h| !h.details.is_empty()).map(|h| body(h.details.clone(), p.text).w_full().wrap()))
                .children(all.iter().filter_map(|h| Some(t(format!("Fix for {}: {}", h.package, h.mend.as_ref()?), SMALL, p.muted).w_full().wrap()))).children(why.map(|w| t(w, SMALL, p.muted).w_full().wrap()))
                // Above what can be called a false alarm: below, they would slide under "Mark it" as its form opens, and take a quick press.
                .child(row().gap(16.0).children(only).children(again).child(copy("cp-override", s, "Copy", "Copy what this rule found", p, move |_| text.clone())).children(read)).children(all.iter().filter_map(|h| doubt(s, i, h, p))));
        }
    }
    if !not.is_empty() {
        list = list.child(row().px(14.0).py(8.0).gap(8.0).fill(p.page).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t("False alarms", inter(13.0, 600.0), p.text)).child(t(not.len().to_string(), SMALL, p.muted)));
        for (h, m) in not {
            let (rule, package, key) = (m.rule.clone(), m.package.clone(), m.key.clone());
            list = list.child(col().px(14.0).py(9.0).gap(5.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                .child(t(format!("{}, {}", m.rule, m.key), SMALL, p.muted).w_full().wrap())
                .children((!m.reason.is_empty()).then(|| body(m.reason.clone(), p.text).w_full().wrap()))
                .children(alarms::report(h, &m.reason).map(|r| report(s, h, r, p)))
                .child(row().child(link(format!("real-{}", id(h)), "Count it again", p).on_press(move |s: &mut State| set(s, i, Setting::RealAlarm(rule.clone(), package.clone(), key.clone()))))));
        }
    }
    // The buttons above the list: it grows and shrinks, and would move them.
    out.children(end).children(needed::bar(s, x, forced, p)).child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(needed::answers(s, x, p)).child(list))
}
/// One finding, also when a package has more overrides.
fn id(h: &Hygiene) -> String {
    format!("{} {}", h.rule, h.evidence.as_ref().map_or(&h.package, |e| &e.key))
}
/// What speaks for and against a finding, and the way to call it a false alarm.
fn doubt(s: &State, i: usize, h: &Hygiene, p: &Pal) -> Option<El> {
    let e = h.evidence.as_ref()?;
    let key = id(h);
    let small = |x: String| t(x, SMALL, p.muted).w_full().wrap();
    let mut out = col().gap(6.0).child(small(format!("{} is forced to {}. In the lockfile: {}.", e.key, e.to, if e.copies.is_empty() { "none".into() } else { e.copies.join(", ") })));
    if e.proven {
        out = out.child(body("This looks like a false alarm: the versions it complains of are not the ones this override is about, and the others are right.", p.text).w_full().wrap());
    }
    if s.alarm.0 != key {
        let open = key.clone();
        return Some(out.child(link(format!("false-{key}"), "False alarm", p).on_press(move |s: &mut State| s.alarm = (open.clone(), TextEdit::default()))));
    }
    let h = h.clone();
    Some(out.child(row().w(310.0).h(30.0).px(10.0).items_center().radius(6.0).fill(p.surface).border(1.0, p.line)
            .child(text_input(&s.alarm.1, BODY).key("alarm-reason").label("Why it is false").color(p.text).placeholder("Why it is false (optional)", p.muted).single_line().w(0.0).grow(1.0).shrink().on_edit(|s: &mut State| &mut s.alarm.1)))
        .child(small("It no longer counts and is not fixed. It comes back when the override, the versions it is about or the finding change.".into()))
        .child(row().gap(10.0).child(secondary("alarm-save", "Mark it", p).on_press(move |s: &mut State| {
            let (_, reason) = std::mem::take(&mut s.alarm);
            if let Some(m) = Mark::new(&h, &reason.text) { set(s, i, Setting::FalseAlarm(m)) }
        })).child(secondary("alarm-cancel", "Cancel", p).on_press(|s: &mut State| s.alarm = Default::default()))))
}
/// For the makers of the tool: to copy, or as a new issue that the person reads and sends.
fn report(s: &State, h: &Hygiene, (title, text): (String, String), p: &Pal) -> El {
    let url = format!("https://github.com/OWASP/cve-lite-cli/issues/new?title={}&body={}", encoded(&title), encoded(&text));
    let all = format!("{title}\n\n{text}");
    row().gap(10.0).items_center().child(super::copy::copy(&format!("cp-alarm-{}", id(h)), s, "Copy report", "Copy a report for the makers of CVE Lite", p, move |_| all.clone()))
        .child(link(format!("report-{}", id(h)), "Open an issue", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()))
}
/// For in an address.
fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// Begins it, and shows how it goes.
fn repair(s: &mut State, i: usize, tool: &'static About, rule: Option<String>) {
    s.tab = PACKAGES;
    mend(s, i, tool, rule);
}
