//! One project's Security tab: what each tool found in it, and a tool that looks at it by itself.
use uanops_core::packages::{Advisory, Finding, Fix, Problem, Scan, Severity, Size, Update};
use uanops_core::tools::{About, Fared, Hygiene, Paper, SCANNERS};
use super::live::{ago, capital, count, method, severity_color};
use super::project::PACKAGES;
use super::table::{cell, sort, th, words};
use super::*;
use super::patch::{blocked, fix, plain_fixes};
use uanops_core::record::Entry;
use crate::live::{install_tool, mend, read_record, save_paper, scan_tool, show_record};

/// In a few words, what a tool found.
pub fn found(scan: &Scan, tool: &About) -> String {
    let (bad, notes) = (scan.found_in(tool.name), scan.hygiene.len());
    let bad = if bad == 0 { "no vulnerable packages".into() } else { count(bad, "vulnerable package", "vulnerable packages") };
    if scan.tools.get(tool.id) == Some(&Fared::Nothing) { "nothing it can look at".into() } else if notes == 0 { bad } else { format!("{bad}, {}", count(notes, "override note", "override notes")) }
}

/// What was said about overrides, unless the tool that says it was turned off since.
pub(super) fn notes<'a>(s: &State, scan: Option<&'a Scan>) -> &'a [Hygiene] {
    scan.filter(|_| keeper(s).is_some()).map_or(&[], |c| &c.hygiene)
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
fn foot(text: String, end: Option<El>, p: &Pal) -> El {
    row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(text, p.muted).w(0.0).grow(1.0).wrap()).children(end)
}
/// The tool that wrote the notes about overrides, when it can also fix them and is not turned off.
fn mender(s: &State, scan: Option<&Scan>) -> Option<&'static About> {
    SCANNERS.iter().filter(|t| t.mends()).map(|t| t.about()).find(|t| !s.settings.off.contains(t.id) && scan.is_some_and(|c| c.tools.get(t.id) == Some(&Fared::Ran)))
}

