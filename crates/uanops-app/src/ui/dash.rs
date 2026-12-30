//! The dashboard on real projects.
use super::live::{ago, changes, checking, count, notice, open, refresh, server, show_only};
use super::table::{sort, th, words};
use super::*;
use crate::launch::With;
use crate::live::{act, launch, open_add, scan};
use std::cmp::Reverse;
use uanops_core::control::Action;
use uanops_core::packages::{Fix, Severity, Size, now_ms};
use uanops_core::patch::Stage;
use uanops_core::when;

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Such as 31 December.
pub(super) fn date(s: &State, ms: u64) -> String {
    let (_, month, day) = when::civil(when::day(ms, s.offset_ms));
    format!("{day} {}", MONTHS[month as usize - 1])
}
fn today(s: &State) -> u64 {
    when::day(now_ms(), s.offset_ms)
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let (_, month, day) = when::civil(today(s));
    let mut note = format!("{} {day} {}", DAYS[when::weekday(today(s)) as usize], MONTHS[month as usize - 1]);
    if let Some(t) = s.scans.values().flatten().map(|c| c.scanned_ms).min() {
        note += &format!(", oldest scan {}", ago(t));
    }
    let scan_all = match s.scanning {
        Some((done, all)) => secondary("scanning", &format!("Scanning, {done} of {all}"), p),
        None => primary("scan", "Scan all").on_press(|s: &mut State| scan(s, true)),
    };
    let sized = |e: El, share: f32| e.w(0.0).grow(share).min_w(190.0);
    col().px(20.0).pt(18.0).gap(12.0)
        .child(header("Dashboard", &note, p).child(refresh(s, p)).child(secondary("add-project", "Add project", p).on_press(open_add)).children(safety::runs(s, (0..s.apps.len()).collect(), p)).child(scan_all))
        .children(s.notice.iter().map(|_| notice(s, p)))
        .child(col().key("dash").grow(1.0).h(0.0).scroll(ScrollSpec::default()).child(col().gap(12.0).pb(18.0)
            .child(totals(s, p))
            .child(fleet(s, p, "Filled dot is running. Plain numbers are updates waiting.", |x, p| state(s, x, p)))
            .children(if table::narrow() {
                let two = || row().gap(12.0).items_stretch();
                vec![attention(s, p), running(s, p), two().child(sized(machine(s, p), 1.0)).child(sized(sizes(s, p), 1.0)), two().child(sized(applied(s, p), 1.0)).child(sized(logs::recent(s, 5, p), 1.7))]
            } else {
                vec![row().gap(12.0).items_start().child(attention(s, p).w(0.0).grow(1.6).shrink()).child(running(s, p).w(0.0).grow(1.0).min_w(430.0)),
                    row().gap(12.0).items_stretch().child(sized(machine(s, p), 1.0)).child(sized(sizes(s, p), 1.0)).child(sized(applied(s, p), 1.1)).child(sized(logs::recent(s, 5, p), 1.7))]
            })))
}

/// The one thing worth saying about a project in a narrow cell.
fn state(s: &State, x: &App, p: &Pal) -> (String, Color) {
    if x.checking { ("Checking".into(), p.muted) }
    else if x.problem.is_some() { ("Unreachable".into(), p.bad) }
    else if x.crashed.is_some() { ("Crashed".into(), p.bad) }
    else if x.fix() > 0 { (x.risk(), x.risk_color(p)) }
    else if x.changed + x.ahead + x.behind > 0 { changes(x, p) }
    else if x.updates > 0 { (x.updates.to_string(), p.muted) }
    else if matches!(s.scans.get(&x.id), Some(Ok(_))) { ("Current".into(), p.muted) }
    else { changes(x, p) }
}

