//! The install scripts of packages: what waits for an answer, on Packages, and the answers, on a project's Settings.

use super::*;
use crate::live::{answer, reinstall};
use uanops_core::builds::{ASKS, Build, waiting};

fn asked(name: &str, b: &Build, p: &Pal) -> El {
    col().w(0.0).grow(1.0).shrink().gap(2.0).child(row().gap(8.0).child(t(name.to_string(), STRONG, p.text).shrink().truncate()).child(body(b.version.clone(), p.muted)))
        .child(body(b.runs.clone(), p.text).wrap())
}

/// Above the table, while scripts wait or an update stopped for them.
pub(super) fn question(s: &State, x: &App, p: &Pal) -> Option<El> {
    let q = x.project.as_ref()?;
    let (i, asks) = (s.sel, waiting(q));
    let stopped = s.patching.failed.get(&x.id).filter(|f| f.1.starts_with(ASKS));
    if asks.is_empty() {
        let again = stopped?.0 == "Not updated" && patch::ready(s, x) > 0;
        let go = if again { Some(primary("scripts-go", "Update again").on_press(move |s: &mut State| patch::update(s, i))) }
            else if !patch::stale_in(s, x).is_empty() { Some(primary("scripts-go", "Reinstall").on_press(move |s: &mut State| reinstall(s, i))) } else { None };
        let go = go.filter(|_| !s.busy.contains_key(&x.id) && !x.on);
        let id = x.id.clone();
        return Some(super::panel("Your answers are saved", "", p).child(row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body(if x.on { "Stop the project first, then try again." } else { "UanOps goes by them from now on. Try again when you are ready." }, p.text).w(0.0).grow(1.0).shrink().wrap())
            .child(link("dismiss-update".into(), "Dismiss", p).on_press(move |s: &mut State| { s.patching.failed.remove(&id); })).children(go)));
    }
    let many = asks.len() > 1;
    let mut list = col();
    for (name, b) in &asks {
        let say = |key: &str, label: &str, allow: bool| {
            let name = name.to_string();
            secondary(&format!("{key}-{name}"), label, p).label(format!("{label} the install script of {name}")).on_press(move |s: &mut State| answer(s, i, &name, Some(allow), s.open.everywhere))
        };
        list = list.child(row().px(14.0).py(9.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(asked(name, b, p)).child(say("script-no", "Refuse", false)).child(say("script-yes", "Allow", true)));
    }
    let on = s.open.everywhere;
    let all = row().gap(8.0).items_center().child(patch::checkbox("script-all".into(), "Same answer in all projects".into(), on.then_some(8.0), p).on_press(|s: &mut State| s.open.everywhere = !s.open.everywhere)).child(body("Same answer in all projects", p.text));
    let why = if many { "These packages want to run a command on your computer when they are installed. None has run, and nothing was updated. Undo cannot take back what such a command does. Some packages need theirs to work." }
        else { "This package wants to run a command on your computer when it is installed. It has not run, and nothing was updated. Undo cannot take back what such a command does. Some packages need theirs to work." };
    Some(super::panel(if many { "May these packages run their install scripts?" } else { "May this package run its install script?" }, "", p).min_h(0.0).shrink()
        .child(row().px(14.0).pb(10.0).child(body(why, p.muted).w(0.0).grow(1.0).shrink().wrap()))
        .child(patch::some("scripts", 7.0, list)).child(row().h(44.0).px(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(all)))
}

/// The answers that hold for a project, to change them.
pub(super) fn answers(s: &State, i: usize, q: &uanops_core::registry::Project, p: &Pal) -> El {
    let mut out = super::panel("Install scripts", "Asked about before they run", p);
    let own = q.builds.iter().filter(|b| b.1.allow.is_some()).map(|b| (b, false));
    let every = s.settings.rules.builds.iter().filter(|b| !q.builds.contains_key(b.0)).map(|b| (b, true));
    let all: Vec<_> = own.chain(every).collect();
    if all.is_empty() {
        return out.child(row().px(14.0).py(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body("Nothing was asked yet. An update asks before a package runs a new one.", p.muted).w(0.0).grow(1.0).shrink().wrap()));
    }
    for ((name, b), every) in all {
        let (word, color) = if b.allow == Some(true) { ("Allowed", p.good) } else { ("Refused", p.warn) };
        let n = name.clone();
        out = out.child(row().px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(asked(name, b, p))
            .children(every.then(|| body("All projects", p.muted))).child(t(word, SMALL, color))
            .child(link(format!("script-forget-{name}"), "Ask again", p).on_press(move |s: &mut State| answer(s, i, &n, None, every))));
    }
    out
}
