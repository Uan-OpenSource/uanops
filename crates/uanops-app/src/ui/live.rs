//! Screens over real projects. They show only what UanOps can do today; the rest of the design appears as it is built.

use super::patch::Which;
use uanops_core::tools::{Fared, GATES};
use super::table::{aside, beside, narrow, rest, cell, name, room, sort, th, widths, words};
use super::*;
use uanops_core::registry::Prepare;
use crate::gui::Source;
use crate::live::{act, add_variable, scan, set};
use uanops_core::control::{Action, Setting};
use uanops_core::packages::{Fix, Group, Severity, Size, Update, compare};
use rune::Tx;

pub fn view(s: &State, p: &Pal) -> El {
    match &s.source {
        Source::Loading => return message("Loading projects", "", p),
        Source::Failed(e) => return message("Projects could not be loaded", e, p).child(refresh(s, p)),
        _ if s.page == PREFERENCES => return settings::view(s, p),
        _ if s.page == NOTICES => return notices::view(s, p),
        _ if s.page == TERMINAL && !(s.apps.is_empty() && s.terminal.open.is_empty()) => return terminal::view(s, p),
        _ if s.page == 1 && s.filter == archive::FILTER && s.only.is_none() => return archived(s, p),
        _ if s.apps.is_empty() => return add::view(s, p),
        _ => {}
    }
    match s.page {
        ADD => add::view(s, p),
        0 => dash::view(s, p),
        DETAIL => project::view(s, p),
        PATCHES => patches(s, p),
        SECURITY => security::real(s, p),
        DEPENDENCIES => deps::view(s, p),
        LOGS => logs::view(s, p),
        TIDY => tidy::view(s, p),
        _ => projects(s, p),
    }
}

fn message(title: &str, note: &str, p: &Pal) -> El {
    col().px(20.0).py(18.0).gap(12.0).items_start().child(t(title, inter(21.0, 600.0), p.text))
        .child(t(note, BODY, p.muted).w(620.0).wrap())
}

/// Above every page while a distro does not answer: without it, "Checking" would be all there is to see.
pub(super) fn silence(s: &State, p: &Pal) -> Option<El> {
    let (first, more) = s.silent.split_first()?;
    let who = if more.is_empty() { format!("{first} does not answer.") } else { format!("{} do not answer.", s.silent.join(" and ")) };
    Some(row().key("silent").px(20.0).py(9.0).gap(10.0).items_center().fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(spinner(p)).child(t(who, STRONG, p.warn))
        .child(body("UanOps keeps trying. Until WSL answers, projects there cannot be checked, started or updated.", p.text).wrap().w(0.0).grow(1.0).shrink())
        .child(link("silent-help".into(), "What to do", p).on_press(|s: &mut State| super::help::open(s, "trouble"))))
}

/// Above every page on a Mac.
pub(super) fn unfit(s: &State, p: &Pal) -> Option<El> {
    (cfg!(target_os = "macos") || s.mac).then(|| row().key("unfit").px(20.0).py(9.0).fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t(uanops_core::NEW_ON_MAC, STRONG, p.warn).wrap().w(0.0).grow(1.0).shrink()))
}

/// What went wrong last, above the page's content.
pub(super) fn notice(s: &State, p: &Pal) -> El {
    let Some(text) = &s.notice else { return el().h(0.0) };
    row().px(14.0).py(9.0).gap(14.0).items_center().radius(8.0).fill(p.surface).border(1.0, if s.notice == s.said { p.line } else { p.bad.alpha(0.55) })
        .child(t(text.clone(), BODY, p.text).grow(1.0).shrink().wrap())
        .children(results(s, p)).children(install_first(s, p)).children((s.notice != s.said).then(|| copy("cp-notice", s, "", "Copy this message", p, |s| uanops_core::veil::Veil::default().hide(s.notice.as_deref().unwrap_or_default())))).child(link("notice".into(), "Dismiss", p).on_press(|s: &mut State| s.notice = None))
}

/// The way out, beside the message that its packages are missing.
fn install_first(s: &State, p: &Pal) -> Option<El> {
    let (id, _) = s.bare.as_ref().filter(|_| s.notice.as_ref().is_some_and(|n| n.ends_with(uanops_core::control::BARE)))?;
    (!s.busy.contains_key(id)).then(|| secondary("install-start", "Install and start", p).on_press(crate::live::install_and_start))
}

