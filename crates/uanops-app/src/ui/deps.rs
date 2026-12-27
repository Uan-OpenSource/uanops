//! Which project uses which package, in which version.
use super::live::{count, notice, open, progress, severity_color, capital};
use super::table::{cell, room, sort, th, widths, words};
use super::*;
use crate::live::scan;
use uanops_core::packages::{Used, compare};

#[derive(Default)]
pub struct Deps {
    /// Index into `SHOW`.
    pub show: usize,
    pub find: TextEdit,
    pub package: Option<String>,
}

const SHOW: [&str; 4] = ["Used directly", "Several versions", "Vulnerable", "Everything"];
const EVERYTHING: usize = 3;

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
    let bar = row().flex_wrap().gap(12.0).items_center().child(chips.grow(1.0)).child(search("find-package", "Find a package", "Name or name@version", &s.deps.find, |s| &mut s.deps.find, p));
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
    let missing = s.apps.len().saturating_sub(read);
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(header("Dependencies", &note, p).children(again))
        .children(s.notice.iter().map(|_| notice(s, p))).children(progress(s, p)).child(bar).child(table)
        // A package that is not found here could still be in one of those.
        .children((!s.scans.is_empty() && missing > 0 && s.scanning.is_none()).then(|| body(format!("{} could not be read and {} not counted here.", count(missing, "project", "projects"), if missing == 1 { "is" } else { "are" }), p.warn)));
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
    let mut list = col();
    for v in versions {
        let these: Vec<_> = u.uses.iter().filter(|x| x.version.as_deref() == v && (!own || x.range.is_some())).collect();
        let bad = these.iter().filter_map(|x| x.severity).max();
        list = list.child(row().h(34.0).gap(8.0).items_center().child(t(v.unwrap_or("Not locked"), STRONG, p.text)).child(t(count(these.len(), "project", "projects"), SMALL, p.muted).grow(1.0))
            .children(bad.map(|b| chip(capital(b.word()), severity_color(b, p)))));
        for (n, x) in these.into_iter().enumerate() {
            let Some(i) = s.apps.iter().position(|a| a.id == x.project) else { continue };
            let asks = match &x.range { Some(r) if x.dev => format!("{r}, dev"), Some(r) => r.clone(), None => "Indirect".into() };
            list = list.child(row().key(format!("uses-{}-{i}-{n}", v.unwrap_or(""))).h(28.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).hover(p.muted.alpha(0.14))
                .focusable(true).role("button").label(s.apps[i].name.clone()).on_press(open(i, project::PACKAGES))
                .child(underlined(&s.apps[i].name, BODY, p.text, p).w(0.0).grow(1.0).shrink().truncate()).child(t(asks, SMALL, p.muted)));
            if !x.members.is_empty() {
                let places: Vec<&str> = x.members.iter().map(|m| uanops_core::workspaces::place(m)).collect();
                list = list.child(t(format!("In {}", places.join(", ")), SMALL, p.muted).w(INNER).wrap()).child(el().h(6.0));
            }
        }
        list = list.child(el().h(10.0));
    }
    let (name, url) = (u.package.clone(), format!("https://www.npmjs.com/package/{}", u.package));
    let updates = s.groups.iter().any(|g| g.package == u.package);
    side.child(t(u.package.clone(), inter(19.0, 600.0), p.text).w(INNER).wrap())
        .child(body(format!("{} directly, {} in all", count(u.projects(true), "project", "projects"), u.projects(false)), p.muted))
        .child(row().gap(16.0).children(updates.then(|| link("see-updates".into(), "See updates", p).on_press(move |s: &mut State| { s.page = PATCHES; s.package = Some(name.clone()); })))
            .child(link("on-npm".into(), "Open on npm", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err())))
        .child(table::rest(list, table::narrow()))
}