fn totals(s: &State, p: &Pal) -> El {
    let n = |f: fn(&App) -> bool| s.apps.iter().filter(|x| f(x)).count();
    let sum = |f: fn(&App) -> u32| s.apps.iter().map(f).sum::<u32>();
    let (dirty, push, lost) = (n(|x| x.changed > 0), n(|x| x.ahead > 0), n(|x| x.problem.is_some()));
    // Leads to just the projects that were counted.
    let those = |what: &str, f: fn(&App) -> bool| -> Go { Box::new(show_only(what, &(0..s.apps.len()).filter(|&i| f(&s.apps[i])).collect::<Vec<_>>())) };
    let (critical, fix, updates, behind) = (sum(|x| x.critical), sum(App::fix), sum(|x| x.updates), n(|x| x.updates > 0));
    let (overrides, quiet) = overrides(s);
    let mut strip = vec![(s.apps.len().to_string(), if s.apps.len() == 1 { "project" } else { "projects" }, "Checking ports and git".into(), p.text, go_to(1))];
    if !checking(s) {
        strip = vec![
            (format!("{} of {}", n(|x| x.on), s.apps.len()), "running", format!("{} of memory", memory(s.apps.iter().filter(|x| x.ours).map(|x| x.mem).sum())), p.text, those("Running", |x| x.on)),
            (dirty.to_string(), "uncommitted", format!("{} changed", count(sum(|x| x.changed) as usize, "file", "files")), if dirty > 0 { p.warn } else { p.text }, those("Uncommitted", |x| x.changed > 0)),
            (push.to_string(), "to push", count(sum(|x| x.ahead) as usize, "commit", "commits"), p.text, those("Not pushed", |x| x.ahead > 0)),
        ];
        if lost > 0 {
            strip.push((lost.to_string(), "unreachable", "Folder or host missing".into(), p.bad, those("Unreachable", |x| x.problem.is_some())));
        }
    }
    if let (true, Some((done, all))) = (s.scans.is_empty(), s.scanning) {
        strip.push((format!("{done} of {all}"), "scanned", "Scanning packages".into(), p.text, go_to(PATCHES)));
    } else if s.scans.is_empty() {
        strip.push(("Not scanned".into(), "", "Scan all looks for updates".into(), p.muted, go_to(PATCHES)));
    } else {
        let held = s.groups.iter().flat_map(|g| &g.updates).filter(|u| u.held).count();
        let held = if held > 0 { format!(", {held} on hold") } else { String::new() };
        strip.insert(1, (fix.to_string(), "vulnerabilities", format!("{critical} critical, {} other", fix - critical), if critical > 0 { p.bad } else if fix > 0 { p.warn } else { p.text }, go_to(SECURITY)));
        strip.insert(2, (updates.to_string(), "updates", format!("{}{held}", count(behind, "project", "projects")), p.text, go_to(PATCHES)));
        strip.push((overrides.to_string(), "overrides", format!("{quiet} may not be needed"), p.text, go_to(SECURITY)));
    }
    numbers(strip, p)
}

fn memory(mb: u32) -> String {
    if mb < 1024 { format!("{mb} MB") } else { format!("{:.1} GB", mb as f32 / 1024.0) }
}
/// All of them, and those that may not be needed: what CVE Lite says, as on Security, or else those without a reported vulnerability.
fn overrides(s: &State) -> (usize, usize) {
    let scanned = s.apps.iter().filter_map(|x| Some((x, s.scans.get(&x.id)?.as_ref().ok()?)));
    scanned.fold((0, 0), |(all, quiet), (x, c)| {
        let n = if safety::looked_over(s, c) { safety::notes(s, x, Some(c)).iter().filter(|h| h.rule == NEEDLESS).count() } else { c.overrides.iter().filter(|o| o.quiet).count() };
        (all + c.overrides.len(), quiet + n)
    })
}
const NEEDLESS: &str = "OA009";

/// Something to do. What comes first is most urgent.
struct Job {
    rank: (u8, Reverse<u32>),
    label: &'static str,
    color: Color,
    what: String,
    why: String,
    verb: &'static str,
    go: Box<dyn Fn(&mut State)>,
}

/// "Tidepool", "Tidepool and Orchard", "Tidepool and 4 more".
fn names(all: &[&str]) -> String {
    match all {
        [] => String::new(),
        [one] => one.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, rest @ ..] => format!("{a} and {} more", rest.len()),
    }
}

