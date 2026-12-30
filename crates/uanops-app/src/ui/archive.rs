//! Projects that were put away: archiving one from its Overview, and the list of those that are archived.
use super::backup::{Form, Stage, fact, some, tick, wait};
use super::add::{choice, field};
use super::live::{ago, count};
use super::project::sure;
use super::*;
use crate::live::{look_at_archives, look_at_backup, make_archive, open_archive, restore_archived, settle_archive, watch_archive};
use uanops_core::archive::{Archived, State as How};
use uanops_core::backup::Look;
use uanops_core::online::{Answer, Found, Look as Site, Online, Watch};
use rune::TextEdit;
use uanops_core::tidy::size;

/// The filter on Projects that shows these instead.
pub const FILTER: usize = usize::MAX;

/// How many there are, if any were ever made.
pub(super) fn number(s: &State) -> Option<usize> {
    match &s.backup.archives {
        Some(Ok(all)) if all.is_empty() => None,
        Some(Ok(all)) => Some(all.len()),
        Some(Err(_)) => Some(0),
        None => None,
    }
}
pub(super) fn show(s: &mut State) {
    (s.page, s.filter, s.only) = (1, FILTER, None);
    look_at_archives(s, true);
}

/// Below the look at what is in it: what goes away, and what the person has to know before.
pub(super) fn facts(f: &Form, l: &Look, p: &Pal) -> El {
    let secret: Vec<String> = l.env.iter().cloned().chain((!l.vars.is_empty()).then(|| format!("{} set in UanOps", some(&l.vars)))).collect();
    let mut out = col().gap(8.0).child(fact("Deleted after", format!("{}, with everything in it", l.folder), p.warn, p));
    if !secret.is_empty() {
        out = out.child(fact("Variables", format!("In the archive: {}. They are often passwords, and it is not encrypted. Keys in them keep working until you revoke them.", some(&secret)), p.text, p));
    }
    if !l.outside.is_empty() {
        out = out.child(tick("archive-links", &format!("Go on without what these links lead to, outside the project: {}", some(&l.outside)), f.links, p, |s| if let Some(f) = s.backup.form.as_mut() { f.links = !f.links; }));
    }
    out
}
/// What the form says about its site.
pub(crate) fn answer(f: &Form) -> Option<Answer> {
    Some(if f.online? { Answer::Keep(f.address.text.trim().into()) } else { Answer::Offline })
}
fn settled(f: &Form, l: &Look) -> bool {
    match l.site.as_ref().map(|x| &x.found) {
        Some(Found::Online { .. }) => f.online == Some(true),
        Some(Found::Unknown { .. }) => f.online.is_some(),
        Some(Found::Offline) | None => true,
    }
}
fn say(s: &mut State, online: Option<bool>) {
    s.open.sure = None;
    if let Some(f) = s.backup.form.as_mut() { f.online = online; }
}
fn address(s: &mut State) -> &mut TextEdit {
    // The field wants something to edit also in the moment in which the form goes away.
    match &mut s.backup.form { Some(f) => &mut f.address, None => &mut s.backup.nowhere }
}
/// Whether its site is online, and what then. Everything is there from the start, so that no answer moves a button.
pub(super) fn site(f: &Form, l: &Look, x: &Site, p: &Pal) -> El {
    let watching = if x.packages == 0 { format!("UanOps cannot watch it: {}.", x.blind.clone().unwrap_or_default()) } else {
        format!("UanOps then goes on looking up {} for known vulnerabilities, and tells you.{}", count(x.packages, "package", "packages"), x.blind.as_ref().map_or(String::new(), |b| format!(" {}.", crate::live::capital(b))))
    };
    let mut out = col().gap(10.0).px(14.0).py(12.0).radius(6.0).border(1.0, if settled(f, l) { p.line } else { p.warn });
    let again = || link("archive-look".into(), "Look again", p).on_press(look_at_backup);
    match &x.found {
        Found::Offline => return out.child(t("Its site is not online", STRONG, p.text)).child(body(if x.previews > 0 { format!("Vercel has no production of it. {} still online.", if x.previews == 1 { "1 preview is".into() } else { format!("{} previews are", x.previews) }) } else { "Vercel has no production of it.".into() }, p.muted).wrap()),
        Found::Online { url, page } => {
            let page = page.clone();
            out = out.child(t("Its site is online", STRONG, p.warn))
                .child(body(format!("{url} stays online when the folder is gone. Take it down first, if nobody needs it any more. UanOps never does that itself."), p.text).wrap())
                .child(row().gap(14.0).child(link("archive-site".into(), "Open it on Vercel", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&page).err())).child(again()))
                .child(tick("archive-keep", "Keep it online, and watched", f.online == Some(true), p, |s| { let on = s.backup.form.as_ref().is_some_and(|f| f.online == Some(true)); say(s, (!on).then_some(true)) }));
        }
        Found::Unknown { why } => {
            out = out.child(t("Is it online anywhere?", STRONG, p.text)).child(body(format!("UanOps cannot tell: {why}."), p.muted).wrap())
                .child(row().gap(8.0).items_end().role("radiogroup").label("Is it online anywhere?")
                    .child(choice("archive-offline".into(), "Not online", f.online == Some(false), p).on_press(|s: &mut State| say(s, Some(false))))
                    .child(choice("archive-online".into(), "Online, watch it", f.online == Some(true), p).on_press(|s: &mut State| say(s, Some(true))))
                    .child(field("archive-address", "Its address, if it is online", "https://shop.example", &f.address, address, |s| say(s, Some(true)), p).w(0.0).grow(1.0).shrink()));
        }
    }
    let differs = (!l.only_here.is_empty()).then_some(" What is online can differ from this folder, which has changes that are only here.");
    out.child(body(format!("{watching}{}", differs.unwrap_or_default()), if x.packages == 0 { p.warn } else { p.muted }).wrap())
}
/// Why it cannot be archived now.
pub(super) fn blocked(l: &Look, p: &Pal) -> El {
    col().gap(6.0).child(t("It cannot be archived now", STRONG, p.warn)).children(l.blocks.iter().map(|b| body(format!("{b}."), p.text).wrap()))
}
/// Its two labels are one button of one width, so nothing moves.
pub(super) fn go(s: &State, f: &Form, l: &Look, p: &Pal) -> El {
    const W: f32 = 190.0;
    const KEY: &str = "archive-go";
    if matches!(f.stage, Stage::Looking) || !l.outside.is_empty() && !f.links || !settled(f, l) {
        return steady(KEY, "Archive", W, false, p, |_| {});
    }
    if s.open.sure.as_deref() == Some(KEY) {
        return button(KEY, "Really remove the folder?", inter(13.5, 500.0), p.bad, p.surface, 6.0).border(1.0, p.bad).px(0.0).w(W).min_w(W).on_press(|s: &mut State| { s.open.sure = None; make_archive(s); });
    }
    primary(KEY, "Archive").px(0.0).w(W).min_w(W).on_press(|s: &mut State| s.open.sure = Some(KEY.into()))
}
pub(super) fn begin(i: usize, p: &Pal) -> El {
    link("archive".into(), "Archive", p).on_press(move |s: &mut State| open_archive(s, i))
}
pub(super) fn again(p: &Pal) -> El {
    secondary("backup-again", "Try again", p).on_press(look_at_backup)
}

