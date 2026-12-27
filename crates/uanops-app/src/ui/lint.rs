//! One project's Lint tab: what Biome finds in its code. And setting it up where the lint script cannot run.
use super::live::{capital, count, open};
use super::patch::blocked;
use super::project::{LINT, PACKAGES};
use super::*;
use crate::live::{lint, lint_again, set, show_line};
use uanops_core::control::Setting;
use uanops_core::lint::{Level, Linted, NoLint, Rule};

fn why<'a>(s: &'a State, x: &App) -> Option<&'a NoLint> {
    s.patching.checks.as_ref().filter(|c| c.0 == x.id)?.1.as_ref().ok()?.no_lint.as_ref()
}
/// What it finds now: as it waits to be committed, or as it was looked at last.
fn now<'a>(s: &'a State, x: &App) -> Option<&'a Linted> {
    let waits = s.patching.waiting(&x.id).and_then(|w| w.linted.as_ref()).filter(|l| !l.version.is_empty());
    waits.or_else(|| s.open.lint.as_ref().filter(|_| s.open.id == x.id)?.as_ref().ok()?.as_ref())
}
pub(super) fn errors(s: &State, x: &App) -> usize {
    now(s, x).map_or(0, |l| l.count(Level::Error))
}
/// Whether the project has a Lint tab.
pub(super) fn has(s: &State, x: &App) -> bool {
    let script = || s.open.details.as_ref().filter(|_| s.open.id == x.id)?.as_ref().ok()?.scripts.iter().find(|c| c.0 == "lint").map(|c| c.1.clone());
    now(s, x).is_some() || why(s, x).is_some() || script().is_some_and(|c| uanops_core::lint::is_biome(&c))
}
pub(super) fn view(s: &State, x: &App, p: &Pal) -> El {
    let to = || link("to-packages".into(), "See Packages", p).on_press(|s: &mut State| s.tab = PACKAGES);
    let say = |text: String, end: Option<El>| panel("Lint", "", p).child(row().px(14.0).pb(12.0).gap(12.0).items_center().child(body(text, p.text).w(0.0).grow(1.0).wrap()).children(end));
    let out = if s.patching.now.contains_key(&x.id) {
        say("Its packages are being changed. What was found is shown when that is done.".into(), Some(to()))
    } else if let Some(why) = why(s, x) {
        offer(s, x, p).unwrap_or_else(|| say(format!("{} Commit or undo the waiting update first, then set up Biome.", why.why()), Some(to())))
    } else if let Some(l) = now(s, x) {
        found(s, x, l, p)
    } else {
        match s.open.lint.as_ref().filter(|_| s.open.id == x.id) {
            Some(Err(e)) => say(capital(e), Some(again(s, x, p))),
            _ => row().gap(10.0).items_center().child(spinner(p)).child(body("Looking at the code", p.muted)),
        }
    };
    col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(col().pb(4.0).child(out))
}
fn again(s: &State, x: &App, p: &Pal) -> El {
    let i = s.sel;
    if s.busy.contains_key(&x.id) { row().gap(8.0).items_center().child(spinner(p)).child(body("Looking", p.muted)) } else { secondary("lint-again", "Check again", p).on_press(move |s: &mut State| lint_again(s, i, None)) }
}
/// Projects with the same trouble, as of their last scan.
pub(super) fn all(s: &State) -> Vec<usize> {
    let off = |x: &App| x.project.as_ref().is_some_and(|p| p.checking.off.contains("Lint"));
    (0..s.apps.len()).filter(|&i| !off(&s.apps[i]) && s.patching.waiting(&s.apps[i].id).is_none_or(|w| w.linted.is_none())
        && s.scans.get(&s.apps[i].id).and_then(|r| r.as_ref().ok()).is_some_and(|c| c.no_lint.is_some())).collect()
}

/// Offers to set it up, unless something else has to be finished first.
pub(super) fn offer(s: &State, x: &App, p: &Pal) -> Option<El> {
    if s.patching.now.contains_key(&x.id) || s.patching.waiting(&x.id).is_some() {
        return None;
    }
    let why = why(s, x)?.why();
    let i = s.sel;
    let text = format!("{why} So nothing looks for mistakes in this code. UanOps can set up Biome, a linter in one package, and show what it finds. Nothing is committed until you say so.");
    let styles = s.open.styles.as_deref().unwrap_or_default();
    let mut names: Vec<String> = styles.iter().map(|y| match &y.projects[..] { [one] => format!("As in {one}"), [one, rest @ ..] => format!("As in {one} and {} more", rest.len()), [] => String::new() }).collect();
    names.push("Biome's own".into());
    let chosen = s.open.style.min(names.len() - 1);
    let mut pick = row().radius(6.0).border(1.0, edge(p)).border_layout().clip_rounded(6.0).role("radiogroup").label("Settings for Biome");
    for (n, name) in names.into_iter().enumerate() {
        let on = n == chosen;
        // The others can still come in, before it.
        let on_its_own = n == styles.len();
        pick = pick.child(tip(lively(row().key(format!("style-{n}"))).h(30.0).px(12.0).center().fill(if on { p.tint } else { p.surface }).border_sides([0.0, 0.0, 0.0, if n > 0 { 1.0 } else { 0.0 }], p.line)
            .focusable(true).role("radio").checked(on).label(name.clone()).child(t(name, if on { STRONG } else { BODY }, p.text)).on_press(move |s: &mut State| s.open.style = if on_its_own { usize::MAX } else { n }), &format!("style-{n}")));
    }
    let end = match blocked(s, x) {
        Some(why) => body(why, p.muted),
        None => row().gap(16.0).items_center().child(link("lint-off".into(), "Turn the check off", p).on_press(move |s: &mut State| set(s, i, Setting::Check("Lint".into(), false))))
            .child(primary("setup-lint", "Set up Biome").on_press(move |s: &mut State| {
                let style = s.open.styles.as_ref().and_then(|all| all.get(chosen)).map(|y| y.text.clone());
                lint(s, i, style)
            })),
    };
    let others: Vec<usize> = all(s).into_iter().filter(|&o| o != i).collect();
    let mut same = row().px(14.0).pb(12.0).gap(14.0).items_center().child(body("Also in", p.muted));
    for &o in others.iter().take(5) {
        same = same.child(link(format!("same-lint-{o}"), &s.apps[o].name, p).on_press(open(o, LINT)));
    }
    if others.len() > 5 {
        same = same.child(body(format!("and {} more", others.len() - 5), p.muted));
    }
    Some(panel("Lint cannot run", "", p).child(row().px(14.0).pb(12.0).child(body(text, p.text).w(0.0).grow(1.0).wrap()))
        .child(row().px(14.0).pb(12.0).gap(12.0).items_center().child(body("Settings", p.muted)).child(pick).child(row().grow(1.0)).child(end)).children((!others.is_empty()).then_some(same)))
}

