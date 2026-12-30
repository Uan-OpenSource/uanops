//! Updating one project from its Packages tab, and several from Patches.
use super::live::{ago, capital, count, open};
use super::project::{PACKAGES, sure};
use super::*;
use crate::live::{Finish, finish, install_tool, patch, reinstall, stop_patching};
use uanops_core::host::Cancel;
use uanops_core::packages::{Size, Update};
use uanops_core::patch::{Check, Checks, Patch, FAILED_ALREADY, FAILS_STILL, Reinstalled, Skipped, Stage, change, suggested, too_new};
use uanops_core::tools::{About, Fared, GATES};
use uanops_core::stale::{Stale, summary};
use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

#[derive(Default)]
pub struct Patching {
    /// Ticked packages by project; the suggested ones until something is ticked.
    pub ticks: HashMap<String, BTreeSet<String>>,
    /// What is happening to each project being updated, or waiting for its turn.
    pub now: HashMap<String, String>,
    pub past: HashMap<String, Vec<Patch>>,
    /// Why the last try changed nothing.
    pub failed: HashMap<String, (&'static str, String)>,
    /// What the last reinstall did, until it is dismissed.
    pub reinstalled: HashMap<String, Reinstalled>,
    /// The open project and its checks.
    pub checks: Option<(String, Result<Checks, String>)>,
    /// What was done so far for each project being updated.
    pub steps: HashMap<String, Vec<Step>>,
    /// The running times as last drawn.
    pub second: u64,
    pub cancel: Cancel,
}

pub struct Step {
    pub text: String,
    pub begun: Instant,
    pub result: String,
}
impl Step {
    pub fn begin(text: &str) -> Self {
        Self { text: text.into(), begun: Instant::now(), result: String::new() }
    }
}
fn clock(seconds: u64) -> String {
    if seconds < 60 { format!("{seconds}s") } else { format!("{}m {:02}s", seconds / 60, seconds % 60) }
}

impl Patching {
    /// Changes whenever a running time on screen does.
    pub fn seconds(&self) -> u64 {
        self.now.keys().filter_map(|id| self.steps.get(id)?.last()).map(|l| l.begun.elapsed().as_secs() + 1).sum()
    }
    /// The update that is in the folder and not committed, or was interrupted.
    pub fn waiting(&self, id: &str) -> Option<&Patch> {
        self.past.get(id)?.first().filter(|p| [Stage::Applied, Stage::Interrupted].contains(&p.stage))
    }
}

/// What keeps this update back until it is older.
pub(super) fn late<'a>(s: &'a State, u: &Update) -> Option<&'a Skipped> {
    let p = s.apps.iter().find(|x| x.id == u.project)?.project.as_ref()?;
    too_new(s.patching.past.get(&u.project).map_or(&[], |l| &l[..]), s.scans.get(&u.project)?.as_ref().ok()?, p, u)
}
/// The older version it goes to until the newest one can be installed.
pub(super) fn older(s: &State, u: &Update) -> Option<String> {
    let p = s.apps.iter().find(|x| x.id == u.project)?.project.as_ref()?;
    let k = uanops_core::patch::meanwhile(s.scans.get(&u.project)?.as_ref().ok()?, p, u)?;
    Some(format!("Goes to {} now, {} in {}h", k.took.as_ref()?, k.version, k.hours()))
}
/// Whether it can be made now.
fn can(s: &State, u: &Update) -> bool {
    change(u).is_ok() && late(s, u).is_none()
}

pub(super) fn ticked(s: &State, u: &Update) -> bool {
    can(s, u) && s.patching.ticks.get(&u.project).map_or_else(|| suggested(u), |t| t.contains(&u.package))
}

fn mine<'a>(s: &'a State, id: &'a str) -> impl Iterator<Item = &'a Update> {
    s.groups.iter().flat_map(|g| &g.updates).filter(move |u| u.project == id)
}

/// Updates cannot be chosen while one is being made or waits for a decision.
fn settled(s: &State, x: &App) -> bool {
    !s.patching.now.contains_key(&x.id) && s.patching.waiting(&x.id).is_none()
}

/// `mark` is how high the mark in it is, if there is one: flat when only some of the rows are ticked.
pub(super) fn checkbox(key: String, label: String, mark: Option<f32>, p: &Pal) -> El {
    let edge = if mark.is_some() { lime() } else { p.muted };
    let e = tip(lively(row().key(key.clone())).size(16.0, 16.0).center().radius(4.0).fill(if mark.is_some() { lime() } else { p.page }).border(1.0, edge)
        .focusable(true).role("checkbox").label(label).children(mark.map(|h| el().size(8.0, h).radius(h.min(2.0) / 2.0 + 0.5).fill(ink()))), &key);
    // A flat mark stands for some of them.
    if mark == Some(2.0) { e.checked_mixed() } else { e.checked(mark.is_some()) }
}

