//! Which project uses which package, in which version.
use super::live::{count, notice, open, progress, severity_color, capital};
use super::table::{cell, room, sort, th, widths, words};
use super::*;
use crate::live::scan;
use std::collections::{BTreeMap, BTreeSet};
use uanops_core::holders::leap;
use uanops_core::packages::{Scan, Update, Used, compare};
use uanops_core::search::{self, Hit, Standing, Vulnerability};

#[derive(Default)]
pub struct Deps {
    /// Index into `SHOW`.
    pub show: usize,
    pub find: TextEdit,
    pub package: Option<String>,
    /// What a person ticked or unticked, by what was looked for and the project.
    pub ticks: BTreeMap<(String, String), bool>,
}

/// The update of one of these packages that a project can take now.
fn update<'a>(s: &'a State, names: &[String], project: &str) -> Option<&'a Update> {
    let x = s.apps.iter().find(|x| x.id == project).filter(|x| patch::free(s, x))?;
    s.groups.iter().filter(|g| names.contains(&g.package)).flat_map(|g| &g.updates).find(|u| u.project == x.id && patch::easy(s, u))
}
/// A plain security fix is ticked from the start; everything else waits for a person.
fn on(s: &State, what: &str, u: &Update) -> bool {
    s.deps.ticks.get(&(what.to_string(), u.project.clone())).copied().unwrap_or_else(|| search::is_id(what) && uanops_core::patch::suggested(u))
}
pub(super) fn ticked(s: &State, what: &str, names: &[String]) -> BTreeSet<String> {
    s.apps.iter().filter_map(|x| update(s, names, &x.id)).filter(|u| on(s, what, u)).map(|u| u.project.clone()).collect()
}
fn tick(s: &State, what: &str, names: &[String], project: &str, p: &Pal) -> El {
    let space = row().w(18.0);
    let Some(u) = update(s, names, project) else { return space };
    let (is, key) = (on(s, what, u), (what.to_string(), u.project.clone()));
    let name = s.apps.iter().find(|x| x.id == project).map_or(project, |x| &x.name);
    space.child(patch::checkbox(format!("choose-{project}"), format!("Update {name}{}", if is { ", selected" } else { "" }), is.then_some(8.0), p)
        .on_press(move |s: &mut State| { s.deps.ticks.insert(key.clone(), !is); }))
}

fn scanned(s: &State) -> Vec<(&str, Option<&Scan>)> {
    s.apps.iter().map(|x| (x.id.as_str(), s.scans.get(&x.id).and_then(|r| r.as_ref().ok()))).collect()
}
/// Names the projects whose scans cannot tell, so that nobody takes them for clean.
fn unsure(s: &State, p: &Pal) -> Option<El> {
    const MOST: usize = 6;
    let all = search::unknown(&scanned(s));
    if s.scans.is_empty() || s.scanning.is_some() || all.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = all.iter().take(MOST).map(|(id, _)| s.apps.iter().find(|x| x.id == *id).map_or(*id, |x| x.name.as_str())).collect();
    let more = format!("{} more", all.len().saturating_sub(MOST));
    if all.len() > MOST { names.push(&more); }
    Some(body(format!("Not known for certain, because the last scan is missing or not complete: {}.", names.join(", ")), p.muted).wrap())
}

const SHOW: [&str; 4] = ["Used directly", "Several versions", "Vulnerable", "Everything"];
pub(super) const EVERYTHING: usize = 3;