pub(super) fn view(s: &State, x: &App, p: &Pal) -> El {
    let main = if s.open.recorded && let Some(t) = keeper(s) { record(s, Some(t), "", p) } else { table(s, x, p) };
    if table::narrow() {
        let half = |e: El| e.w(0.0).grow(1.0).shrink();
        return col().gap(12.0).child(main.min_h(160.0)).child(row().gap(12.0).items_start().child(half(looked(s, x, p))).child(half(overrides(s, x, p))));
    }
    row().gap(12.0).items_start().child(main.h_full()).child(col().w(340.0).h_full().gap(12.0).child(looked(s, x, p)).child(overrides(s, x, p)))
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
    for (n, (f, a)) in all.into_iter().enumerate() {
        let one = Problem { package: f.package.clone(), advisory: a.clone(), projects: vec![] };
        let (key, on) = (one.key(), s.problem.as_ref() == Some(&one.key()));
        let (fix, tone) = fixed(s, x, f);
        rows = rows.child(line(p).key(format!("found-{n}")).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(one.title()).on_press(move |s: &mut State| s.problem = if on { None } else { Some(key.clone()) })
            .children(cell(w[0], chip(capital(a.severity.word()), severity_color(a.severity, p))))
            .child(t(one.title(), inter(13.5, 500.0), p.text).w(0.0).grow(1.0).shrink().truncate())
            .child(body(format!("{} {}", f.package, f.current.as_deref().unwrap_or("")), p.text).w(w[1]).min_w(w[1]).truncate())
            .child(body(fix, if tone { p.warn } else { p.text }).w(w[2]).min_w(w[2]).truncate()))
            .children(on.then(|| more(s, x, f, &one, p)));
    }
    let h = |c: usize, label: &'static str, down: bool| th(s, "safety", c, label, down, p);
    panel("Vulnerabilities", &if many > 0 { many.to_string() } else { String::new() }, p).min_h(0.0).grow(1.0).shrink()
        .children(x.scan_problem.iter().map(|e| line(p).child(chip("Incomplete".into(), p.warn)).child(body(e.clone(), p.text).grow(1.0).shrink().truncate())))
        .child(row().h(28.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).children(cell(w[0], h(0, "Severity", true))).child(row().w(0.0).grow(1.0).shrink().child(h(1, "Problem", false)))
            .children(cell(w[1], h(2, "Package", false))).children(cell(w[2], h(3, "Fixed in", false))))
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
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
                (format!("{}{went}", capital(&found(c, tool))), if old { p.warn } else { p.muted }, None)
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
    let out = panel("Overrides and upkeep", &count(forced, "forced version", "forced versions"), p).min_h(0.0).shrink();
    let mut rules: Vec<(&Hygiene, Vec<&Hygiene>)> = Vec::new();
    for h in notes(s, scan) {
        match rules.iter_mut().find(|(first, _)| first.rule == h.rule) {
            Some((_, all)) => all.push(h),
            None => rules.push((h, vec![h])),
        }
    }
    let worst = |all: &[&Hygiene]| all.iter().map(|h| h.severity).max().unwrap_or(Severity::Info);
    rules.sort_by(|a, b| (worst(&b.1), &a.0.rule).cmp(&(worst(&a.1), &b.0.rule)));
    if rules.is_empty() {
        let ran = SCANNERS.iter().any(|t| !s.settings.off.contains(t.about().id) && scan.is_some_and(|c| c.tools.get(t.about().id) == Some(&Fared::Ran)));
        return out.child(line(p).child(body(if ran && forced == 0 { "None." } else if ran { "Nothing wrong with them." } else { "Not checked." }, p.muted)));
    }
    let tool = mender(s, scan).filter(|_| scan.is_some_and(|c| c.hygiene.iter().any(|h| h.mend.is_some())));
    let i = s.sel;
    let end = tool.map(|t| {
        let n = scan.map_or(0, |c| c.hygiene.iter().filter(|h| h.mend.is_some()).count());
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
        // A remark in brackets is about one package, not about the rule.
        let title = first.message.split(" (").next().unwrap_or_default().to_string();
        list = list.child(col().key(key.clone()).px(14.0).py(9.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(title.clone()).on_press(move |s: &mut State| s.problem = if on { None } else { Some(key.clone()) })
            .child(row().gap(10.0).items_center().child(t(first.rule.clone(), SMALL, p.muted).grow(1.0)).child(chip(capital(worst(&all).word()), severity_color(worst(&all), p))))
            .child(body(title, p.text).w(310.0).wrap()).child(t(names.join(", "), SMALL, p.muted).w(310.0).wrap()));
        if on {
            let read = first.url.clone().map(|url| link("read-rule".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
            let n = all.iter().filter(|h| h.mend.is_some()).count();
            let rule = first.rule.clone();
            let only = tool.filter(|_| n > 0 && blocked(s, x).is_none()).map(|t| link("fix-rule".into(), &format!("Fix {}", if n == 1 { "this one".into() } else { format!("these {n}") }), p).on_press(move |s: &mut State| repair(s, i, t, Some(rule.clone()))));
            let again = (n == 0 && all.iter().any(|h| h.reinstall) && blocked(s, x).is_none()).then(|| link("fix-reinstall".into(), "Reinstall packages", p).on_press(move |s: &mut State| { s.tab = PACKAGES; crate::live::reinstall(s, i) }));
            // Never leave a person looking for a button that is not there.
            let why = if n > 0 || again.is_some() { None } else { blocked(s, x).filter(|_| all.iter().any(|h| h.mend.is_some() || h.reinstall)).or(Some("There is no button for this one, because it needs a choice only you can make.")) };
            list = list.child(col().px(14.0).pb(11.0).gap(8.0).fill(p.tint).children(all.iter().filter(|h| !h.details.is_empty()).map(|h| body(h.details.clone(), p.text).w(310.0).wrap()))
                .children(all.iter().filter_map(|h| Some(t(format!("Fix for {}: {}", h.package, h.mend.as_ref()?), SMALL, p.muted).w(310.0).wrap()))).children(why.map(|w| t(w, SMALL, p.muted).w(310.0).wrap())).child(row().gap(16.0).children(only).children(again).children(read)));
        }
    }
    out.child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list)).children(end)
}
/// Begins it, and shows how it goes.
fn repair(s: &mut State, i: usize, tool: &'static About, rule: Option<String>) {
    s.tab = PACKAGES;
    mend(s, i, tool, rule);
}
