//! The install scripts of packages: what waits for an answer, on Packages, and the answers, on a project's Settings.

use super::*;
use crate::live::{answer, reinstall};
use uanops_core::builds::{ASKS, Build, Rule, rule, waiting};
use uanops_core::control::Setting;
use uanops_core::settings::Change;

fn asked(name: &str, b: &Build, p: &Pal) -> El {
    col().w(0.0).grow(1.0).shrink().gap(2.0).child(row().gap(8.0).child(t(name.to_string(), STRONG, p.text).shrink().truncate()).child(body(b.version.clone(), p.muted)))
        .child(body(b.runs.clone(), p.text).wrap())
}

/// Above the table, while scripts wait or an update stopped for them.
pub(super) fn question(s: &State, x: &App, p: &Pal) -> Option<El> {
    let q = x.project.as_ref()?;
    let (i, asks) = (s.sel, waiting(q, s.settings.rules.build_rule));
    let stopped = s.patching.failed.get(&x.id).filter(|f| f.1.starts_with(ASKS));
    if asks.is_empty() {
        let again = stopped?.0 == "Not updated" && patch::ready(s, x) > 0;
        let go = if again { Some(primary("scripts-go", "Update again").on_press(move |s: &mut State| patch::update(s, i))) }
            else if !patch::stale_in(s, x).is_empty() { Some(primary("scripts-go", "Reinstall").on_press(move |s: &mut State| reinstall(s, i))) } else { None };
        let go = go.filter(|_| !s.busy.contains_key(&x.id) && !x.on);
        let id = x.id.clone();
        let (title, note) = if rule(q, s.settings.rules.build_rule) == Rule::Ask { ("Your answers are saved", "UanOps goes by them from now on. Try again when you are ready.") }
            else { ("Nothing waits for an answer now", "The setting for install scripts decides. Try again when you are ready.") };
        return Some(super::panel(title, "", p).child(row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body(if x.on { "Stop the project first, then try again." } else { note }, p.text).w(0.0).grow(1.0).shrink().wrap())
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

fn does(r: Rule) -> &'static str {
    match r {
        Rule::Ask => "An update stops and shows the command. You allow or refuse it.",
        Rule::Manager => "npm 11 and older and Yarn 1 run all of them. pnpm, Bun, npm 12 and newer Yarn go by what is approved there. Prepared updates run them too, while you are away.",
        Rule::Never => "Scripts stay off, also those of packages you allowed and the project's own. The update says what was skipped, because some need theirs to work.",
    }
}
/// One of a few, each with what it does.
fn choice(key: String, name: String, note: String, on: bool, p: &Pal) -> El {
    let dot = row().w(16.0).h(16.0).center().radius(8.0).border(1.5, if on { p.text } else { edge(p) }).children(on.then(|| el().w(8.0).h(8.0).radius(4.0).fill(p.text)));
    row().key(key).px(14.0).py(9.0).gap(12.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line).hover_fill(p.muted.alpha(0.12)).focusable(true).role("radio").checked(on).label(name.clone())
        .child(dot).child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(t(name, if on { STRONG } else { inter(13.5, 500.0) }, p.text)).child(body(note, p.muted).wrap()))
}
/// For all projects, on Settings.
pub(super) fn main(s: &State, p: &Pal) -> El {
    let now = s.settings.rules.build_rule;
    let own = s.apps.iter().filter(|x| x.project.as_ref().is_some_and(|q| q.build_rule.is_some())).count();
    let mut out = col().role("radiogroup").label("Install scripts");
    for r in Rule::ALL {
        out = out.child(choice(format!("builds-{}", r.id()), r.name().into(), does(r).into(), now == r, p).on_press(move |s: &mut State| crate::live::choose(s, Change::Builds(r))));
    }
    let aside = if own > 0 { format!("{} chose otherwise", live::count(own, "project", "projects")) } else { String::new() };
    super::panel("Install scripts", &aside, p).child(row().px(14.0).pb(10.0).child(body("Some packages want to run a command on your computer when they are installed. With Ask me and Same as my package manager, your answers about single packages count.", p.muted).w(0.0).grow(1.0).shrink().wrap())).child(out)
}

/// The answers that hold for a project, to change them.
pub(super) fn answers(s: &State, i: usize, q: &uanops_core::registry::Project, p: &Pal) -> El {
    let all = s.settings.rules.build_rule;
    let mut picks = col().role("radiogroup").label("Install scripts")
        .child(choice("builds-main".into(), "Main setting".into(), format!("Now: {}.", all.name()), q.build_rule.is_none(), p).on_press(move |s: &mut State| crate::live::set(s, i, Setting::Builds(None))));
    for r in Rule::ALL {
        picks = picks.child(choice(format!("builds-{}", r.id()), r.name().into(), does(r).into(), q.build_rule == Some(r), p).on_press(move |s: &mut State| crate::live::set(s, i, Setting::Builds(Some(r)))));
    }
    let mut out = super::panel("Install scripts", "", p).child(picks);
    let own = q.builds.iter().filter(|b| b.1.allow.is_some()).map(|b| (b, false));
    let every = s.settings.rules.builds.iter().filter(|b| !q.builds.contains_key(b.0)).map(|b| (b, true));
    let given: Vec<_> = own.chain(every).collect();
    if given.is_empty() {
        return out.child(row().px(14.0).py(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(if rule(q, all) == Rule::Ask { "Nothing was asked yet. An update asks before a package runs a new one." } else { "You gave no answers about single packages." }, p.muted).w(0.0).grow(1.0).shrink().wrap()));
    }
    for ((name, b), every) in given {
        let (word, color) = if b.allow == Some(true) { ("Allowed", p.good) } else { ("Refused", p.warn) };
        let n = name.clone();
        out = out.child(row().px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(asked(name, b, p))
            .children(every.then(|| body("All projects", p.muted))).child(t(word, SMALL, color))
            .child(link(format!("script-forget-{name}"), "Ask again", p).on_press(move |s: &mut State| answer(s, i, &n, None, every))));
    }
    out
}