/// Whether it is among those chosen all at once: not what has to be forced on a package that does not accept it.
pub(super) fn easy(s: &State, u: &Update) -> bool {
    can(s, u) && u.holders.is_empty()
}

/// Everything that can be updated, new major versions too. What is on hold, too new, held back or has no fix stays out.
pub fn tick_every(s: &mut State, id: &str) {
    let all = mine(s, id).filter(|u| easy(s, u)).map(|u| u.package.clone()).collect();
    s.patching.ticks.insert(id.into(), all);
}

/// Ticks every update, or none when all are.
pub(super) fn tick_all(s: &State, x: &App, p: &Pal) -> El {
    let space = row().w(18.0);
    let all = mine(s, &x.id).filter(|u| easy(s, u)).count();
    if !settled(s, x) || all == 0 {
        return space;
    }
    let on = mine(s, &x.id).filter(|u| easy(s, u) && ticked(s, u)).count();
    let id = x.id.clone();
    let label = if on == all { "Select none".into() } else { format!("Select all {all} updates, {on} selected") };
    space.child(checkbox("every-update".into(), label, match on { 0 => None, n if n == all => Some(8.0), _ => Some(2.0) }, p)
        .on_press(move |s: &mut State| if on == all { drop(s.patching.ticks.insert(id.clone(), BTreeSet::new())) } else { tick_every(s, &id) }))
}

pub(super) fn tick(s: &State, x: &App, u: &Update, p: &Pal) -> El {
    let space = row().w(18.0);
    if !settled(s, x) || !can(s, u) {
        return space;
    }
    let on = ticked(s, u);
    let (id, name) = (u.project.clone(), u.package.clone());
    space.child(checkbox(format!("tick-{name}"), format!("{} {name}{}", if u.holders.is_empty() { "Update" } else { "Force" }, if on { ", selected" } else { "" }), on.then_some(8.0), p)
        .on_press(move |s: &mut State| {
            let mut now: BTreeSet<String> = mine(s, &id).filter(|u| ticked(s, u)).map(|u| u.package.clone()).collect();
            if !now.remove(&name) {
                now.insert(name.clone());
            }
            s.patching.ticks.insert(id.clone(), now);
        }))
}

/// The ticked updates.
pub(crate) fn chosen(s: &State, x: &App) -> Vec<Update> {
    mine(s, &x.id).filter(|u| ticked(s, u)).cloned().collect()
}

/// How many ticked packages can be updated now.
pub(super) fn ready(s: &State, x: &App) -> usize {
    if x.on || lacks(s, x).is_some() || s.busy.contains_key(&x.id) || !settled(s, x) { 0 } else { mine(s, &x.id).filter(|u| ticked(s, u)).count() }
}

/// The tool that has to let every install here through, when it is not there. Nothing can be updated until it is.
pub(super) fn lacks(s: &State, x: &App) -> Option<&'static About> {
    let gates = &x.project.as_ref()?.gates;
    let seen = &s.scans.get(&x.id)?.as_ref().ok()?.tools;
    GATES.iter().map(|g| g.about()).find(|g| gates.contains(g.id) && seen.get(g.id) == Some(&Fared::NotInstalled))
}

/// The security fixes that need no decision: not a new major version, not held back, on hold or too new.
pub(super) fn plain_fixes<'a>(s: &'a State, id: &'a str) -> impl Iterator<Item = &'a Update> {
    mine(s, id).filter(|u| can(s, u) && suggested(u))
}
/// Why updates or fixes cannot begin now, if they cannot.
pub(super) fn blocked(s: &State, x: &App) -> Option<&'static str> {
    if s.patching.now.contains_key(&x.id) {
        Some("Working on it. See Packages.")
    } else if s.patching.waiting(&x.id).is_some() {
        Some("Commit or undo the last update first, on Packages.")
    } else if x.on {
        Some("Stop the project first: an install changes files the server is using.")
    } else if lacks(s, x).is_some() {
        Some("Safe Chain is turned on here but not installed. Install it on Packages first.")
    } else {
        s.busy.contains_key(&x.id).then_some("Working on it.")
    }
}
/// Installs these updates, and shows how that goes.
pub(super) fn fix(s: &mut State, i: usize, only: Option<&str>) {
    let jobs = s.apps[i].project.clone().map(|q| { let us = plain_fixes(s, &q.id).filter(|u| only.is_none_or(|o| u.package == o)).cloned().collect::<Vec<_>>(); (q, us) });
    let Some(job) = jobs.filter(|j| !j.1.is_empty()) else { return };
    super::live::open(i, super::project::PACKAGES)(s);
    patch(s, vec![job]);
}

/// Updates the ticked packages of one project.
pub(super) fn update(s: &mut State, i: usize) {
    let jobs = s.apps[i].project.clone().map(|q| { let us = mine(s, &q.id).filter(|u| ticked(s, u)).cloned().collect(); (q, us) });
    patch(s, jobs.into_iter().collect());
}