/// Instead of the projects, below the filters.
pub(super) fn list(s: &State, p: &Pal) -> El {
    let out = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0);
    let all = match &s.backup.archives {
        None => return out.child(row().px(14.0).py(14.0).child(wait("Looking", p))),
        Some(Err(e)) => return out.child(col().px(14.0).py(14.0).gap(10.0).items_start().child(body(format!("The list of archives could not be read: {e}"), p.bad).wrap()).child(link("archives-again".into(), "Try again", p).on_press(show))),
        Some(Ok(all)) if all.is_empty() => return out.child(row().px(14.0).py(14.0).child(body("Nothing is archived. A project's Overview has Archive for that.", p.muted).wrap())),
        Some(Ok(all)) => all,
    };
    out.child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(all.iter().map(|(a, how)| one(s, a, how, p))))
}
fn one(s: &State, a: &Archived, how: &How, p: &Pal) -> El {
    let at = a.at_ms;
    let (says, tone) = match how {
        How::Here => (None, p.muted),
        How::Unknown(e) if e.is_empty() => (None, p.muted),
        How::Unknown(e) => (Some(format!("It could not be checked: {e}")), p.warn),
        How::Gone => (Some("The file is not there any more. If you moved it, choose it after pressing Restore.".to_string()), p.bad),
        How::Changed => (Some("The file has another size than when it was made, so it may be damaged.".into()), p.bad),
        How::Working => (Some("UanOps is working on it.".into()), p.muted),
        How::PutBack => (Some(format!("Archiving was cut off. Nothing was deleted, but the folder may be called {} now.", a.aside())), p.warn),
        How::Finish => (Some(format!("It is archived, but deleting its folder was cut off. What is left is in {}.", a.aside())), p.warn),
    };
    let doing = s.backup.settling == Some(at);
    let act = match how {
        _ if doing => wait("Working", p),
        How::Working => row(),
        How::PutBack => secondary(&format!("archive-back-{at}"), "Put the folder back", p).on_press(move |s: &mut State| settle_archive(s, at, false)),
        How::Finish => sure(s, format!("archive-finish-{at}"), "Finish deleting", "Really delete what is left?", p, move |s| settle_archive(s, at, true)),
        _ => { let a = a.clone(); secondary(&format!("archive-restore-{at}"), "Restore", p).on_press(move |s: &mut State| restore_archived(s, &a)) }
    };
    let what = if a.bytes > 0 && !matches!(how, How::PutBack | How::Working) { format!("Archived {}, {}", ago(at), size(a.bytes / 1024)) } else { format!("Begun {}", ago(at)) };
    row().key(format!("archived-{at}")).px(14.0).py(10.0).gap(14.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(col().w(0.0).grow(1.0).shrink().gap(3.0)
            .child(row().gap(10.0).items_center().child(t(a.name.clone(), STRONG, p.text).shrink().truncate()).child(body(what, p.muted)))
            .child(t(a.file.clone(), SMALL, p.muted).wrap())
            .children(says.map(|x| body(x, tone).wrap()))
            .children((!matches!(how, How::Working | How::PutBack)).then(|| online(s, a, doing, p))))
        .child(act)
}
/// Its site, and what is known about it since.
fn online(s: &State, a: &Archived, doing: bool, p: &Pal) -> El {
    let at = a.at_ms;
    let mut acts = row().gap(14.0);
    let act = |key: String, label: &str, go: Box<dyn Fn(&mut State)>| if doing { t(label, SMALL, p.muted) } else { link(key, label, p).on_press(go) };
    let (text, tone) = match &a.online {
        None => {
            acts = acts.child(act(format!("archived-offline-{at}"), "Not online", Box::new(move |s| watch_archive(s, at, Some(Answer::Offline)))))
                .child(act(format!("archived-online-{at}"), "Online, watch it", Box::new(move |s| watch_archive(s, at, Some(Answer::Keep(String::new()))))));
            ("Is its site online? Nobody asked when it was archived.".to_string(), p.warn)
        }
        Some(Online::No { at_ms, said }) => return body(format!("Not online, {} {}.", if *said { "you said" } else { "Vercel said" }, ago(*at_ms)), p.muted).wrap(),
        Some(Online::Yes(w)) => {
            if !w.versions.is_empty() {
                acts = acts.child(act(format!("archived-check-{at}"), "Check now", Box::new(move |s| watch_archive(s, at, None))));
            }
            if w.url.starts_with("https://") {
                let url = w.url.clone();
                acts = acts.child(link(format!("archived-open-{at}"), "Open site", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err()));
            }
            if !doing {
                acts = acts.child(sure(s, format!("archived-down-{at}"), "It is offline now", "Really stop watching?", p, move |s| watch_archive(s, at, Some(Answer::Offline))));
            }
            let (says, tone) = watched(w, p);
            (format!("Online{}. {says}", if w.url.is_empty() { String::new() } else { format!(" at {}", w.url) }), tone)
        }
    };
    col().gap(6.0).pt(4.0).child(body(text, tone).wrap()).child(acts.items_center())
}
fn watched(w: &Watch, p: &Pal) -> (String, Color) {
    if w.versions.is_empty() {
        return (format!("It is not watched: {}.", w.blind.clone().unwrap_or_default()), p.bad);
    }
    let mut out = match (&w.problem, w.checked_ms) {
        (Some(e), Some(t)) => format!("Last checked {}, and no answer since: {e}. ", ago(t)),
        (Some(e), None) => format!("Not checked yet: {e}. "),
        (None, Some(t)) => format!("Checked {}. ", ago(t)),
        (None, None) => "Not checked yet. ".into(),
    };
    if !w.found.is_empty() {
        out += &format!("{}: {}. Restore the project to fix {}. ", crate::live::capital(&count(w.found.len(), "known vulnerability", "known vulnerabilities")), some(&w.found.iter().map(|k| format!("{} {} ({})", k.package, k.version, k.severity.word())).collect::<Vec<_>>()), if w.found.len() == 1 { "it" } else { "them" });
    } else if w.checked_ms.is_some() {
        out += &format!("No known vulnerability in {}{}. ", count(w.versions.len(), "package", "packages"), if w.problem.is_some() { " then" } else { "" });
    }
    if let Some(b) = &w.blind {
        out += &format!("{}.", crate::live::capital(b));
    }
    let tone = if !w.found.is_empty() { p.bad } else if w.problem.is_some() { p.warn } else { p.muted };
    (out.trim_end().into(), tone)
}
/// For the dashboard: how urgent, what, and why.
pub(super) fn jobs(s: &State) -> Vec<(u8, String, String)> {
    let Some(Ok(all)) = &s.backup.archives else { return Vec::new() };
    let mut out = Vec::new();
    for (a, _) in all.iter().filter(|(a, _)| a.going.is_none()) {
        match &a.online {
            None => out.push((6, format!("Is {} online?", a.name), "It is archived, and nobody watches it".into())),
            Some(Online::Yes(w)) if w.worst() >= Some(uanops_core::packages::Severity::High) => {
                let worst = w.found.iter().max_by_key(|k| k.severity).unwrap();
                out.push((if worst.severity == uanops_core::packages::Severity::Critical { 3 } else { 4 }, format!("{} in {}, archived but online", worst.package, a.name), worst.title.clone()));
            }
            Some(Online::Yes(w)) if !w.versions.is_empty() && w.checked_ms.unwrap_or(a.at_ms) + 3 * 86_400_000 < uanops_core::packages::now_ms() => out.push((6, format!("{} is not watched", a.name), "Its site is online, and nothing could be looked up for days".into())),
            _ => {}
        }
    }
    out
}