fn jobs(s: &State, p: &Pal) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    let mut add = |rank: u8, n: usize, label, color, what: String, why: String, verb, go: Box<dyn Fn(&mut State)>| out.push(Job { rank: (rank, Reverse(n as u32)), label, color, what, why, verb, go });
    let page = |n: usize| -> Go { go_to(n) };
    let mut ready = Vec::new();
    // One cause, such as a WSL that does not start, can be behind many.
    let mut lost: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, x) in s.apps.iter().enumerate() {
        if let Some(e) = &x.problem {
            match lost.iter_mut().find(|(why, _)| why == e) {
                Some((_, all)) => all.push(i),
                None => lost.push((e, vec![i])),
            }
        } else if let Some(e) = &x.crashed {
            add(1, 1, "Crashed", p.bad, x.name.clone(), e.clone(), "Logs", Box::new(open(i, project::OUTPUT)));
        } else if x.silent {
            add(1, 0, "Port closed", p.warn, x.name.clone(), format!("Running for {}, but nothing answers on port {}", x.up, x.port), "Logs", Box::new(open(i, project::OUTPUT)));
        }
        if let Some(e) = browser::first(s, x).filter(|_| x.on) {
            add(4, browser::errors(s, x), "Browser", p.warn, x.name.clone(), e, "Logs", Box::new(open(i, project::OUTPUT)));
        }
        match s.patching.waiting(&x.id) {
            Some(w) if w.stage == Stage::Interrupted => add(1, 2, "Cut short", p.bad, format!("Put {} back", x.name), if w.stuck.is_some() { "An update could not be put back" } else { "An update was stopped halfway" }.into(), "Review", Box::new(open(i, project::PACKAGES))),
            Some(w) => match w.doubt() {
                Some(why) => add(2, 1, "Broken", p.bad, format!("Look at the update of {}", x.name), why, "Review", Box::new(open(i, project::PACKAGES))),
                None => ready.push((i, w)),
            },
            None => {}
        }
    }
    for (why, all) in lost {
        let who: Vec<&str> = all.iter().map(|&i| s.apps[i].name.as_str()).collect();
        add(0, all.len(), "Unreachable", p.bad, names(&who), why.into(), "Open", if all.len() == 1 { Box::new(open(all[0], 0)) } else { Box::new(show_only("Unreachable", &all)) });
    }
    // The same package can ask in many projects, and one answer can do for all.
    let mut asks: std::collections::BTreeMap<&str, Vec<usize>> = Default::default();
    for (i, x) in s.apps.iter().enumerate() {
        for (name, _) in x.project.iter().flat_map(|q| uanops_core::builds::waiting(q, s.settings.rules.build_rule)) {
            asks.entry(name).or_default().push(i);
        }
    }
    for (name, all) in asks {
        let who: Vec<&str> = all.iter().map(|&i| s.apps[i].name.as_str()).collect();
        add(2, all.len(), "Answer", p.warn, format!("May {name} run its install script?"), format!("An update of {} waits for it", names(&who)), "Review", Box::new(open(all[0], project::PACKAGES)));
    }
    // An update that waits comes before what is only outdated: the rest could hide it for weeks.
    if let [(i, w)] = ready[..] {
        let packages: Vec<&str> = w.changes.iter().map(|c| c.package.as_str()).collect();
        add(2, 0, "Ready to try", p.text, format!("Commit {}", s.apps[i].name), format!("Updated {}", names(&packages)), "Review", Box::new(open(i, project::PACKAGES)));
    } else if !ready.is_empty() {
        let who: Vec<&str> = ready.iter().map(|(i, _)| s.apps[*i].name.as_str()).collect();
        add(2, 0, "Ready to try", p.text, format!("Commit {} updates", ready.len()), format!("In {}", names(&who)), "Commit", Box::new(commit::show));
    }
    for g in s.groups.iter().filter(|g| g.severity >= Some(Severity::High)) {
        let hit: Vec<_> = g.updates.iter().filter(|u| u.severity >= Some(Severity::High)).collect();
        let who: Vec<&str> = hit.iter().filter_map(|u| s.apps.iter().find(|x| x.id == u.project)).map(|x| x.name.as_str()).collect();
        let fixable = hit.iter().any(|u| !u.held && u.fix != Some(Fix::None) && u.holders.is_empty() && patch::late(s, u).is_none());
        let title = hit.iter().find_map(|u| u.titles.first()).cloned().unwrap_or_default();
        let name = g.package.clone();
        let show: Box<dyn Fn(&mut State)> = Box::new(move |s: &mut State| (s.page, s.package) = (PATCHES, Some(name.clone())));
        let worst = if g.severity == Some(Severity::Critical) { ("Critical", p.bad) } else { ("High", p.warn) };
        if fixable {
            add(if worst.0 == "Critical" { 3 } else { 4 }, hit.len(), worst.0, worst.1, format!("Update {} in {}", g.package, names(&who)), title, "Review", show);
        } else {
            let why = if hit.iter().any(|u| u.held) { "On hold, and vulnerable".into() } else if hit.iter().any(|u| patch::late(s, u).is_some()) { "The fix is too new for now".into() } else { hit.iter().find_map(|u| u.held_back()).unwrap_or_else(|| "No fixed version yet".into()) };
            add(5, hit.len(), "Decide", worst.1, format!("{} in {}", g.package, names(&who)), why, "Look", show);
        }
    }
    // Changes an update made are that update's.
    let git = |f: fn(&App) -> u32| -> Vec<usize> { (0..s.apps.len()).filter(|&i| f(&s.apps[i]) > 0 && s.patching.waiting(&s.apps[i].id).is_none()).collect() };
    type Kind = (u8, &'static str, Color, fn(&App) -> u32, &'static str, &'static str);
    let kinds: [Kind; 3] = [(6, "Uncommitted", p.warn, |x| x.changed, "changed file", "changed files"), (7, "Behind", p.muted, |x| x.behind, "commit to pull", "commits to pull"), (8, "Not pushed", p.muted, |x| x.ahead, "commit to push", "commits to push")];
    for (rank, label, color, f, one, many) in kinds {
        let all = git(f);
        let who: Vec<&str> = all.iter().map(|&i| s.apps[i].name.as_str()).collect();
        let n: u32 = all.iter().map(|&i| f(&s.apps[i])).sum();
        if let Some(&first) = all.first() {
            add(rank, 0, label, color, names(&who), count(n as usize, one, many), "Look", if all.len() == 1 { Box::new(open(first, project::GIT)) } else { Box::new(show_only(label, &all)) });
        }
    }
    let dead = lint::all(s);
    if let Some(&first) = dead.first() {
        let who: Vec<&str> = dead.iter().map(|&i| s.apps[i].name.as_str()).collect();
        add(9, 1, "No lint", p.muted, format!("Set up a linter in {}", names(&who)), "Its lint script cannot run".into(), "Set up", Box::new(open(first, project::LINT)));
    }
    // Right after what cannot be reached: without these, projects do not start.
    for (gone, what, why) in needs::jobs(&s.needs.all) {
        let (rank, label, color) = if gone { (0, "Missing", p.bad) } else { (6, "Too old", p.warn) };
        add(rank, 0, label, color, what, why, "Settings", page(PREFERENCES));
    }
    for (rank, what, why) in archive::jobs(s) {
        let (label, color) = match rank { 3 => ("Critical", p.bad), 4 => ("High", p.warn), _ => ("Archived", p.warn) };
        add(rank, 1, label, color, what, why, "Look", Box::new(archive::show));
    }
    let quiet = overrides(s).1;
    for tool in uanops_core::tools::all() {
        if let Some(to) = s.plugins.known.get(tool.id).and_then(|x| x.to.as_ref()) {
            add(9, 0, "Tool", p.muted, format!("Update {} to {to}", tool.name), tool.does.into(), "Settings", page(PREFERENCES));
        } else if let Some(x) = s.plugins.known.get(tool.id).and_then(|x| x.soon.as_ref()) {
            add(9, 0, "Tool", p.muted, format!("{} {} is out", tool.name, x.version), {
                // Short: in a small window there is little room for it.
                let on = date(s, x.from_ms());
                format!("Offered {}", &on[..on.find(' ').map_or(on.len(), |n| n + 4)])
            }, "Settings", page(PREFERENCES));
        }
    }
    // Scans go by it without a word when it is old, so that is said here.
    if let Some(Some(at)) = s.plugins.base.filter(|_| s.settings.rules.offline && !s.settings.off.contains("cve-lite")) && uanops_core::packages::now_ms().saturating_sub(at) > uanops_core::tools::BASE_OLD_MS {
        add(6, 0, "Tool", p.warn, "Update the vulnerability database".into(), format!("CVE Lite goes by it, and it is from {}", live::ago(at)), "Settings", page(PREFERENCES));
    }
    if quiet > 0 {
        add(9, 0, "Clean up", p.muted, format!("Look over {}", count(quiet, "override", "overrides")), "They may no longer be needed".into(), "Look", Box::new(|s: &mut State| {
            to_page(s, SECURITY);
            s.problem = Some(format!("rule {NEEDLESS}"));
        }));
    }
    let easy: Vec<_> = s.groups.iter().flat_map(|g| &g.updates).filter(|u| !u.held && u.severity.is_none() && u.size == Size::Patch && patch::late(s, u).is_none()).collect();
    if !easy.is_empty() {
        let mut who: Vec<&str> = easy.iter().map(|u| u.project.as_str()).collect();
        who.sort();
        who.dedup();
        add(10, 0, "Routine", p.muted, format!("Take {}", count(easy.len(), "patch-level update", "patch-level updates")), format!("In {}, the smallest step", count(who.len(), "project", "projects")), "Review", Box::new(|s: &mut State| (s.page, s.package) = (PATCHES, None)));
    }
    out.sort_by_key(|j| j.rank);
    out
}