/// Under the table: what is ticked, what will be checked, and the button.
pub(super) fn bar(s: &State, x: &App, p: &Pal) -> Option<El> {
    if !settled(s, x) {
        return None;
    }
    if let Some(tool) = lacks(s, x).filter(|_| mine(s, &x.id).next().is_some()) {
        let text = format!("{0} has to check every install here, but it is not installed. Install it, or turn off Check with {0} in this project's settings.", tool.name);
        let end = match s.busy.get(tool.id) {
            Some(doing) => row().gap(8.0).items_center().child(spinner(p)).child(body(*doing, p.text)),
            None => primary(&format!("install-{}", tool.id), &format!("Install {}", tool.name)).on_press(move |s: &mut State| install_tool(s, tool)),
        };
        return Some(row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(text, p.warn).grow(1.0).shrink().wrap())
            .child(link("project-settings".into(), "Settings", p).on_press(|s: &mut State| s.tab = super::project::SETTINGS)).child(end));
    }
    let n = mine(s, &x.id).filter(|u| ticked(s, u)).count();
    let known = s.patching.checks.as_ref().filter(|c| c.0 == x.id).and_then(|c| c.1.as_ref().ok());
    let checks = known.map_or(String::new(), |c| c.run.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().join(", "));
    let left: &[String] = known.map_or(&[], |c| &c.left_out);
    let text = match (x.on, n) {
        (true, _) => "Stop the project to update it: an install changes files the server is using.".to_string(),
        (_, 0) if !mine(s, &x.id).any(|u| can(s, u)) => "Nothing can be updated right now.".into(),
        (_, 0) => "Tick the packages to update.".into(),
        _ if checks.is_empty() && !left.is_empty() => format!("Nothing to run before and after. Left out, because it may change more than this folder: {}", left.join(", ")),
        _ if checks.is_empty() => "It has no checks to run. Try it yourself before you commit.".into(),
        _ if !left.is_empty() => format!("Runs before and after: {checks}. Not run, because it may change more than this folder: {}", left.join(", ")),
        _ => format!("Runs before and after: {checks}. Nothing is committed yet."),
    };
    let major = mine(s, &x.id).filter(|u| ticked(s, u) && u.size == Size::Major).count();
    let text = if major > 0 && !x.on { format!("{} may need changes to the code. {text}", count(major, "new major version", "new major versions")) } else { text };
    // The way back after ticking all.
    let other = mine(s, &x.id).any(|u| can(s, u) && suggested(u)) && mine(s, &x.id).any(|u| ticked(s, u) != (can(s, u) && suggested(u)));
    let id = x.id.clone();
    let only = other.then(|| link("only-fixes".into(), "Security fixes only", p).on_press(move |s: &mut State| drop(s.patching.ticks.remove(&id))));
    let i = s.sel;
    let go = (ready(s, x) > 0).then(|| primary("update", &format!("Update {}", count(n, "package", "packages"))).on_press(move |s: &mut State| update(s, i)));
    // The text has a line of its own: beside the buttons it would be squeezed in a small window.
    let buttons = row().gap(12.0).items_center().children(super::along::button(s, x, p)).child(row().w(0.0).grow(1.0)).children(only)
        .child(link("choose-checks".into(), "Choose checks", p).on_press(|s: &mut State| s.tab = super::project::SETTINGS)).children(go);
    Some(col().px(14.0).py(9.0).gap(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(row().child(body(text, p.muted).w(0.0).grow(1.0).shrink().wrap())).child(buttons))
}