/// What Biome found, by rule.
pub(super) fn found(s: &State, x: &App, l: &Linted, p: &Pal) -> El {
    let i = s.sel;
    let free = !s.busy.contains_key(&x.id);
    let mut list = col();
    for r in &l.rules {
        let on = s.open.rule.as_ref() == Some(&r.name);
        let (key, word) = (r.name.clone(), match r.level { Level::Error => ("Error", p.bad), Level::Warning => ("Warning", p.warn), Level::Info => ("Hint", p.muted) });
        list = list.child(line(p).key(format!("lint-rule-{key}")).min_h(38.0).fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(r.says.clone())
            .on_press(move |s: &mut State| s.open.rule = if on { None } else { Some(key.clone()) })
            .child(row().w(84.0).child(chip(word.0.into(), word.1))).child(t(r.says.clone(), inter(13.5, 500.0), p.text).w(0.0).grow(1.0).shrink().truncate())
            .child(body(r.name.clone(), p.muted).w(250.0).truncate()).child(right(50.0, body(r.count.to_string(), p.text))));
        if on {
            list = list.child(places(s, l, r, free, p));
        }
    }
    if l.rules.is_empty() {
        list = list.child(line(p).child(body("Biome found nothing.", p.good)));
    }
    let errors = l.count(Level::Error);
    let waits = s.patching.waiting(&x.id).is_some_and(|w| w.linted.is_some());
    let git = if waits { "What you change in the code is committed on Git." } else { "What you change is committed on Git." };
    let says = if errors > 0 { format!("Lint fails until {} fixed. Open a rule to go to the code, or make it a warning. {git}", if errors == 1 { "1 error is".into() } else { format!("{errors} errors are") }) }
        else { format!("Lint passes now. Warnings do not make it fail. {git}") };
    let end = again(s, x, p);
    // As they were when the button was made, which is what is on the screen.
    let give = |key: &str, word: &str, says: &str, only: Option<Level>| { let l = l.clone(); copy(key, s, word, says, p, move |s| copy::lint(s, &s.apps[i], &l, |r| only.is_none_or(|o| r.level == o))) };
    let ends = [(errors > 0).then(|| give("cp-errors", "Copy errors", "Copy all errors", Some(Level::Error))), (!l.rules.is_empty()).then(|| give("cp-all", "Copy all", "Copy everything Biome found", None))];
    panel_with("What Biome found", &l.told(), ends.into_iter().flatten(), p).child(col().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(list))
        .child(row().min_h(52.0).px(14.0).py(8.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(says, p.muted).w(0.0).grow(1.0).wrap()).child(end))
}
fn places(s: &State, l: &Linted, r: &Rule, free: bool, p: &Pal) -> El {
    const MOST: usize = 12;
    let i = s.sel;
    let (all, name) = (l.clone(), r.name.clone());
    let give = copy("cp-rule", s, "Copy", "Copy this rule and its places", p, move |s| copy::lint(s, &s.apps[i], &all, |r| r.name == name));
    let change = |key: &str, name: &str, off: bool| { let rule = r.name.clone(); link(key.into(), name, p).on_press(move |s: &mut State| lint_again(s, i, Some((rule.clone(), off)))) };
    let choice = free && r.is_choice();
    let read = r.url().map(|url| link("lint-read".into(), "Read about it", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
    let acts = row().pb(4.0).gap(8.0).items_center().children((choice && r.level == Level::Error).then(|| change("lint-warn", "Make it a warning", false))).children(choice.then(|| change("lint-none", "Turn this rule off", true))).children(read).child(give);
    let mut out = col().pl(110.0).pr(14.0).py(10.0).gap(8.0).fill(p.tint).child(acts);
    for (n, (file, at)) in r.places.iter().take(MOST).enumerate() {
        let (to, at) = (file.clone(), *at);
        out = out.child(row().child(link(format!("lint-place-{n}"), &format!("{file}:{at}"), p).on_press(move |s: &mut State| show_line(s, i, to.clone(), at))));
    }
    if r.count > MOST {
        out = out.child(body(format!("and {}", count(r.count - MOST, "more place", "more places")), p.muted));
    }
    out
}
/// How it ended, in place of a word about the check.
pub(super) fn word(l: &Linted, p: &Pal) -> (String, Color) {
    if l.count(Level::Error) > 0 { (capital(&l.told()), p.warn) } else { ("Passes".into(), p.good) }
}
