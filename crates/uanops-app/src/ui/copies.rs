//! The copies UanOps keeps of its list of projects and its settings, in Settings and on an empty list.
use super::live::{ago, count};
use super::*;
use crate::live::{compare_copy, make_copy, restore_copy};
use uanops_core::copies::{By, Changes, Kept};

#[derive(Default)]
pub struct Copies {
    pub all: Vec<Kept>,
    /// Why the last one is not where it should be.
    pub problem: Option<String>,
    pub busy: bool,
    /// The one that may be restored, and what that would do.
    pub ask: Option<(String, Changes)>,
}

fn time(s: &State, ms: u64) -> String {
    let min = ms.saturating_add_signed(s.offset_ms) / 60_000 % 1440;
    format!("{}, {:02}:{:02}", super::dash::date(s, ms), min / 60, min % 60)
}
fn names(all: &[String]) -> String {
    match all.len() {
        0..=4 => all.join(", "),
        n => format!("{} and {} more", all[..3].join(", "), n - 3),
    }
}
/// What restoring does, a line for each.
fn says(ch: &Changes) -> Vec<String> {
    let mut out = Vec::new();
    if ch.is_none() {
        out.push("Nothing would change: all of it is as it was then.".into());
    }
    if !ch.back.is_empty() { out.push(format!("{} back: {}.", count(ch.back.len(), "project comes", "projects come"), names(&ch.back))); }
    if !ch.changed.is_empty() { out.push(format!("{} its own settings of then: {}.", count(ch.changed.len(), "project gets", "projects get"), names(&ch.changed)).replace("get its", "get their")); }
    if ch.settings { out.push("The settings on this page become as they were.".into()); }
    if ch.archives > 0 { out.push(format!("{} back in the list of archives.", count(ch.archives, "archive is", "archives are"))); }
    if !ch.stay.is_empty() { out.push(format!("Not in this copy, and staying as they are: {}.", names(&ch.stay))); }
    if !ch.enter.is_empty() { out.push(format!("To be entered again, because copies hold no secrets: {}.", ch.enter.join("; "))); }
    out
}

pub(super) fn settings(s: &State, p: &Pal) -> El {
    let c = &s.copies;
    let last = c.all.first().map_or("There is none yet.".to_string(), |k| format!("The last one is from {}, with {}.", ago(k.made_ms), count(k.projects, "project", "projects")));
    let mut out = panel("Copies of your list and settings", "", p).child(col().px(14.0).py(11.0).gap(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body(last, p.text).wrap())
        .child(body("UanOps makes one a day when something changed, and keeps the last ten. If you chose a folder for backups, they go there too. Values of environment variables and the webhook's address are left out.", p.muted).wrap())
        .children(c.problem.iter().map(|e| body(e.clone(), p.warn).wrap()))
        .child(row().gap(8.0).child(steady("copy-now", "Back up now", 108.0, !c.busy && !s.apps.is_empty(), p, make_copy))
            .child(steady("copy-folder", "Show folder", 104.0, !c.all.is_empty(), p, crate::live::show_copies))));
    for k in &c.all {
        let file = k.file.clone();
        let open = c.ask.as_ref().filter(|(f, _)| *f == k.file);
        let why = match k.by { By::Day => "", By::Person => "Made by you", By::Restore => "Before you restored another" };
        out = out.child(row().h(36.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body(time(s, k.made_ms), p.text).w(140.0).min_w(140.0)).child(body(count(k.projects, "project", "projects"), p.muted).w(82.0).min_w(82.0))
            .child(body(why, p.muted).w(0.0).grow(1.0).shrink().truncate())
            .child(link(format!("kept-{}", k.file), if open.is_some() { "Close" } else { "Restore" }, p).on_press(move |s: &mut State| compare_copy(s, &file))));
        if let Some((file, ch)) = open {
            let file = file.clone();
            let mut more = col().px(14.0).pb(12.0).gap(6.0);
            for line in says(ch) {
                more = more.child(body(line, p.text).wrap());
            }
            if !ch.is_none() {
                more = more.child(body("What is there now is kept as a copy first.", p.muted).wrap()).child(row().child(steady("copy-restore", "Restore this copy", 146.0, !c.busy, p, move |s: &mut State| restore_copy(s, &file))));
            }
            out = out.child(more);
        }
    }
    out
}

/// On an empty list, when there is something to go back to. The fullest one of the newest, so that one mistake is not offered as the way back.
pub(super) fn offer(s: &State, p: &Pal) -> Option<El> {
    let c = &s.copies;
    let k = c.all.iter().max_by_key(|k| (k.projects, k.made_ms)).filter(|_| s.apps.is_empty())?;
    let file = k.file.clone();
    Some(panel("Your list is empty, but there is a copy of it", "", p).key("offer").child(row().px(14.0).pb(14.0).gap(16.0).items_center()
        .child(body(format!("It is from {}, with {} and your settings. The projects themselves are not touched.", time(s, k.made_ms), count(k.projects, "project", "projects")), p.text).w(0.0).grow(1.0).shrink().wrap())
        .child(steady("copy-back", "Restore it", 104.0, !c.busy, p, move |s: &mut State| restore_copy(s, &file)))))
}