/// An update that is being made: each step with its time and result, and what the running command prints.
fn progress(s: &State, x: &App, now: &str, p: &Pal) -> El {
    let none = Vec::new();
    let steps = s.patching.steps.get(&x.id).unwrap_or(&none);
    let total = steps.first().map_or(String::new(), |f| clock(f.begun.elapsed().as_secs()));
    let mut list = col();
    for (i, step) in steps.iter().enumerate() {
        let (end, last) = (steps.get(i + 1).map_or_else(Instant::now, |n| n.begun), i + 1 == steps.len());
        let color = match step.result.as_str() { "Passes" => p.good, "" | FAILED_ALREADY | FAILS_STILL => p.muted, _ => p.warn };
        list = list.child(row().h(28.0).gap(8.0).items_center().child(row().w(14.0).children(last.then(|| spinner(p))))
            .child(body(step.text.clone(), if last { p.text } else { p.muted }).grow(1.0).shrink().truncate())
            .children((!step.result.is_empty()).then(|| t(step.result.clone(), SMALL, color)))
            .child(row().w(58.0).justify_end().child(t(clock(end.duration_since(step.begun).as_secs()), SMALL, p.muted))));
    }
    if steps.last().is_none_or(|l| l.text != now) {
        list = list.child(row().h(28.0).gap(8.0).items_center().child(spinner(p)).child(body(now.to_string(), p.text)));
    }
    let log = if s.log.0 == uanops_core::patch::log_id(&x.id) { s.log.1.trim_end() } else { "" };
    let all: Vec<&str> = log.lines().collect();
    let mut printed = col().gap(2.0);
    if all.is_empty() {
        printed = printed.child(t("Waiting for output", inter(12.5, 400.0), p.muted));
    }
    for l in &all[all.len().saturating_sub(200)..] {
        let color = if l.starts_with("$ ") { p.text } else { p.muted };
        printed = printed.child(t(if l.is_empty() { " " } else { l }.to_string(), inter(12.5, 400.0), color).wrap());
    }
    let again = s.busy.get(&x.id) == Some(&"Reinstalling");
    // Room for every step of a project with all the usual checks; with more, the last ones stay in view.
    let high = (steps.len() as f32 * 28.0 + 18.0).clamp(290.0, 410.0);
    panel(s.busy.get(&x.id).copied().filter(|b| again || [crate::live::MENDING, crate::live::LINTING, crate::live::REMOVING].contains(b)).unwrap_or("Updating"), &total, p).key("updating")
        .child(row().h(high).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(col().w(370.0).h_full().px(14.0).py(8.0).border_sides([0.0, 1.0, 0.0, 0.0], p.line).scroll(ScrollSpec { stick_bottom: true }).child(list))
            .child(col().w(0.0).grow(1.0).shrink().h_full().px(14.0).py(10.0).scroll(ScrollSpec { stick_bottom: true }).child(printed)))
        .child(row().h(44.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body(if again { "package.json and the lockfile stay as they are. If you cancel, some packages can stay out of date." } else { "Cancelling puts package.json, the lockfile and the installed packages back." }, p.muted).grow(1.0).shrink().truncate())
            .child(link("cancel-update".into(), "Cancel", p).on_press(stop_patching)))
}

/// As much of a list as fits above the table; the rest scrolls. Half a row at the end shows that there is more.
pub(super) fn some(key: &str, rows: f32, list: El) -> El {
    col().key(key.to_string()).max_h(34.0 * rows).min_h(0.0).shrink().scroll(ScrollSpec { stick_bottom: false }).child(list)
}
/// A line that is as high as its words need, with what a person has to know below what was done.
fn in_full(name: El, what: El, more: Option<El>, p: &Pal) -> El {
    row().min_h(34.0).px(14.0).py(7.0).gap(12.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(name.truncate()).child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(what.wrap()).children(more.map(|m| m.wrap())))
}

