//! Committing several finished updates at once, from a list that is confirmed first.

use super::live::{count, open};
use super::patch::{checkbox, wording};
use super::project::PACKAGES;
use super::*;
use crate::live::commit_listed;
use uanops_core::patch::{Stage, Wording, message};

/// The list as it was when it was opened. An update that ends later does not join it unseen.
#[derive(Default)]
pub struct Listed {
    pub rows: Vec<Ready>,
    /// The others with an update in their folder, and why each needs a look first.
    pub out: Vec<(String, String)>,
    /// Without the list of packages and checks.
    pub plain: bool,
}
pub struct Ready {
    pub id: String,
    /// Which update it is.
    pub at_ms: u64,
    pub on: bool,
}

fn list(s: &State) -> Listed {
    let mut all = Listed::default();
    for x in &s.apps {
        let Some(d) = s.patching.waiting(&x.id) else { continue };
        let why = if s.busy.contains_key(&x.id) { Some("Busy".into()) } else { d.doubt() };
        match why {
            Some(why) => all.out.push((x.id.clone(), why)),
            None => all.rows.push(Ready { id: x.id.clone(), at_ms: d.at_ms, on: d.caution().is_none() && x.behind == 0 }),
        }
    }
    all
}
pub fn show(s: &mut State) {
    s.listed = Some(list(s));
    s.listed_message.clear();
}
fn close(s: &mut State) {
    s.listed = None;
}

/// Under the projects with an update to finish.
pub(super) fn offer(s: &State, p: &Pal) -> Option<El> {
    let n = list(s).rows.len();
    (n > 0).then(|| row().gap(12.0).items_center().child(body(format!("{} ready to commit", count(n, "project is", "projects are")), p.muted))
        .child(secondary("commit-several", "Commit finished", p).on_press(show)))
}

fn go(s: &mut State, push: bool) {
    let Some(all) = s.listed.take() else { return };
    let words = Wording { own: s.listed_message.text.clone(), plain: all.plain };
    commit_listed(s, all.rows.into_iter().filter(|r| r.on).map(|r| (r.id, r.at_ms)).collect(), words, push);
}

pub(super) fn view(s: &State, p: &Pal) -> Option<El> {
    let all = s.listed.as_ref()?;
    let app = |id: &str| s.apps.iter().enumerate().find(|(_, x)| x.id == id);
    let (mut rows, mut titles) = (col(), Vec::new());
    for (n, r) in all.rows.iter().enumerate() {
        let Some((_, x)) = app(&r.id) else { continue };
        let Some(d) = s.patching.past.get(&r.id).and_then(|l| l.iter().find(|d| d.at_ms == r.at_ms)) else { continue };
        let title = message(d).0;
        if r.on && !titles.contains(&title) {
            titles.push(title);
        }
        let what: Vec<String> = d.changes.iter().map(|c| c.package.clone() + &c.now.as_ref().or(c.to.as_ref()).map_or(String::new(), |v| format!(" {v}"))).collect();
        let behind = (x.behind > 0).then(|| format!("{} behind the remote", x.behind));
        let warn: Vec<String> = d.caution().into_iter().chain(behind).collect();
        let (note, color) = if !warn.is_empty() { (warn.join("; "), p.warn) } else if x.ahead > 0 { (count(x.ahead as usize, "earlier commit", "earlier commits"), p.muted) } else { (String::new(), p.muted) };
        let flip = move |s: &mut State| if let Some(r) = s.listed.as_mut().and_then(|l| l.rows.get_mut(n)) { r.on = !r.on };
        rows = rows.child(line(p).key(format!("ready-{n}")).hover(p.muted.alpha(0.14)).on_press(flip)
            .child(checkbox(format!("ready-tick-{n}"), format!("Commit {}", x.name), r.on.then_some(8.0), p).on_press(flip))
            .child(t(x.name.clone(), STRONG, p.text).w(170.0).truncate()).child(body(what.join(", "), p.text).w(0.0).grow(1.0).shrink().truncate())
            .child(body(x.branch.clone(), p.muted).w(90.0).truncate()).child(row().w(220.0).justify_end().child(body(note, color).truncate())));
    }
    if !all.out.is_empty() {
        rows = rows.child(row().h(30.0).px(14.0).items_center().fill(p.page).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t("Need a look first", STRONG, p.text)));
    }
    for (n, (id, why)) in all.out.iter().enumerate() {
        let Some((i, x)) = app(id) else { continue };
        rows = rows.child(line(p).child(el().w(16.0)).child(t(x.name.clone(), STRONG, p.muted).w(170.0).truncate()).child(body(why.clone(), p.muted).w(0.0).grow(1.0).shrink().truncate())
            .child(link(format!("look-{n}"), "Open", p).on_press(move |s: &mut State| { close(s); open(i, PACKAGES)(s) })));
    }
    let n = all.rows.iter().filter(|r| r.on).count();
    let buttons = (n > 0).then(|| row().gap(8.0).child(secondary("list-commit", &format!("Commit {n}"), p).on_press(|s: &mut State| go(s, false)))
        .child(primary("list-push", &format!("Commit and push {n}")).on_press(|s: &mut State| go(s, true))));
    let hint = match &titles[..] { [] => String::new(), [one] => one.clone(), [first, ..] => format!("Each its own, such as {first}") };
    let words = (n > 0).then(|| wording("listed-message", hint, &s.listed_message, |s| &mut s.listed_message, (all.plain, |s| if let Some(l) = &mut s.listed { l.plain = !l.plain }), None, p));
    let panel = panel("Commit finished updates", &format!("{n} of {} selected", all.rows.len()), p).w(820.0).min_h(0.0).shrink().cursor(Cursor::Default).on_press(|_: &mut State| {})
        .child(col().key("ready").max_h(34.0 * 11.5).min_h(0.0).shrink().scroll(ScrollSpec::default()).child(rows)).children(words)
        .child(col().px(14.0).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body("Each project gets a commit of its own, with only the files the update changed. A push takes earlier commits of the branch along, and starts a deployment where one is set up.", p.muted).wrap()))
        .child(row().h(52.0).px(14.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().grow(1.0).child(link("list-close".into(), "Cancel", p).on_press(close))).children(buttons));
    Some(col().key("listed-over").absolute(0.0, 0.0).w_full().h_full().py(60.0).items_center().fill(Color::srgba(0x00000080)).modal(false, close).cursor(Cursor::Default).on_press(close).child(panel))
}

/// The word for an update that waits, and what to say of it.
pub(super) fn waits(d: &uanops_core::patch::Patch) -> (&'static str, bool, String) {
    let names = d.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>().join(", ");
    match d.doubt() {
        _ if d.stage == Stage::Interrupted => ("Interrupted", true, format!("Put it back, then update {names} again")),
        Some(why) if d.broke() => ("Broken", true, format!("{why}: {names}")),
        Some(why) => ("Not fixed", true, why),
        None => match d.caution() {
            Some(why) => ("To commit", true, format!("{why}: {names}")),
            None => ("To commit", false, format!("{names} installed and checked")),
        },
    }
}