/// Only what projects ask for themselves; what comes in through others is not theirs to line up.
fn direct(k: usize) -> bool {
    k < 2
}
fn shown(u: &Used, k: usize) -> bool {
    match k {
        0 => u.projects(true) > 0,
        1 => u.versions(true).len() > 1,
        2 => u.severity.is_some(),
        _ => true,
    }
}
/// `react`, or `react@19` for the versions that begin like that.
fn fits(u: &Used, find: &str) -> bool {
    let (name, version) = match find.rfind('@') { Some(i) if i > 0 => (&find[..i], &find[i + 1..]), _ => (find, "") };
    u.package.to_lowercase().contains(name) && (version.is_empty() || u.uses.iter().any(|x| x.version.as_ref().is_some_and(|v| v.starts_with(version))))
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    const MOST: usize = 250;
    // Which versions there are goes where nothing else is; the panel on the right has them too.
    let inside = room(table::aside(340.0)) - 6.0 - 2.0 * 12.0;
    let w = widths([270.0, 70.0, 84.0, 84.0], inside, 12.0, &[]);
    let listed = inside - w.iter().map(|x| x + 12.0).sum::<f32>() > 60.0;
    let find = s.deps.find.text.trim().to_lowercase();
    let found: Vec<&Used> = s.used.iter().filter(|u| find.is_empty() || fits(u, &find)).collect();
    let mut chips = row().gap(6.0);
    for (k, label) in SHOW.iter().enumerate() {
        chips = chips.child(pill(format!("deps-{k}"), label, found.iter().filter(|u| shown(u, k)).count(), s.deps.show == k, p).on_press(move |s: &mut State| s.deps.show = k));
    }
    let bar = row().flex_wrap().gap(12.0).items_center().child(chips.grow(1.0)).child(search("find-package", "Find a package or vulnerability", "Package or CVE", &s.deps.find, |s| &mut s.deps.find, p));
    let looked = search::is_id(&find).then(|| find.to_uppercase());
    if let Some(id) = looked {
        return known(s, &id, p);
    }
    let own = direct(s.deps.show);
    let mut these: Vec<&&Used> = found.iter().filter(|u| shown(u, s.deps.show)).collect();
    sort(s, "dependencies", &mut these, |c, a, b| match c {
        0 => words(&a.package, &b.package),
        1 => a.projects(own).cmp(&b.projects(own)),
        2 => a.versions(own).len().cmp(&b.versions(own).len()),
        3 => compare(a.versions(own).first().unwrap_or(&""), b.versions(own).first().unwrap_or(&"")),
        _ => a.severity.cmp(&b.severity),
    });
    let mut rows = col();
    for (i, u) in these.iter().take(MOST).enumerate() {
        let (on, name, versions) = (s.deps.package.as_ref() == Some(&u.package), u.package.clone(), u.versions(own));
        let more = versions.len().saturating_sub(4);
        let list = versions[..versions.len() - more].join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
        rows = rows.child(line(p).key(format!("dep-{i}")).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(u.package.clone())
            .on_press(move |s: &mut State| s.deps.package = Some(name.clone()))
            .children(cell(w[0], t(u.package.clone(), inter(13.5, 600.0), p.text).shrink().truncate()))
            .child(right(w[1], body(u.projects(own).to_string(), p.text)))
            .child(right(w[2], body(versions.len().to_string(), if own && versions.len() > 1 { p.warn } else { p.muted }))).child(el().w(6.0))
            .child(body(if listed { list } else { String::new() }, p.muted).w(0.0).grow(1.0).shrink().truncate())
            .children(cell(w[3], row().children(u.severity.map(|v| chip(capital(v.word()), severity_color(v, p)))))));
    }
    if these.is_empty() {
        let text = if s.scans.is_empty() { if s.scanning.is_some() { "The first scan takes about a minute." } else { "Not scanned yet." } } else { "No package that fits." };
        rows = rows.child(line(p).child(body(text, p.muted)));
        if !found.is_empty() {
            rows = rows.child(line(p).child(link("in-everything".into(), &format!("Show {} in Everything", found.len()), p).on_press(|s: &mut State| s.deps.show = EVERYTHING)));
        }
    }
    if these.len() > MOST {
        rows = rows.child(line(p).child(body(format!("{} more. Use Find to narrow it down.", these.len() - MOST), p.muted)));
    }
    let h = |c: usize, label: &'static str, down: bool| th(s, "dependencies", c, label, down, p);
    let table = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(30.0).px(14.0).gap(12.0).items_center().children(cell(w[0], h(0, "Package", false))).child(right(w[1], h(1, "Projects", true))).child(right(w[2], h(2, "Versions", true))).child(el().w(6.0))
            .child(row().w(0.0).grow(1.0).shrink().children(listed.then(|| h(3, "Newest first", true)))).children(cell(w[3], h(4, "Vulnerable", true))))
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    let read = s.scans.values().filter(|r| r.is_ok()).count();
    let note = if s.scans.is_empty() { String::new() } else { format!("{} in {}", count(s.used.len(), "package", "packages"), count(read, "project", "projects")) };
    let again = s.scanning.is_none().then(|| secondary("scan", if s.scans.is_empty() { "Scan" } else { "Scan again" }, p).on_press(|s: &mut State| scan(s, true)));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(header("Dependencies", &note, p).children(again))
        .children(s.notice.iter().map(|_| notice(s, p))).children(progress(s, p)).child(bar).child(table)
        .children(unsure(s, p));
    table::beside(main, side(s, own, p), 260.0, p)
}