/// Above the table: an update that is running, failed, or waits to be committed.
pub(super) fn outcome(s: &State, x: &App, p: &Pal) -> Option<El> {
    if let Some(step) = s.patching.now.get(&x.id) {
        return Some(progress(s, x, step, p));
    }
    let Some(done) = s.patching.waiting(&x.id) else {
        if let Some(ask) = super::builds::question(s, x, p) {
            return Some(ask);
        }
        let id = x.id.clone();
        if let Some(r) = s.patching.reinstalled.get(&x.id) {
            return Some(reinstalled(r, id, p));
        }
        let Some((title, why)) = s.patching.failed.get(&x.id) else { return behind(s, x, p) };
        let told = panel(title, "", p).min_h(0.0).shrink().child(row().min_h(0.0).shrink().px(14.0).pb(12.0).gap(12.0).items_start().child(some("why", 5.3, body(why.clone(), p.text).wrap()).w(0.0).grow(1.0))
            .child(link("dismiss-update".into(), "Dismiss", p).on_press(move |s: &mut State| { s.patching.failed.remove(&id); })));
        // Trying again stays possible.
        return Some(col().gap(12.0).child(told).children(behind(s, x, p)));
    };
    if done.stage == Stage::Interrupted {
        let names: Vec<&str> = done.changes.iter().map(|c| c.package.as_str()).collect();
        let (i, free) = (s.sel, !s.busy.contains_key(&x.id));
        let why = match &done.stuck {
            Some(e) => format!("Putting the update of {} back failed. package.json and the lockfile are as they are in Git, but the packages may be half installed. Solve this first, then press Put it back:\n{e}", names.join(", ")),
            None => format!("UanOps closed before it was done with {}. The packages may be half installed. Put everything back as it is in Git, then update again.", names.join(", ")),
        };
        return Some(panel(if done.stuck.is_some() { "The update could not be put back" } else { "The update was interrupted" }, &ago(done.at_ms), p).child(row().px(14.0).pb(14.0).gap(16.0).items_center().child(body(why, p.text).w(0.0).grow(1.0).shrink().wrap())
            .child(if x.on { body("Stop the project first", p.muted) } else if free { primary("undo-update", "Put it back").on_press(move |s: &mut State| finish(s, i, Finish::Undo)) } else { body("Working on it", p.muted) })));
    }
    let mut left = col();
    let named = if super::table::narrow() { 110.0 } else { 190.0 };
    for c in &done.changes {
        let to = c.now.as_ref().or(c.to.as_ref()).map_or("latest", String::as_str);
        let step = c.mended.as_deref().map(crate::live::capital).unwrap_or_else(|| c.from.as_ref().map_or(to.to_string(), |f| format!("{f} to {to}")));
        let instead = done.skipped.iter().find(|k| k.took.is_some() && k.package == c.package);
        let note = match instead { Some(k) => k.what(), None if c.forced => "Override".into(), None if c.severity.is_some() => "Security".into(), None => String::new() };
        left = left.child(if c.mended.is_some() || instead.is_some() {
            in_full(t(c.package.clone(), STRONG, p.text).w(named), body(step, p.text), (!note.is_empty()).then(|| body(note, if instead.is_some() { p.warn } else { p.muted })), p)
        } else {
            line(p).child(t(c.package.clone(), STRONG, p.text).w(named).truncate()).child(body(step, p.text).grow(1.0).shrink().truncate()).child(body(note, p.muted))
        });
    }
    for k in done.skipped.iter().filter(|k| k.took.is_none()) {
        left = left.child(in_full(t(k.package.clone(), STRONG, p.muted).w(named), body(format!("Left out: {}", k.what()), p.muted), Some(body(k.when(), p.warn)), p));
    }
    let mut right_side = col();
    let lint = done.linted.as_ref().map(|l| super::lint::word(l, p));
    if let Some(l) = &done.linted {
        for (name, what) in [("Lint script", l.script.as_str()), ("Settings", uanops_core::lint::CONFIG)] {
            left = left.child(line(p).child(t(name, STRONG, p.text).w(named)).child(body(what.to_string(), p.text).grow(1.0).shrink().truncate()));
        }
    }
    let give = |c: &Check| (c.after == Some(false) && !c.output.trim().is_empty()).then(|| {
        let text = super::copy::check(x, done, c);
        let id = x.id.clone();
        copy(&format!("cp-check-{}", c.name), s, "", &format!("Copy what {} printed", c.name), p, move |s| super::copy::safe(s, &id, &text))
    });
    for c in &done.checks {
        let (word, color) = match (c.before, c.after) {
            (_, Some(true)) => ("Passes", p.good),
            (_, Some(false)) if c.name == "Lint" && lint.is_some() => (lint.as_ref().unwrap().0.as_str(), lint.as_ref().unwrap().1),
            (Some(false), Some(false)) => ("Was already failing", p.muted),
            (_, Some(false)) => ("Fails since this update", p.bad),
            _ => ("Not run", p.muted),
        };
        right_side = right_side.child(line(p).child(body(c.name.clone(), p.text).grow(1.0)).child(t(word, inter(13.5, 500.0), color)).children(give(c))).children(hint(c, p).filter(|_| lint.is_none()));
    }
    let mended = done.changes.iter().any(|c| c.mended.is_some());
    if mended || done.changes.iter().any(|c| !c.fixes.is_empty()) {
        let (word, color) = if done.still.is_empty() && done.unsure { ("Not fully checked".to_string(), p.warn) } else if done.still.is_empty() { (if mended { "None came back" } else { "Fixed" }.to_string(), p.good) } else { (format!("Still in {}", done.still.join(", ")), p.bad) };
        right_side = right_side.child(line(p).child(body("Vulnerabilities", p.text).grow(1.0)).child(t(word, inter(13.5, 500.0), color)));
    }
    let i = s.sel;
    let free = !s.busy.contains_key(&x.id);
    let does = |key: &str, name: &str, how: Finish| secondary(key, name, p).on_press(move |s: &mut State| finish(s, i, how));
    let push = if done.good() { primary("commit-push", "Commit and push") } else { secondary("commit-push", "Commit and push", p) };
    let advice = if done.linted.is_some() && done.good() { "Only the lint setup changed. Commit it now or after the errors are fixed." } else if done.good() { "Start the project to try it, then commit or undo." } else { "Something is not right. Look into it, or undo." };
    let printed = output(&done.checks, p);
    let half = |e: El| e.w(0.0).grow(1.0);
    let title = uanops_core::patch::message(done).0;
    let message = free.then(|| {
        let swap = if s.open.wording.text.trim().is_empty() {
            let title = title.clone();
            link("edit-message".into(), "Edit", p).on_press(move |s: &mut State| s.open.wording = TextEdit::new(title.clone()))
        } else {
            link("default-message".into(), "Use default", p).on_press(|s: &mut State| s.open.wording.clear())
        };
        wording("update-message", title, &s.open.wording, |s| &mut s.open.wording, (s.open.plain, |s| s.open.plain = !s.open.plain), Some(swap), p)
    });
    let notes = (!done.notes.is_empty()).then(|| some("update-notes", 4.5, col().children(done.notes.iter().map(|n| told(n, p)))));
    Some(panel(if done.linted.is_some() { "Biome is set up, not committed" } else { "Installed, not committed" }, &if done.linted.is_some() { ago(done.at_ms) } else { format!("{}, {}", if mended { count(done.changes.len(), "override", "overrides") } else { count(done.changes.len(), "package", "packages") }, ago(done.at_ms)) }, p).min_h(0.0).shrink()
        .child(row().min_h(0.0).shrink().items_stretch().child(half(some("updated", 7.5, left))).child(half(some("checked", 7.5, right_side)))).children(printed).children(notes).children(message)
        .child(row().min_h(52.0).px(14.0).py(8.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(if free { advice } else { "Working on it" }, p.muted).w(0.0).grow(1.0).shrink().wrap())
            .children(free.then(|| row().gap(16.0).items_center()
                .children((!x.on).then(|| sure(s, "undo-update".into(), "Undo", "Really undo?", p, move |s| finish(s, i, Finish::Undo))))
                .child(row().gap(8.0).child(does("pull-request", "Open pull request", Finish::PullRequest)).child(does("commit-only", "Commit", Finish::Commit)).child(push.on_press(move |s: &mut State| finish(s, i, Finish::Push))))))))
}