fn attention(s: &State, p: &Pal) -> El {
    const ROWS: usize = 5;
    let jobs = jobs(s, p);
    let all = jobs.len();
    let more = (all > ROWS).then(|| link("all-jobs".into(), &if s.all_jobs { "Show fewer".into() } else { format!("Show all {all}") }, p).on_press(|s: &mut State| s.all_jobs = !s.all_jobs));
    let mut out = col().radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(36.0).px(14.0).items_center().child(t("Needs attention", STRONG, p.text).grow(1.0)).children(more));
    if jobs.is_empty() {
        out = out.child(line(p).child(body(if checking(s) { "Checking" } else { "Nothing needs you now." }, p.muted)));
    }
    // By what it says, not by its place: the list changes by itself, and a press must never reach the line that takes its place.
    let mut seen = std::collections::HashSet::new();
    for (i, j) in jobs.into_iter().take(if s.all_jobs { all } else { ROWS }).enumerate() {
        let key = format!("att-{}-{}", j.label, j.what);
        let key = if seen.insert(key.clone()) { key } else { format!("{key}-{i}") };
        out = out.child(line(p).key(key).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(format!("{}: {}", j.verb, j.what)).on_press(j.go)
            .child(row().w(100.0).child(chip(j.label.into(), j.color)))
            .child(t(j.what, inter(13.5, 500.0), p.text).w(0.0).grow(1.4).shrink().truncate())
            .child(body(j.why, p.muted).w(0.0).grow(1.0).shrink().truncate())
            .child(right(70.0, small_look(j.verb, p))));
    }
    out
}

