//! What is run before and after a project's updates, on its Settings.

use super::live::switch;
use super::project::sure;
use super::*;
use crate::live::set;
use uanops_core::control::Setting;
use uanops_core::registry::Project;

const NAME: f32 = 76.0;

pub(super) fn view(s: &State, i: usize, x: &Project, p: &Pal) -> El {
    let mut all = panel("Checks", "Before and after every update", p);
    match s.patching.checks.as_ref().filter(|c| c.0 == x.id).map(|c| &c.1) {
        None => all = all.child(line(p).child(spinner(p)).child(body("Looking for checks", p.muted))),
        Some(Err(e)) => all = all.child(line(p).child(body(format!("Could not look for checks: {e}"), p.bad).grow(1.0).shrink().truncate())),
        Some(Ok(c)) => {
            if c.found.is_empty() {
                all = all.child(line(p).child(body("UanOps found none in package.json. Add your own below.", p.muted)));
            }
            for f in &c.found {
                // The settings are read before the checks are looked up again.
                let on = !x.checking.off.contains(&f.name);
                let (name, command) = (f.name.clone(), f.command.clone());
                let mut r = line(p).min_h(44.0).gap(12.0).child(t(f.name.clone(), STRONG, if on { p.text } else { p.muted }).w(NAME).truncate())
                    .child(if f.command.is_empty() { body("Nothing in it that UanOps knows", p.muted) } else { body(f.command.clone(), if on { p.text } else { p.muted }) }.w(0.0).grow(1.0).shrink().truncate())
                    .child(link(format!("change-{name}"), "Change", p).on_press({ let name = name.clone(); move |s: &mut State| (s.open.check, s.open.command) = (TextEdit::new(name.clone()), TextEdit::new(command.clone())) }));
                if f.own {
                    r = r.child(link(format!("unown-{name}"), if f.usual { "Reset" } else { "Remove" }, p).on_press({ let name = name.clone(); move |s: &mut State| set(s, i, Setting::OwnCheck(name.clone(), None)) }));
                }
                all = all.child(r.child(switch(format!("check-{name}"), &f.name, on, p).on_press(move |s: &mut State| set(s, i, Setting::Check(name.clone(), !on)))));
                if on {
                    all = all.children(f.left_out.iter().map(|step| left(s, i, &f.name, step, p)));
                }
            }
            if !c.on_install.is_empty() {
                all = all.child(line(p).gap(12.0).child(t("Install", STRONG, p.text).w(NAME)).child(body("What the project itself runs on every install", p.muted).grow(1.0).shrink().truncate()));
                all = all.children(c.on_install.iter().map(|step| left(s, i, "Install", step, p)));
            }
            if !c.left_out.is_empty() {
                all = all.child(note("Steps marked Left out may change more than this folder, such as a database. Allow one only if it is safe to run at any time: updates that UanOps prepares by itself run it too. If the command changes, it is left out again.", p));
            }
        }
    }
    for step in &x.checking.allowed {
        let what = step.clone();
        all = all.child(line(p).gap(12.0).child(body("Allowed", p.muted).w(NAME)).child(body(step.clone(), p.text).w(0.0).grow(1.0).shrink().truncate())
            .child(link(format!("disallow-{step}"), "Leave out", p).on_press(move |s: &mut State| set(s, i, Setting::Allow(what.clone(), false)))));
    }
    let input = |key: &'static str, label: &'static str, hint: &'static str, edit: &TextEdit, get: fn(&mut State) -> &mut TextEdit| row().h(32.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
        .child(text_input(edit, BODY).key(key).label(label).color(p.text).placeholder(hint, p.muted).single_line().w(0.0).grow(1.0).shrink().on_edit(get).on_submit(move |s: &mut State, _: &mut rune::Tx| save(s, i)));
    all.child(row().px(14.0).pt(10.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(input("check-name", "Name of the check", "Name", &s.open.check, |s| &mut s.open.check).w(120.0))
            .child(input("check-command", "Command of the check", "Command, such as pnpm -r test", &s.open.command, |s| &mut s.open.command).w(0.0).grow(1.0))
            .child(secondary("save-check", "Save", p).on_press(move |s: &mut State| save(s, i))))
        .child(col().px(14.0).pt(6.0).pb(10.0).child(body("Runs in the project's folder and has to end by itself. With the name of a check above, it takes its place.", p.muted).wrap()))
}

fn note(text: &str, p: &Pal) -> El {
    col().px(14.0).py(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(text.to_string(), p.muted).wrap())
}

/// A step that is not run.
fn left(s: &State, i: usize, of: &str, step: &str, p: &Pal) -> El {
    let what = step.to_string();
    row().min_h(30.0).pl(14.0 + NAME + 12.0).pr(14.0).gap(12.0).items_center().child(body(step.to_string(), p.text).w(0.0).grow(1.0).shrink().truncate()).child(t("Left out", SMALL, p.warn))
        .child(sure(s, format!("allow-{of}-{step}"), "Allow", "Really allow?", p, move |s| set(s, i, Setting::Allow(what.clone(), true))))
}

fn save(s: &mut State, i: usize) {
    let (name, command) = (s.open.check.text.trim().to_string(), s.open.command.text.trim().to_string());
    if name.is_empty() || command.is_empty() {
        s.notice = Some("A check needs a name and a command.".into());
        return;
    }
    set(s, i, Setting::OwnCheck(name, Some(command)));
    s.open.check.clear();
    s.open.command.clear();
}