/// The message of a commit: grey is the default, which anything typed replaces.
pub(super) fn wording(key: &'static str, hint: String, edit: &TextEdit, get: fn(&mut State) -> &mut TextEdit, (plain, flip): (bool, fn(&mut State)), more: Option<El>, p: &Pal) -> El {
    const LIST: &str = "List packages and checks";
    row().h(52.0).px(14.0).gap(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(row().w(0.0).grow(1.0).h(32.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
            .child(text_input(edit, BODY).key(key).label("Commit message").color(p.text).placeholder(hint, p.muted).single_line().w(0.0).grow(1.0).shrink().on_edit(get)))
        .children(more)
        .child(lively(row().key(format!("{key}-row")).radius(4.0)).gap(8.0).items_center().on_press(flip)
            .child(checkbox(format!("{key}-list"), LIST.into(), (!plain).then_some(8.0), p).on_press(flip)).child(body(LIST, p.text)))
}

fn hint(c: &Check, p: &Pal) -> Option<El> {
    c.hint().map(|h| row().px(14.0).pb(8.0).child(body(h, p.muted).w(0.0).grow(1.0).shrink().wrap()))
}

/// What a check printed, for the first one that broke.
fn output(checks: &[Check], p: &Pal) -> Option<El> {
    let broke: Vec<&Check> = checks.iter().filter(|c| c.broke()).collect();
    let mut all: Vec<String> = Vec::new();
    for c in &broke {
        if broke.len() > 1 {
            all.extend([String::new(), format!("{} printed:", c.name)]);
        }
        all.extend(c.output.lines().map(String::from));
    }
    (!broke.is_empty()).then(|| col().max_h(170.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).scroll(ScrollSpec { stick_bottom: true })
        .child(col().px(14.0).py(8.0).gap(2.0).children(all.into_iter().map(|l| t(if l.is_empty() { " ".into() } else { l }, inter(12.5, 400.0), p.text).wrap()))))
}
/// A note in full: what it is about can be at its end.
fn told(note: &str, p: &Pal) -> El {
    row().px(14.0).py(7.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(note.to_string(), p.muted).w(0.0).grow(1.0).shrink().wrap())
}
fn failing(checks: &[Check]) -> Vec<&str> {
    checks.iter().filter(|c| c.after == Some(false)).map(|c| c.name.as_str()).collect()
}
pub(super) fn stale_in<'a>(s: &'a State, x: &App) -> &'a [Stale] {
    s.scans.get(&x.id).and_then(|r| r.as_ref().ok()).map_or(&[], |c| &c.stale)
}

pub(super) fn reinstall_link(s: &State, i: usize, p: &Pal) -> El {
    let x = &s.apps[i];
    if let Some(doing) = s.busy.get(&x.id) { body(*doing, p.muted) } else if x.on { body("Running", p.muted) } else { link(format!("reinstall-{i}"), "Reinstall", p).on_press(move |s: &mut State| reinstall(s, i)) }
}