fn running(s: &State, p: &Pal) -> El {
    const W: [f32; 4] = [44.0, 64.0, 60.0, 104.0];
    // Uptime and memory together, for what has neither.
    const BOTH: f32 = W[1] + W[2] + 10.0;
    let mut out = panel("Running now", "", p);
    let mut on: Vec<(usize, &App)> = s.apps.iter().enumerate().filter(|(_, x)| x.on).collect();
    sort(s, "running", &mut on, |c, (_, a), (_, b)| match c {
        0 => words(&a.name, &b.name),
        1 => a.port.cmp(&b.port),
        2 => a.up_ms.cmp(&b.up_ms),
        _ => a.mem.cmp(&b.mem),
    });
    if on.is_empty() {
        return out.child(line(p).child(body(if checking(s) { "Checking" } else { "Nothing is running." }, p.muted)));
    }
    out = out.child(line(p).gap(10.0).h(28.0).child(el().w(7.0)).child(row().grow(1.0).child(th(s, "running", 0, "Project", false, p))).child(right(W[0], th(s, "running", 1, "Port", false, p)))
        .child(right(W[1], th(s, "running", 2, "Uptime", true, p))).child(right(W[2], th(s, "running", 3, "Memory", true, p))).child(el().w(W[3])));
    for (i, x) in on {
        let r = line(p).gap(10.0).key(format!("run-{i}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(x.name.clone()).on_press(open(i, 0))
            .child(dot(!x.starting && !x.silent, p)).child(underlined(&x.name, inter(13.5, 500.0), p.text, p).w(0.0).grow(1.0).shrink().truncate())
            .child(right(W[0], body(x.port.to_string(), p.muted)));
        let busy = s.busy.get(&x.id);
        let r = match busy {
            Some(doing) => r.child(right(BOTH, body(*doing, p.muted))),
            None if x.ours => r.child(right(W[1], body(if x.starting { server(s, x, p).0.into() } else { x.up.clone() }, p.muted))).child(right(W[2], body(format!("{} MB", x.mem), p.muted))),
            None => r.child(right(BOTH, body("Started elsewhere", p.muted))),
        };
        let mut does = row().w(W[3]).gap(6.0).justify_end();
        if !x.starting && !x.silent {
            does = does.child(link(format!("browse-{i}"), "Open", p).label(format!("Open {} in the browser", x.name)).on_press(move |s: &mut State| launch(s, i, With::Browser)));
        }
        if x.ours && busy.is_none() {
            does = does.child(link(format!("stop-{i}"), "Stop", p).label(format!("Stop {}", x.name)).on_press(move |s: &mut State| act(s, i, Action::Stop)));
        }
        out = out.child(r.child(does));
    }
    out
}

fn machine(s: &State, p: &Pal) -> El {
    let (name, load) = match &s.machine {
        Some((name, Some(load))) => (name, load),
        Some((name, None)) => return panel(name, "", p).child(line(p).child(body("Could not be read.", p.muted))),
        None => return panel("This machine", "", p).child(line(p).child(body(if s.apps.is_empty() { "No projects yet." } else { "Checking" }, p.muted))),
    };
    let of = |(used, all): (u64, u64)| {
        let gb = |kb: u64| kb as f64 / 1_048_576.0;
        let (used, all) = (gb(used), gb(all));
        (if all < 100.0 { format!("{used:.1} of {all:.1} GB") } else { format!("{used:.0} of {all:.0} GB") }, (used / all.max(0.001)) as f32)
    };
    let ((mem, m), (disk, d)) = (of(load.memory), of(load.disk));
    bars(name, "", vec![("Processor", format!("{:.0}%", load.cpu * 100.0), load.cpu), ("Memory", mem, m), ("Disk", disk, d)], p)
        .key("machine").hover(p.muted.alpha(0.05)).focusable(true).role("button").label("Housekeeping").on_press(|s: &mut State| s.page = TIDY)
}

fn sizes(s: &State, p: &Pal) -> El {
    let mut n = [0u32; 3];
    let mut none = 0;
    for u in s.groups.iter().flat_map(|g| &g.updates).filter(|u| !u.held && patch::late(s, u).is_none()) {
        if u.fix == Some(Fix::None) { none += 1 } else { n[u.size as usize] += 1 }
    }
    if s.scans.is_empty() {
        return panel("Updates by size", "", p).child(line(p).child(body(if s.scanning.is_some() { "Scanning" } else { "Not scanned yet." }, p.muted)));
    }
    let most = n.into_iter().max().unwrap_or(0).max(1) as f32;
    let note = if none > 0 { format!("{none} without a fix") } else { format!("{} in all", n.iter().sum::<u32>()) };
    let rows = ["Patch", "Minor", "Major, may break"].into_iter().zip(n).map(|(name, n)| (name, n.to_string(), n as f32 / most)).collect();
    bars("Updates by size", &note, rows, p).key("sizes").hover(p.muted.alpha(0.05)).focusable(true).role("button").label("Updates by size").on_press(go_to(PATCHES))
}

fn applied(s: &State, p: &Pal) -> El {
    let all = s.patching.past.values().flatten().filter(|u| u.kept() && u.linted.is_none()).map(|u| (when::day(u.at_ms, s.offset_ms), u.changes.iter().filter(|c| c.mended.is_none()).count() as u32));
    let weeks: Vec<(String, u32)> = when::weekly(all, today(s), 12).into_iter().map(|(day, n)| {
        let (_, m, d) = when::civil(day);
        (format!("{d} {}", &MONTHS[m as usize - 1][..3]), n)
    }).collect();
    weekly(s, "Updates applied", &weeks, p)
}