/// The selected package's projects, by version.
fn side(s: &State, own: bool, p: &Pal) -> El {
    const INNER: f32 = 300.0;
    let side = col().w(INNER + 40.0).h_full().px(20.0).py(18.0).gap(12.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line);
    let Some(u) = s.used.iter().find(|u| s.deps.package.as_ref() == Some(&u.package)) else {
        return side.child(t("Nothing selected", inter(19.0, 600.0), p.text)).child(body("Select a package to see which projects have it, and in which version.", p.muted).w(INNER).wrap());
    };
    let own = own && u.projects(true) > 0;
    let mut versions: Vec<Option<&str>> = u.versions(own).into_iter().map(Some).collect();
    if u.uses.iter().any(|x| x.version.is_none()) {
        versions.push(None);
    }
    let updates = s.groups.iter().any(|g| g.package == u.package);
    let (names, mut shown) = (vec![u.package.clone()], BTreeSet::new());
    let mut list = col();
    for v in versions {
        let these: Vec<_> = u.uses.iter().filter(|x| x.version.as_deref() == v && (!own || x.range.is_some())).collect();
        let bad = these.iter().filter_map(|x| x.severity).max();
        list = list.child(row().h(34.0).gap(8.0).items_center().child(t(v.unwrap_or("Not locked"), STRONG, p.text)).child(t(count(these.len(), "project", "projects"), SMALL, p.muted).grow(1.0))
            .children(bad.map(|b| chip(capital(b.word()), severity_color(b, p)))));
        for (n, x) in these.into_iter().enumerate() {
            let Some(i) = s.apps.iter().position(|a| a.id == x.project) else { continue };
            let asks = match &x.range { Some(r) if x.dev => format!("{r}, dev"), Some(r) => r.clone(), None => "Indirect".into() };
            // One box for each project, also when it has several copies.
            let first = !shown.contains(&x.project);
            shown.insert(x.project.clone());
            let to = row().key(format!("uses-{}-{i}-{n}", v.unwrap_or(""))).w(0.0).grow(1.0).shrink().h_full().gap(10.0).items_center().hover(p.muted.alpha(0.14))
                .focusable(true).role("button").label(s.apps[i].name.clone()).on_press(open(i, project::PACKAGES))
                .child(underlined(&s.apps[i].name, BODY, p.text, p).w(0.0).grow(1.0).shrink().truncate()).child(t(asks, SMALL, p.muted));
            list = list.child(row().h(28.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                .children(updates.then(|| if first { tick(s, &u.package, &names, &x.project, p) } else { row().w(18.0) })).child(to));
            if !x.members.is_empty() {
                let places: Vec<&str> = x.members.iter().map(|m| uanops_core::workspaces::place(m)).collect();
                list = list.child(t(format!("In {}", places.join(", ")), SMALL, p.muted).w(INNER).wrap()).child(el().h(6.0));
            }
        }
        list = list.child(el().h(10.0));
    }
    let newest = search::newest(s.scans.values().flatten(), &u.package);
    let far = newest.as_ref().map(|n| u.uses.iter().filter(|x| !own || x.range.is_some()).filter(|x| x.version.as_ref().is_some_and(|v| leap(v, n))).map(|x| &x.project).collect::<BTreeSet<_>>().len());
    let newest = newest.map(|n| format!("Newest version {n}{}", match far { Some(0) | None => String::new(), Some(k) => format!(", a major step for {}", count(k, "project", "projects")) }));
    let (name, url) = (u.package.clone(), format!("https://www.npmjs.com/package/{}", u.package));
    side.child(t(u.package.clone(), inter(19.0, 600.0), p.text).w(INNER).wrap())
        .child(body(format!("{} directly, {} in all", count(u.projects(true), "project", "projects"), u.projects(false)), p.muted))
        .children(newest.map(|n| body(n, p.muted).w(INNER).wrap()))
        .child(row().gap(16.0).children(updates.then(|| link("see-updates".into(), "See updates", p).on_press(move |s: &mut State| { s.page = PATCHES; s.package = Some(name.clone()); })))
            .child(link("on-npm".into(), "Open on npm", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err())))
        .child(table::rest(list, table::narrow()))
        .children((!ticked(s, &u.package, &names).is_empty()).then(|| patch::several(s, patch::Which::Chosen(u.package.clone(), names), p)).flatten())
}

/// Which projects a vulnerability affects, as far as their scans can tell.
fn known(s: &State, id: &str, p: &Pal) -> El {
    let find = row().flex_wrap().gap(12.0).items_center().child(el().grow(1.0)).child(search("find-package", "Find a package or vulnerability", "Package or CVE", &s.deps.find, |s| &mut s.deps.find, p));
    let again = s.scanning.is_none().then(|| secondary("scan", if s.scans.is_empty() { "Scan" } else { "Scan again" }, p).on_press(|s: &mut State| scan(s, true)));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(header("Dependencies", id, p).children(again))
        .children(s.notice.iter().map(|_| notice(s, p))).children(progress(s, p)).child(find);
    let Some(v) = search::vulnerability(&scanned(s), id) else {
        let text = if s.scans.is_empty() { "Not scanned yet." } else { "No scan reports this number. UanOps only knows what it found in your projects, so this does not show that none is affected." };
        return row().grow(1.0).shrink().h_full().child(main.child(panel(id, "", p).child(col().px(14.0).py(14.0).child(body(text, p.muted).wrap()))).children(unsure(s, p)));
    };
    row().grow(1.0).shrink().h_full().child(main.child(affected(s, id, &v, p)))
}
fn affected(s: &State, id: &str, v: &Vulnerability, p: &Pal) -> El {
    let w = widths([190.0, 170.0, 100.0], room(0.0) - 18.0 - 12.0, 12.0, &[1]);
    let n = |k: Standing| v.projects.iter().filter(|h| h.standing == k).count();
    let mut rows = col();
    for (i, h) in v.projects.iter().enumerate() {
        rows = rows.child(one(s, id, v, h, i, w, p));
    }
    let said = format!("{} affected, {} unknown, {} with a version that is not affected, {} without the package", n(Standing::Affected), n(Standing::Unknown), n(Standing::NotAffected), v.without);
    let url = v.url.clone();
    col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(col().px(14.0).py(14.0).gap(6.0).child(row().gap(10.0).items_center().child(t(v.title.clone(), STRONG, p.text).shrink().wrap()).child(chip(capital(v.severity.word()), severity_color(v.severity, p))))
            .child(body(format!("{}. In {}.", v.ids.join(", "), v.packages.join(", ")), p.muted).wrap()).child(body(said, p.text).wrap())
            .children(url.map(|u| row().child(link("on-advisory".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&u).err())))))
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
        .children((!ticked(s, id, &v.packages).is_empty()).then(|| patch::several(s, patch::Which::Chosen(id.into(), v.packages.clone()), p)).flatten().map(|e| col().px(14.0).py(14.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(row().child(e.w(300.0)))))
}
fn one(s: &State, id: &str, v: &Vulnerability, h: &Hit, i: usize, w: [f32; 3], p: &Pal) -> El {
    let (word, tone) = match h.standing { Standing::Affected => ("Affected", severity_color(v.severity, p)), Standing::Unknown => ("Unknown", p.warn), Standing::NotAffected => ("Not affected", p.muted) };
    let copies: Vec<String> = h.copies.iter().map(|(n, x)| if v.packages.len() == 1 { x.clone() } else { format!("{n} {x}") }).collect();
    let name = s.apps.iter().position(|x| x.id == h.project).map(|at| row().key(format!("hit-{i}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(s.apps[at].name.clone())
        .on_press(open(at, project::SAFETY)).child(underlined(&s.apps[at].name, inter(13.5, 500.0), p.text, p).shrink().truncate()));
    let running = h.standing == Standing::Affected && s.apps.iter().any(|x| x.id == h.project && x.on);
    let note = if running { format!("{}. Stop it to update it", h.note) } else { h.note.clone() };
    let box_ = if h.standing == Standing::Affected { tick(s, id, &v.packages, &h.project, p) } else { row().w(18.0) };
    row().min_h(34.0).px(14.0).py(7.0).gap(12.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(box_)
        .children(cell(w[0], row().children(name))).children(cell(w[1], body(copies.join(", "), p.text).shrink().wrap())).children(cell(w[2], body(word, tone)))
        .child(body(note, p.muted).w(0.0).grow(1.0).shrink().wrap())
}