/// Installed packages that are not what the lockfile says.
fn behind(s: &State, x: &App, p: &Pal) -> Option<El> {
    let all = stale_in(s, x);
    let scan = s.scans.get(&x.id).and_then(|r| r.as_ref().ok());
    let bare = scan.is_some_and(|c| c.bare);
    if all.is_empty() {
        // Without a lockfile there is nothing to install it by.
        let manager = scan.filter(|_| bare).map(|c| c.manager.as_str())?;
        return Some(panel("Packages are not installed", "", p).child(row().px(14.0).pb(14.0).child(body(format!("The project has no lockfile that says which versions it needs. Run `{manager} install` in its folder once, then scan again."), p.text).w(0.0).grow(1.0).shrink().wrap())));
    }
    let named: Vec<String> = all.iter().filter_map(|c| Some(format!("{} {} (lockfile {})", c.package, c.installed.as_ref()?, c.locked.as_ref()?))).take(3).collect();
    let why = if bare { "None of them is on this computer yet, as after a fresh clone. UanOps installs exactly what the lockfile says, then runs the checks.".to_string() }
        else if named.is_empty() { "Not everything the lockfile names is installed, or an install was cut short. The project may not run until you reinstall.".to_string() }
        else { format!("Someone else installing this project gets other versions than you run. For example {}. Audits read the lockfile, so they do not see problems in these.", named.join(", ")) };
    let i = s.sel;
    let end = if x.on { body("Stop the project first", p.muted) } else if s.busy.contains_key(&x.id) { body("Working on it", p.muted) } else { secondary("reinstall", if bare { "Install packages" } else { "Reinstall" }, p).on_press(move |s: &mut State| reinstall(s, i)) };
    Some(panel(if bare { "Packages are not installed" } else { "Installed packages differ from the lockfile" }, &summary(all), p).child(row().px(14.0).pb(14.0).gap(16.0).items_center().child(body(why, p.text).w(0.0).grow(1.0).shrink().wrap()).child(end)))
}

fn reinstalled(r: &Reinstalled, id: String, p: &Pal) -> El {
    let bad = failing(&r.checks);
    let says = if !bad.is_empty() { "The packages match the lockfile now. A check fails. It was not run before the reinstall, so it may have failed already." }
        else if r.cut { "The packages match the lockfile now. You cancelled before every check had run." }
        else if r.checks.is_empty() { "The packages match the lockfile now. No checks were run, so try the project yourself." }
        else { "The packages match the lockfile now, and the checks pass. There is nothing to commit." };
    let mut out = panel("Reinstalled", &format!("{}, {}", summary(&r.stale), ago(r.at_ms)), p);
    for c in &r.checks {
        let (word, color) = if c.after == Some(true) { ("Passes", p.good) } else { ("Fails", p.bad) };
        out = out.child(line(p).child(body(c.name.clone(), p.text).w(190.0)).child(t(word, inter(13.5, 500.0), color))).children(hint(c, p));
    }
    out.children(output(&r.checks, p)).children(r.notes.iter().map(|n| told(n, p)))
        .child(row().h(44.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(says, p.muted).grow(1.0).shrink().truncate())
            .child(link("dismiss-reinstall".into(), "Dismiss", p).on_press(move |s: &mut State| { s.patching.reinstalled.remove(&id); })))
}

/// What was applied to this project before.
pub(super) fn history(s: &State, x: &App, p: &Pal) -> El {
    let mut out = panel("Applied updates", "", p);
    let past = s.patching.past.get(&x.id).map_or(&[][..], Vec::as_slice);
    if past.is_empty() {
        out = out.child(line(p).child(body("None yet.", p.muted)));
    }
    let mut list = col();
    for d in past.iter().take(8) {
        let (word, color) = match d.stage {
            Stage::Begun => ("Under way", p.muted),
            Stage::Interrupted if d.stuck.is_some() => ("Not put back", p.warn),
            Stage::Interrupted => ("Interrupted", p.warn),
            Stage::Applied => ("Not committed", p.warn),
            Stage::Committed if d.pull_request.is_some() => ("Pull request", p.text),
            Stage::Committed => ("Committed", p.text),
            Stage::Undone => ("Undone", p.muted),
            Stage::Replaced => ("Changed by hand", p.muted),
        };
        let names: Vec<&str> = d.changes.iter().map(|c| c.package.as_str()).collect();
        list = list.child(col().px(14.0).py(7.0).gap(2.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().gap(10.0).child(body(names.join(", "), p.text).w(0.0).grow(1.0).shrink().truncate()).child(body(word, color))).child(t(ago(d.at_ms), SMALL, p.muted)));
    }
    out.min_h(0.0).shrink().child(col().key("past").min_h(0.0).shrink().scroll(ScrollSpec { stick_bottom: false }).child(list))
}