/// Why a scan is incomplete, in full: the end of such a message often says what to do.
pub(super) fn incomplete(s: &State, x: &App, p: &Pal) -> Option<El> {
    let why = x.scan_problem.as_ref()?;
    Some(row().px(14.0).py(7.0).gap(12.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(chip("Incomplete".into(), p.warn))
        .child(col().key("incomplete").w(0.0).grow(1.0).max_h(120.0).scroll(ScrollSpec { stick_bottom: false }).child(body(why.clone(), p.text).wrap()))
        .child(copy("cp-incomplete", s, "", "Copy this message", p, |s| s.apps.get(s.sel).map_or(String::new(), |x| super::copy::safe(s, &x.id, &super::copy::incomplete(x))))))
}

/// Leads from the message about a check to what it found, unless that is on the screen already.
fn results(s: &State, p: &Pal) -> Option<El> {
    let (_, one) = s.lead.as_ref().filter(|(text, _)| s.notice.as_ref() == Some(text))?;
    let go = |go: Box<dyn Fn(&mut State)>| link("see-results".into(), "See results", p).on_press(move |s: &mut State| go(s));
    match one {
        Some(id) => {
            let i = s.apps.iter().position(|a| a.id == *id)?;
            (s.page != DETAIL || s.sel != i || s.tab != project::SAFETY).then(|| go(Box::new(open(i, project::SAFETY))))
        }
        None => (s.page != SECURITY).then(|| go(Box::new(|s| s.page = SECURITY))),
    }
}

/// Start, Stop and Restart, always at the same place. Which of them can be used changes, and what is being done stands below the name.
pub(super) fn actions(s: &State, i: usize, p: &Pal) -> El {
    let x = &s.apps[i];
    let free = !s.busy.contains_key(&x.id) && !x.checking && x.problem.is_none();
    row().gap(8.0)
        .child(steady("start", "Start", 68.0, free && !x.ours && !x.on, p, move |s: &mut State| act(s, i, Action::Start)))
        .child(steady("stop", "Stop", 64.0, free && x.ours, p, move |s: &mut State| act(s, i, Action::Stop)))
        .child(steady("restart", "Restart", 82.0, free && x.ours, p, move |s: &mut State| act(s, i, Action::Restart)))
}

/// One word for the server, and whether it deserves a colour.
pub(super) fn server(s: &State, x: &App, p: &Pal) -> (&'static str, Color) {
    if let Some(doing) = s.busy.get(&x.id) { (doing, p.text) }
    else if x.checking { ("Checking", p.muted) }
    else if x.problem.is_some() { ("Unknown", p.muted) }
    else if x.starting { (if x.production { "Building" } else { "Starting" }, p.text) }
    else if x.silent { ("Port closed", p.warn) }
    else if x.on { ("Running", p.text) }
    else if x.crashed.is_some() { ("Crashed", p.bad) }
    else { ("Stopped", p.muted) }
}

pub(super) fn refresh(s: &State, p: &Pal) -> El {
    // As wide for either word: it changes by itself every few seconds, and nothing should move then.
    secondary("refresh", if s.refreshing { "Checking" } else { "Refresh" }, p).w(92.0).min_w(92.0).on_press(crate::live::refresh)
}

pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) fn changes(x: &App, p: &Pal) -> (String, Color) {
    if x.checking || x.problem.is_some() { (String::new(), p.muted) }
    else if x.changed > 0 { (format!("{} changed", x.changed), p.warn) }
    else if x.ahead > 0 { (format!("{} to push", x.ahead), p.text) }
    else if x.behind > 0 { (format!("{} to pull", x.behind), p.text) }
    else if x.branch == "No git" { ("No git".into(), p.muted) }
    else { ("Clean".into(), p.muted) }
}

/// Until every status is in, totals and "nothing to do" would be false.
pub(super) fn checking(s: &State) -> bool {
    s.apps.iter().any(|x| x.checking)
}

/// Order of urgency; None needs nothing.
fn need(x: &App) -> Option<(u8, std::cmp::Reverse<u32>)> {
    let (rank, n) = if x.problem.is_some() { (0, 0) } else if x.crashed.is_some() || x.silent { (1, 0) }
        else if x.critical > 0 { (2, x.critical) } else if !x.risky.is_empty() { (3, x.risky.len() as u32) }
        else if x.changed > 0 { (4, x.changed) } else if x.behind > 0 { (5, x.behind) } else if x.ahead > 0 { (6, x.ahead) } else { return None };
    Some((rank, std::cmp::Reverse(n)))
}

/// The list of projects with only these, one of them selected: whatever was selected before has nothing to do with them.
pub(super) fn show_only(what: &str, all: &[usize]) -> impl Fn(&mut State) + 'static {
    let (what, all) = (what.to_string(), all.to_vec());
    move |s: &mut State| {
        let ids: Vec<String> = all.iter().filter_map(|&i| Some(s.apps.get(i)?.id.clone())).collect();
        (s.page, s.filter, s.sel) = (1, 0, all.first().copied().unwrap_or(s.sel).min(s.apps.len().saturating_sub(1)));
        s.only = (!ids.is_empty()).then_some((what.clone(), ids));
    }
}
/// Whether the list of projects shows this one.
pub(super) fn listed(s: &State, x: &App) -> bool {
    match &s.only {
        Some((_, ids)) => ids.contains(&x.id),
        None => s.filter == 0 || x.cat + 1 == s.filter,
    }
}

pub(super) fn open(i: usize, tab: usize) -> impl Fn(&mut State) + 'static {
    move |s: &mut State| {
        (s.sel, s.tab, s.page) = (i, tab, DETAIL);
        // What leads there is about the server.
        if tab == super::project::OUTPUT {
            s.open.log = Some(super::project::Log::Server);
        }
    }
}