/// Every project with an update going on or waiting, for Patches.
pub(super) fn overview(s: &State, p: &Pal) -> Option<El> {
    let (mut rows, mut n) = (col(), 0);
    for (i, x) in s.apps.iter().enumerate() {
        let (mark, text) = if let Some(step) = s.patching.now.get(&x.id) {
            (row().gap(8.0).items_center().child(spinner(p)).child(body(s.busy.get(&x.id).copied().unwrap_or("Updating"), p.text)), match s.patching.steps.get(&x.id).and_then(|l| l.last()) {
                Some(l) => format!("{step}, {}", clock(l.begun.elapsed().as_secs())),
                None => step.clone(),
            })
        } else if let Some(d) = s.patching.waiting(&x.id) {
            let (word, look, text) = super::commit::waits(d);
            let mark = match s.busy.get(&x.id) {
                Some(doing) => row().gap(8.0).items_center().child(spinner(p)).child(body(*doing, p.text)),
                None => chip(word.into(), if d.broke() { p.bad } else if look { p.warn } else { p.good }),
            };
            (mark, text)
        } else if let Some(r) = s.patching.reinstalled.get(&x.id) {
            let bad = failing(&r.checks);
            if bad.is_empty() { (chip("Reinstalled".into(), p.good), summary(&r.stale)) } else { (chip("Check fails".into(), p.bad), format!("{} fails, maybe also before", bad.join(", "))) }
        } else if let Some((what, e)) = s.patching.failed.get(&x.id) {
            (chip((*what).into(), p.bad), capital(e.lines().next().unwrap_or("")))
        } else {
            continue;
        };
        n += 1;
        rows = rows.child(line(p).key(format!("up-{i}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(x.name.clone()).on_press(open(i, PACKAGES))
            .child(row().w(120.0).child(mark)).child(underlined(&x.name, inter(13.5, 500.0), p.text, p).w(200.0).truncate()).child(body(text, p.muted).grow(1.0).shrink().truncate()));
    }
    let stop = (!s.patching.now.is_empty()).then(|| link("cancel-all".into(), "Cancel the rest", p).on_press(stop_patching));
    let offer = super::commit::offer(s, p);
    let foot = (stop.is_some() || offer.is_some()).then(|| row().px(14.0).h(46.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(row().grow(1.0).children(stop)).children(offer));
    (n > 0).then(|| panel("Under way and to finish", &count(n, "project", "projects"), p).child(col().max_h(34.0 * 5.5).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows)).children(foot))
}

/// Whether an update can begin in it now.
pub(super) fn free(s: &State, x: &App) -> bool {
    !x.on && x.problem.is_none() && settled(s, x) && !s.busy.contains_key(&x.id)
}

/// The updates that can be made right now, one job for each project, and how many projects are left out.
fn jobs(s: &State, want: impl Fn(&Update) -> bool) -> (Vec<(uanops_core::registry::Project, Vec<Update>)>, usize) {
    let (mut out, mut skipped) = (Vec::new(), 0);
    for x in &s.apps {
        let all: Vec<Update> = mine(s, &x.id).filter(|u| easy(s, u) && want(u)).cloned().collect();
        let Some(q) = x.project.clone().filter(|_| !all.is_empty()) else { continue };
        if !free(s, x) { skipped += 1 } else { out.push((q, all)) }
    }
    (out, skipped)
}

/// Which updates to make in every project that can take them.
#[derive(Clone, Debug)]
pub(super) enum Which {
    /// Vulnerabilities that can be fixed without a new major version.
    Suggested,
    Package(String),
    /// A package, only where the version in use is vulnerable.
    Vulnerable(String),
    /// These packages in the projects ticked for them on Dependencies, under what was looked for.
    Chosen(String, Vec<String>),
}

/// A button that updates several projects, after asking once more, and what it will do.
pub(super) fn several(s: &State, which: Which, p: &Pal) -> Option<El> {
    let chosen = |s: &State, which: &Which| if let Which::Chosen(what, names) = which { deps::ticked(s, what, names) } else { BTreeSet::new() };
    let pick = |which: Which, chosen: BTreeSet<String>| move |u: &Update| match &which {
        Which::Chosen(_, names) => names.contains(&u.package) && chosen.contains(&u.project),
        Which::Suggested => suggested(u),
        Which::Package(n) => u.package == *n,
        Which::Vulnerable(n) => u.package == *n && u.severity.is_some(),
    };
    let (all, skipped) = jobs(s, pick(which.clone(), chosen(s, &which)));
    if all.is_empty() && skipped == 0 {
        return None;
    }
    let places = count(all.len(), "project", "projects");
    let (label, again) = (match &which { Which::Package(_) | Which::Chosen(..) => format!("Update in {places}"), Which::Vulnerable(_) => format!("Fix in {places}"), Which::Suggested => format!("Fix vulnerabilities in {places}") }, format!("Really update {places}?"));
    let key = format!("several-{which:?}");
    let armed = s.open.sure.as_ref() == Some(&key);
    let go = (!all.is_empty()).then(|| primary("several", if armed { &again } else { &label }).on_press(move |s: &mut State| {
        if s.open.sure.take().as_ref() == Some(&key) {
            let all = jobs(s, pick(which.clone(), chosen(s, &which))).0;
            patch(s, all);
        } else {
            s.open.sure = Some(key.clone());
        }
    }));
    let left_out = if skipped > 0 { format!(" {} left out: running, or busy with another update.", count(skipped, "project is", "projects are")) } else { String::new() };
    let text = if all.is_empty() { left_out.trim().to_string() } else { format!("Each project is installed and checked by itself. Nothing is committed until you look at it.{left_out}") };
    Some(col().gap(8.0).children(go).child(body(text, p.muted).w(300.0).wrap()))
}