/// Projects, while its filter shows those that were put away.
fn archived(s: &State, p: &Pal) -> El {
    col().px(20.0).py(18.0).gap(12.0)
        .child(header("Projects", "", p).child(primary("add-project", "Add project").on_press(crate::live::open_add)))
        .children(s.notice.iter().map(|_| notice(s, p)))
        .child(filters(s, p)).child(archive::list(s, p))
}
fn projects(s: &State, p: &Pal) -> El {
    // Changes is as wide as what is left.
    const CHANGES: f32 = 84.0;
    let w = widths([240.0, 90.0, 140.0, 50.0, 80.0, 64.0], room(aside(300.0)) - 2.0 * (6.0 + 14.0) - CHANGES - 14.0, 14.0, &[2, 3, 5]);
    let h = |c: usize, label: &'static str, down: bool| th(s, "projects", c, label, down, p);
    let head = row().h(30.0).px(14.0).gap(14.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .children(cell(w[0], h(0, "Project", false))).children(cell(w[1], h(1, "Status", false))).children(cell(w[2], h(2, "Branch", false))).children(some(w[3], h(3, "Port", false)))
        .child(el().w(6.0)).children(cell(w[4], h(4, "Security", true))).children(some(w[5], h(5, "Updates", true))).child(el().w(6.0)).child(h(6, "Changes", true));
    let mut order: Vec<usize> = (0..s.apps.len()).filter(|&i| listed(s, &s.apps[i])).collect();
    order.sort_by_key(|&i| (!s.apps[i].on, need(&s.apps[i]).is_none(), need(&s.apps[i])));
    sort(s, "projects", &mut order, |c, &a, &b| {
        let (a, b) = (&s.apps[a], &s.apps[b]);
        let state = |x: &App| (!x.on, x.crashed.is_none(), server(s, x, p).0);
        match c {
            0 => words(&a.name, &b.name),
            1 => state(a).cmp(&state(b)),
            2 => words(&a.branch, &b.branch),
            3 => a.port.cmp(&b.port),
            4 => (a.critical, a.high).cmp(&(b.critical, b.high)),
            5 => a.updates.cmp(&b.updates),
            _ => (a.changed, a.ahead, a.behind).cmp(&(b.changed, b.ahead, b.behind)),
        }
    });
    let mut rows = col();
    for i in order {
        let x = &s.apps[i];
        let (status, tone) = server(s, x, p);
        let (what, color) = changes(x, p);
        rows = rows.child(row().key(format!("proj-{i}")).h(28.0).px(14.0).gap(14.0).items_center()
            .fill(if s.sel == i { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(x.name.clone()).on_press(move |s: &mut State| s.sel = i)
            .child(name(format!("name-{i}"), s, i, 0, STRONG, w[0], p))
            .children(cell(w[1], row().items_center().gap(7.0).child(dot(x.on && !x.starting && !x.silent, p)).child(body(status, tone))))
            .children(cell(w[2], body(x.branch.clone(), p.muted).shrink().truncate())).children(some(w[3], body(x.port.to_string(), p.muted)))
            .child(el().w(6.0)).child(if s.scanning_now.contains(&x.id) { row().w(w[4]).min_w(w[4]).items_center().gap(6.0).child(spinner(p)).child(body("Scanning", p.muted)) }
                else {
                    let (says, tone) = match s.scans.get(&x.id) {
                        _ if x.fix() > 0 => (x.risk(), x.risk_color(p)),
                        Some(Ok(c)) if c.problems.is_empty() => ("Clear".into(), p.muted),
                        Some(_) => ("Incomplete".into(), p.warn),
                        None => ("Not checked".into(), p.muted),
                    };
                    tip(row().w(w[4]).min_w(w[4]).child(row().key(format!("safe-{i}")).radius(4.0).hover_alone().hover_fill(p.muted.alpha(0.22)).cursor(rune::Cursor::Pointer).focusable(true).role("link")
                        .label(format!("Security of {}: {says}", x.name)).on_press(open(i, super::project::SAFETY)).child(underlined(&says, BODY, tone, p))), "safe")
                })
            .children(some(w[5], body(if x.updates > 0 { x.updates.to_string() } else { String::new() }, p.muted)))
            .child(el().w(6.0)).child(body(what, color).w(0.0).grow(1.0).shrink().truncate()));
    }
    let table = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0).child(head)
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    let on = s.apps.iter().filter(|x| x.on).count();
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0)
        .child(header("Projects", &format!("{on} of {} running", s.apps.len()), p).child(refresh(s, p)).child(primary("add-project", "Add project").on_press(crate::live::open_add)))
        .children(s.notice.iter().map(|_| notice(s, p)))
        .child(filters(s, p)).child(table);
    let x = &s.apps[s.sel];
    let details = secondary("details", "All details", p).on_press(open(s.sel, 0));
    if narrow() {
        return col().child(main.w_full().h(0.0).min_h(0.0)).child(row().w_full().px(20.0).py(14.0).gap(8.0).items_center().fill(p.surface).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(title(s, x, None, p).w(0.0).grow(1.0)).child(actions(s, s.sel, p)).child(details));
    }
    let side = col().w(300.0).h_full().px(20.0).py(18.0).gap(18.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(title(s, x, Some(260.0), p).key("title").radius(4.0).hover_fill(p.muted.alpha(0.12)).cursor(rune::Cursor::Pointer).focusable(true).role("link").label(format!("Open {}", x.name)).on_press(open(s.sel, 0)))
        .child(actions(s, s.sel, p)).child(details).child(safety::brief(s, s.sel, p)).child(about(s, x, p));
    row().child(main).child(side)
}

pub(super) fn title(s: &State, x: &App, width: Option<f32>, p: &Pal) -> El {
    let (note, color) = match &x.problem {
        Some(e) => (e.clone(), p.bad),
        None if s.busy.contains_key(&x.id) => (s.busy[&x.id].into(), p.text),
        None if x.starting && x.production => ("Building, then starting".into(), p.muted),
        None if x.starting => (format!("Starting, port {} is not open yet", x.port), p.muted),
        None if x.silent => (format!("Running, but port {} never opened", x.port), p.warn),
        None if x.ours && x.production => (format!("Production build running on port {}", x.port), p.good),
        None if x.ours => (format!("Running on port {}", x.port), p.good),
        None if x.on => (format!("Port {} is in use, but UanOps did not start it", x.port), p.warn),
        None if x.crashed.is_some() => (x.crashed.as_ref().unwrap().full(), p.bad),
        None if x.checking => ("Checking".into(), p.muted),
        None => (format!("Stopped, uses port {}", x.port), p.muted),
    };
    let wide = |e: El| match width { Some(w) => e.w(w), None => e.w_full() }.wrap_anywhere();
    col().gap(3.0).child(wide(t(x.name.clone(), inter(19.0, 600.0), p.text))).child(wide(body(note, color)))
}

pub(super) fn about(s: &State, x: &App, p: &Pal) -> El {
    let n = |n: u32| if n > 0 { n.to_string() } else { "None".into() };
    let run = if x.ours { vec![("Uptime", x.up.clone(), p.text), ("Memory", format!("{} MB", x.mem), p.text)] } else { Vec::new() };
    facts(p, run.into_iter().chain(vec![("Category", s.cats[x.cat].clone(), p.text), ("Branch", x.branch.clone(), p.text),
        ("Changed files", n(x.changed), if x.changed > 0 { p.warn } else { p.text }), ("To push", n(x.ahead), p.text), ("To pull", n(x.behind), p.text),
        ("Packages on hold", n(x.holds), p.text), ("Runs on", if x.host == "local" { "This machine".into() } else { x.host.replacen("wsl:", "", 1) + " in WSL" }, p.text)]).collect())
}



fn size(x: Size) -> &'static str {
    match x { Size::Patch => "Patch", Size::Minor => "Minor", Size::Major => "Major" }
}
pub(super) fn severity_color(x: Severity, p: &Pal) -> Color {
    if x >= Severity::High { p.bad } else { p.warn }
}
pub(super) fn capital(w: &str) -> String {
    w[..1].to_uppercase() + &w[1..]
}
/// How the update is made, when it is more than a plain update.
pub(super) fn method(u: &Update) -> String {
    match &u.fix {
        _ if u.held => "On hold".into(),
        Some(Fix::Override { .. }) => u.held_back().unwrap_or_else(|| "Needs an override".into()),
        Some(Fix::Parent { name, to }) => format!("Update {name} to {to}"),
        Some(Fix::None) => "No fix yet".into(),
        _ => String::new(),
    }
}

fn notes(u: &Update) -> String {
    [uanops_core::packages::within(&u.members), method(u), u.titles.join("; ")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ")
}

/// Begins a part of a table.
fn section(name: &str, n: usize, p: &Pal) -> El {
    row().h(30.0).px(14.0).gap(8.0).items_center().fill(p.page).border_sides([1.0, 0.0, 1.0, 0.0], p.line).child(t(name, STRONG, p.text)).child(t(n.to_string(), SMALL, p.muted))
}

/// One project's updates, vulnerable ones first.
pub(super) fn packages(s: &State, x: &App, p: &Pal) -> El {
    // Beside the tick, the notes and Hold.
    const FIXED: f32 = 18.0 + 66.0 + 3.0 * 12.0;
    // In a narrow window the panels beside it go below it.
    let below = room(320.0 + 12.0) - FIXED < 410.0;
    let inside = room(if below { 0.0 } else { 320.0 + 12.0 }) - FIXED;
    let w = widths(if inside > 600.0 { [200.0, 90.0, 110.0, 70.0, 84.0] } else { [200.0, 72.0, 80.0, 52.0, 78.0] }, inside, 12.0, &[1, 3]);
    let notable = inside - w.iter().map(|x| x + 12.0).sum::<f32>() > 60.0;
    let mut mine: Vec<&Update> = s.groups.iter().flat_map(|g| &g.updates).filter(|u| u.project == x.id).collect();
    mine.sort_by_key(|u| (std::cmp::Reverse(u.severity), u.held));
    let version = |v: &Option<String>| v.clone().unwrap_or_default();
    // What holds it back is told in full below its row.
    let plain = |u: &Update| if u.held || u.holders.is_empty() { notes(u) } else { u.titles.join("; ") };
    let plain = |u: &Update| [patch::older(s, u).unwrap_or_default(), plain(u)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ");
    let said = |u: &Update| patch::late(s, u).map_or_else(|| plain(u), |k| if k.needs == k.package { format!("In {}h", k.hours()) } else { format!("In {}h: {}", k.hours(), k.what()) });
    sort(s, "packages", &mut mine, |c, a, b| match c {
        0 => words(&a.package, &b.package),
        1 => compare(&version(&a.from), &version(&b.from)),
        2 => compare(&version(&a.to), &version(&b.to)),
        3 => (a.to.is_some(), a.size).cmp(&(b.to.is_some(), b.size)),
        4 => a.severity.cmp(&b.severity),
        _ => words(&said(a), &said(b)),
    });
    // Not mixed with what can be done: it would look as if an update had not worked.
    let part = |u: &Update| if patch::late(s, u).is_some() { 2 } else { usize::from(!u.held && !u.holders.is_empty()) };
    mine.sort_by_key(|u| part(u));
    let size_of = |k: usize| mine.iter().filter(|u| part(u) == k).count();
    let (stuck, young) = (size_of(1), size_of(2));
    let now = mine.len() - young;
    let scan = s.scans.get(&x.id).and_then(|r| r.as_ref().ok());
    let note = scan.map_or(String::new(), |c| format!("Scanned {}", ago(c.scanned_ms)));
    let h = |c: usize, label: &'static str, down: bool| cell(w[c], th(s, "packages", c, label, down, p));
    let done = patch::outcome(s, x, p);
    // Under what was just installed there is no room left for it in a narrow window: then all of it scrolls.
    let whole = below && done.is_some();
    let mut rows = col();
    if s.scanning_now.contains(&x.id) {
        rows = rows.child(line(p).key("scanning").child(spinner(p)).child(body("Scanning this project", p.text)));
    } else if mine.is_empty() {
        let none = if x.scan_problem.is_some() { "" } else if scan.is_some() { "Everything is up to date." } else { "Not scanned yet." };
        rows = rows.child(line(p).child(body(none, p.muted)));
    }
    for (i, u) in mine.into_iter().enumerate() {
        if stuck > 0 && i == now - stuck {
            rows = rows.child(section("Held back by another package", stuck, p).border_sides([1.0, 0.0, 0.0, 0.0], p.line));
        }
        // Without room for notes, how long to wait is told below it too.
        let wait = || patch::late(s, u).map(|k| format!("{}. {}", k.what(), k.when())).or_else(|| patch::older(s, u)).filter(|_| !notable);
        let why = u.held_why().filter(|_| part(u) == 1).or_else(wait);
        if young > 0 && i == now {
            rows = rows.child(section("Too new to install yet", young, p).border_sides([1.0, 0.0, 0.0, 0.0], p.line));
        }
        rows = rows.child(line(p).child(patch::tick(s, x, u, p)).children(cell(w[0], t(u.package.clone(), STRONG, p.text).shrink().truncate()))
            .children(cell(w[1], body(u.from.clone().unwrap_or_else(|| "Not installed".into()), p.muted).shrink().truncate())).children(cell(w[2], body(capital(u.aim()), p.text).shrink().truncate()))
            .children(cell(w[3], body(if u.aim() == "no fix yet" { "" } else { size(u.size) }, if u.size == Size::Major { p.warn } else { p.muted })))
            .children(cell(w[4], row().children(u.severity.map(|v| chip(capital(v.word()), severity_color(v, p))))))
            .child(body(if notable { said(u) } else { String::new() }, p.muted).w(0.0).grow(1.0).shrink().truncate())
            .child(right(66.0, link(format!("hold-{}", u.package), if u.held { "Release" } else { "Hold" }, p).on_press({ let (i, name, on) = (s.sel, u.package.clone(), !u.held); move |s: &mut State| set(s, i, Setting::Hold(name.clone(), on)) }))))
            .children(why.map(|w| row().pl(44.0).pr(14.0).pb(9.0).child(body(w, p.muted).w(0.0).grow(1.0).wrap())));
    }
    let table = panel("Updates", &note, p).min_h(0.0).grow(1.0).shrink()
        .children(incomplete(s, x, p))
        .child(row().h(28.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(patch::tick_all(s, x, p)).children(h(0, "Package", false)).children(h(1, "Installed", false)).children(h(2, "Update to", false)).children(h(3, "Size", true)).children(h(4, "Security", true))
            .child(row().w(0.0).grow(1.0).shrink().children(notable.then(|| th(s, "packages", 5, "Notes", true, p)))).child(right(66.0, el())))
        .child(rest(rows, whole)).children(super::along::panel(s, x, p)).children(patch::bar(s, x, p));
    let overrides = scan.map_or(&[][..], |c| &c.overrides);
    let mut list = col();
    for o in overrides {
        list = list.child(line(p).child(t(o.package.clone(), inter(13.5, 500.0), p.text).grow(1.0).shrink().truncate()).child(body(o.version.clone(), if o.quiet { p.muted } else { p.warn })));
    }
    let quiet = overrides.iter().filter(|o| o.quiet).count();
    let side = panel("Overrides", &overrides.len().to_string(), p).min_h(0.0).shrink()
        .child(row().px(14.0).pb(10.0).child(body(if overrides.is_empty() { "None.".into() }
            else { format!("Without a known vulnerability now: {quiet}. Either the override fixed it, or it is no longer needed.") }, p.muted).w(0.0).grow(1.0).wrap()))
        .children((!overrides.is_empty()).then(|| row().px(14.0).pb(10.0).child(link("see-needed".into(), "Find out on Security", p).on_press(|s: &mut State| s.tab = super::project::SAFETY))))
        .child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list));
    let past = patch::history(s, x, p);
    let half = |e: El| e.w(0.0).grow(1.0).max_h(180.0);
    let side = if below { row().gap(12.0).items_start().child(half(past)).child(half(side)) } else { col().w(320.0).h_full().gap(12.0).child(past).child(side) };
    if let Some(l) = s.patching.waiting(&x.id).filter(|_| !s.patching.now.contains_key(&x.id)).and_then(|w| w.linted.as_ref()).filter(|l| !l.version.is_empty()) {
        // Scrolls as a whole: an opened rule needs the room.
        return col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(col().gap(12.0).pb(4.0).children(done).child(lint::found(s, x, l, p)));
    }
    if whole {
        return col().key("packages").grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().gap(12.0).pb(4.0).children(done).children(lint::offer(s, x, p)).child(table).child(side));
    }
    col().gap(12.0).children(done).children(lint::offer(s, x, p))
        .child(if below { col().grow(1.0).min_h(150.0).gap(12.0).child(table).child(side) } else { row().grow(1.0).min_h(150.0).gap(12.0).items_start().child(table.h_full()).child(side) })
}

pub(super) fn ago(ms: u64) -> String {
    match uanops_core::packages::now_ms().saturating_sub(ms) / 60_000 {
        0 => "just now".into(),
        m @ 1..60 => format!("{m}m ago"),
        m if m < 1440 => format!("{}h ago", m / 60),
        m => count(m as usize / 1440, "day ago", "days ago"),
    }
}

pub(super) fn switch(key: String, label: &str, on: bool, p: &Pal) -> El {
    button(&key, if on { "On" } else { "Off" }, STRONG, if on { ink() } else { p.text }, if on { lime() } else { p.surface }, 6.0)
        .border(1.0, if on { lime() } else { edge(p) }).w(60.0).role("switch").checked(on).label(label.to_string())
}

/// The panels of a project's Settings that change what is saved for it, for the left and the right column.
pub(super) fn settings(s: &State, i: usize, p: &Pal) -> (Vec<El>, Vec<El>) {
    let Some(x) = &s.apps[i].project else { return Default::default() };
    let toggle = |key: &str, name: &str, note: &str, on: bool, change: fn(bool) -> Setting| {
        row().px(14.0).py(10.0).gap(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(col().grow(1.0).shrink().gap(2.0).child(t(name, inter(13.5, 500.0), p.text)).child(body(note, p.muted).wrap()))
            .child(switch(key.into(), name, on, p).on_press(move |s: &mut State| set(s, i, change(!on))))
    };
    let running = panel("Running", "", p)
        .child(toggle("autostart", "Start with UanOps", "Runs the dev server when the UanOps window opens.", x.autostart, Setting::Autostart))
        .child(toggle("on-crash", "Restart after a crash", "Tries five times, waiting longer each time. Works while UanOps is open.", x.restart_on_crash, Setting::RestartOnCrash))
        .child(toggle("pull-first", "Pull before starting", "Gets the latest commits before the dev server starts. If that fails, it does not start.", x.pull_on_start, Setting::PullOnStart))
        .children(s.settings.vercel.then(|| toggle("on-vercel", "It is on Vercel", "Its Overview says so when the folder is not linked. Turn this off for a project that is somewhere else.", !x.not_on_vercel, Setting::Vercel)));
    let mut guard = panel("Installs", "Updates and reinstalls by UanOps", p);
    for g in GATES.iter().map(|g| g.about()) {
        let on = x.gates.contains(g.id);
        let there = s.scans.get(&x.id).and_then(|r| r.as_ref().ok()).and_then(|c| c.tools.get(g.id));
        let state = if there == Some(&Fared::NotInstalled) { if on { " It is not installed, so nothing can be installed here until it is: see Security." } else { " Install it on the Security screen first." } } else { "" };
        guard = guard.child(toggle(g.id, &format!("Check with {}", g.name), &format!("Refuses known malware, and holds back versions younger than 48 hours unless Aikido lists them as urgent fixes. {}.{state}", g.network), on, |on| Setting::Gate("safe-chain".into(), on)));
    }
    let mut picks = row().radius(6.0).border(1.0, edge(p)).border_layout().clip_rounded(6.0).role("radiogroup").label("Prepare updates");
    for (n, what) in Prepare::ALL.into_iter().enumerate() {
        let on = x.prepare == what;
        picks = picks.child(row().key(format!("prepare-{n}")).h(30.0).px(12.0).center().fill(if on { p.tint } else { p.surface }).hover_fill(if on { p.tint } else { p.muted.alpha(0.16) })
            .border_sides([0.0, 0.0, 0.0, if n > 0 { 1.0 } else { 0.0 }], p.line).focusable(true).role("radio").checked(on).label(what.name())
            .child(t(what.name(), if on { STRONG } else { BODY }, p.text)).on_press(move |s: &mut State| set(s, i, Setting::Prepare(what))));
    }
    let ahead = panel("Prepared updates", &format!("Once a day, from {}:00", s.settings.hour), p).child(col().px(14.0).py(10.0).gap(10.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body("UanOps installs these by itself, runs the project's checks and leaves the result for you to try. It never commits or pushes. If a check breaks, everything is put back. It skips the project while it runs, or while package.json or the lockfile has changes.", p.muted).wrap())
        .child(picks));
    let mut vars = panel("Environment variables", "Used from the next start", p)
        .child(col().px(14.0).pb(10.0).child(body("Added to the project's own .env files and win over them. Values are stored unencrypted in the UanOps data folder and are not shown here.", p.muted).wrap()));
    for name in x.env.keys() {
        let key = name.clone();
        vars = vars.child(line(p).child(t(name.clone(), inter(13.5, 500.0), p.text).grow(1.0))
            .child(link(format!("unset-{name}"), "Remove", p).on_press(move |s: &mut State| set(s, i, Setting::Env(key.clone(), None)))));
    }
    vars = vars.child(row().px(14.0).py(10.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(row().grow(1.0).h(32.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
            .child(text_input(&s.variable, BODY).key("variable").label("New variable").color(p.text).placeholder("NAME=value", p.muted).single_line()
                .w(0.0).grow(1.0).shrink().on_edit(|s: &mut State| &mut s.variable).on_submit(move |s: &mut State, _: &mut Tx| add_variable(s, i))))
        .child(secondary("add-variable", "Add", p).on_press(move |s: &mut State| add_variable(s, i))));
    (vec![running, guard, vars], vec![checks::view(s, i, x, p), builds::answers(s, i, x, p), ahead])
}

/// Every update, by package.
/// How far the scan is and which projects it is on.
pub(super) fn progress(s: &State, p: &Pal) -> Option<El> {
    const WIDE: f32 = 180.0;
    let (done, all) = s.scanning?;
    let names: Vec<&str> = s.apps.iter().filter(|x| s.scanning_now.contains(&x.id)).map(|x| x.name.as_str()).collect();
    let what = match names.len() {
        0 => "Scanning".into(),
        1..=3 => format!("Scanning {}", names.join(", ")),
        n => format!("Scanning {} and {} more", names[..2].join(", "), n - 2),
    };
    Some(row().key("progress").h(36.0).px(14.0).gap(10.0).items_center().radius(8.0).fill(p.surface).border(1.0, p.line)
        .child(spinner(p)).child(body(what, p.text).grow(1.0).shrink().truncate())
        .child(row().size(WIDE, 5.0).radius(2.5).fill(p.line)
            .child(el().h(5.0).radius(2.5).fill(p.muted).animated_width(WIDE * done as f32 / all.max(1) as f32, rune::tok::motion::CALM)))
        .child(right(64.0, body(format!("{done} of {all}"), p.muted))))
}

fn patches(s: &State, p: &Pal) -> El {
    let inside = room(aside(340.0));
    // With a bar for how many projects, where it fits.
    let bars = inside > 720.0;
    let w = widths([250.0, 110.0, if bars { 170.0 } else { 64.0 }, 88.0, 110.0], inside, 14.0, &[3, 2]);
    let button = match s.scanning {
        Some(_) => None,
        None => Some(secondary("scan", "Scan again", p).on_press(|s: &mut State| scan(s, true))),
    };
    let updates: u32 = s.apps.iter().map(|x| x.updates).sum();
    let behind = s.apps.iter().filter(|x| x.updates > 0).count();
    let oldest = s.scans.values().flatten().map(|c| c.scanned_ms).min();
    let note = oldest.map_or(String::new(), |t| format!("{updates} updates in {}, oldest scan {}", count(behind, "project", "projects"), ago(t)));
    let head = header("Patches", &note, p).children(button);
    let h = |c: usize, label: &'static str, down: bool| cell(w[c], th(s, "patches", c, label, down, p));
    let vulnerable = s.groups.iter().filter(|g| g.severity.is_some()).count();
    let mut rows = col();
    let hits = |g: &Group| g.updates.iter().filter(|u| u.severity.is_some()).count();
    let mut all: Vec<&Group> = s.groups.iter().collect();
    sort(s, "patches", &mut all, |c, a, b| match c {
        0 => words(&a.package, &b.package),
        1 => compare(a.to.as_deref().unwrap_or(""), b.to.as_deref().unwrap_or("")),
        2 => a.updates.len().cmp(&b.updates.len()),
        3 => (a.to.is_some(), a.size).cmp(&(b.to.is_some(), b.size)),
        _ => (a.severity, hits(a)).cmp(&(b.severity, hits(b))),
    });
    // Sorted by a column it is one list.
    let parts = !s.sorts.contains_key("patches");
    for (i, g) in all.into_iter().enumerate() {
        if parts && i == 0 && vulnerable > 0 {
            rows = rows.child(section("Vulnerable", vulnerable, p));
        }
        if parts && i == vulnerable {
            rows = rows.child(section("Routine updates", s.groups.len() - vulnerable, p));
        }
        let on = s.package.as_ref() == Some(&g.package);
        let name = g.package.clone();
        let hit = hits(g);
        rows = rows.child(row().key(format!("pack-{i}")).h(30.0).px(14.0).gap(14.0).items_center()
            .fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(g.package.clone())
            .on_press(move |s: &mut State| s.package = if s.package.as_ref() == Some(&name) { None } else { Some(name.clone()) })
            .children(cell(w[0], t(g.package.clone(), STRONG, p.text).shrink().truncate())).children(cell(w[1], body(capital(g.aim()), p.text).shrink().truncate()))
            .children((w[2] > 0.0).then(|| row().w(w[2]).min_w(w[2]).items_center().gap(9.0).child(right(18.0, body(g.updates.len().to_string(), p.text)))
                .children(bars.then(|| el().size(g.updates.len() as f32 / s.apps.len().max(1) as f32 * 130.0, 5.0).radius(2.5).fill(p.muted)))))
            .children(cell(w[3], body(if g.aim() == "no fix yet" { "" } else { size(g.size) }, if g.size == Size::Major { p.warn } else { p.muted })))
            .children(g.severity.map(|v| chip(format!("{} in {hit}", capital(v.word())), severity_color(v, p)))));
    }
    if s.groups.is_empty() {
        rows = rows.child(line(p).child(body(if s.scanning.is_some() { "The first scan takes about a minute." } else if s.scans.is_empty() { "Not scanned yet." } else { "Everything is up to date." }, p.muted)));
    }
    let table = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(30.0).px(14.0).gap(14.0).items_center()
            .children(h(0, "Package", false)).children(h(1, "Update to", false)).children(h(2, "Projects", true)).children(h(3, "Largest step", true)).children(h(4, "Vulnerable", true)))
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(head)
        .children(s.notice.iter().map(|_| notice(s, p))).children(progress(s, p)).children(patch::overview(s, p)).child(table);
    beside(main, package(s, p), 300.0, p)
}

/// The selected package in each project, or else what could not be scanned.
fn package(s: &State, p: &Pal) -> El {
    const INNER: f32 = 300.0;
    let side = col().w(INNER + 40.0).h_full().px(20.0).py(18.0).gap(14.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line);
    let item = |i: usize, tab: usize, x: &App, right: El, under: String, tone: Color| {
        col().key(format!("in-{i}")).py(7.0).gap(2.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(x.name.clone()).on_press(open(i, tab))
            .child(row().gap(10.0).child(underlined(&x.name, inter(13.5, 500.0), p.text, p).grow(1.0).shrink().truncate()).child(right))
            .children((!under.is_empty()).then(|| t(under, SMALL, tone).w(INNER).wrap()))
    };
    let mut list = col();
    let Some(g) = s.groups.iter().find(|g| s.package.as_ref() == Some(&g.package)) else {
        let bad: Vec<(usize, &App)> = s.apps.iter().enumerate().filter(|(_, x)| x.scan_problem.is_some()).collect();
        let stale: Vec<(usize, &App)> = s.apps.iter().enumerate().filter(|(_, x)| !patch::stale_in(s, x).is_empty()).collect();
        let old = (!stale.is_empty()).then(|| col().shrink().min_h(0.0).gap(6.0)
            .child(t(format!("{} with outdated installs", count(stale.len(), "project", "projects")), STRONG, p.text))
            .child(body("What is installed differs from the lockfile.", p.muted).w(INNER).wrap())
            .child(col().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(stale.iter().map(|(i, x)| item(*i, project::PACKAGES, x, patch::reinstall_link(s, *i, p), uanops_core::stale::summary(patch::stale_in(s, x)), p.muted)))));
        for (i, x) in &bad {
            list = list.child(item(*i, project::PACKAGES, x, el(), x.scan_problem.clone().unwrap(), p.warn));
        }
        return side.child(t("Nothing selected", inter(19.0, 600.0), p.text))
            .child(body("Select a package to see which projects are behind and how each one is fixed.", p.muted).w(INNER).wrap())
            .children(old)
            .children((!bad.is_empty()).then(|| t(format!("{} not fully scanned", count(bad.len(), "project", "projects")), STRONG, p.text)))
            .child(rest(list, narrow()))
            .children(patch::several(s, Which::Suggested, p));
    };
    let mut why: Vec<&String> = g.updates.iter().flat_map(|u| &u.titles).collect();
    why.sort();
    why.dedup();
    let more = why.len().saturating_sub(4);
    for u in &g.updates {
        let Some(i) = s.apps.iter().position(|x| x.id == u.project) else { continue };
        let from = u.from.clone().unwrap_or_else(|| "Not installed".into());
        let step = t(format!("{from} to {}", u.aim()), SMALL, if u.severity.is_some() { p.text } else { p.muted });
        let step = if u.fix == Some(Fix::None) || matches!(u.fix, Some(Fix::Parent { .. })) { t(from, SMALL, p.muted) } else { step };
        let how = match u.severity {
            Some(v) => [capital(v.word()), method(u)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". "),
            None => method(u),
        };
        let how = u.held_why().filter(|_| !u.held).map_or(how, |w| format!("{}. {w}", capital(u.severity.map_or("update", |v| v.word()))));
        let how = patch::late(s, u).map_or(how, |k| format!("{}. {}", k.what(), k.when()));
        list = list.child(item(i, project::PACKAGES, &s.apps[i], step, how, if u.holders.is_empty() || u.held { u.severity.map_or(p.muted, |v| severity_color(v, p)) } else { p.muted }));
    }
    side.child(t(g.package.clone(), inter(19.0, 600.0), p.text).w(INNER).wrap())
        .children((!why.is_empty()).then(|| col().gap(6.0).children(why.into_iter().take(4).map(|w| body(w.clone(), p.text).w(INNER).wrap()))
            .children((more > 0).then(|| body(format!("And {more} more."), p.muted)))))
        .child(rest(list, narrow()))
        .children(patch::several(s, Which::Package(g.package.clone()), p))
}

/// The end of what the server printed, following along.
/// `find` leaves only the lines with that text.
pub(super) fn output(s: &State, x: &App, log: &str, find: &str, p: &Pal) -> El {
    const LINES: usize = 300;
    let server = log == x.id;
    let text = if s.log.0 == log { s.log.1.trim_end() } else { "" };
    let find = find.trim().to_lowercase();
    let all: Vec<&str> = text.lines().filter(|l| find.is_empty() || l.to_lowercase().contains(&find)).collect();
    let mut lines = col().px(14.0).py(10.0).gap(3.0);
    if all.is_empty() {
        lines = lines.child(body(if find.is_empty() { if server { "Nothing yet. Output appears here once UanOps has started this project." } else { "Nothing yet. What an update installs and checks appears here." } } else { "No lines with that." }, p.muted).wrap());
    }
    for l in &all[all.len().saturating_sub(LINES)..] {
        // An empty text would collapse the line.
        lines = lines.child(t(if l.is_empty() { " " } else { l }, inter(12.5, 400.0), p.text).wrap());
    }
    let goes_on = if server { x.ours } else { s.patching.now.contains_key(&x.id) };
    let note = if all.is_empty() { "" } else if goes_on { "Following the end" } else if server { "Last run" } else { "" };
    let whole = all.join("\n");
    let id = x.id.clone();
    let end = (!all.is_empty()).then(|| copy("cp-log", s, "", "Copy the output", p, move |s| super::copy::safe(s, &id, &whole)));
    panel_with(if server { "Server output" } else { "Last update" }, note, end, p).min_h(0.0).child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(lines))
}
