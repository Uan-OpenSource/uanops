//! Housekeeping: what takes space and can be made again, ticked by the person, and what only they can judge.
use super::live::{ago, count, notice};
use super::patch::checkbox;
use super::project::{GIT, sure};
use super::table::{cell, room};
use super::*;
use crate::live::{look_around, remove_things};
use std::collections::BTreeSet;
use uanops_core::registry::HostId;
use uanops_core::tidy::{Kind, Look, Thing, size};

/// How many of a kind are listed before the rest is asked for.
const FIRST: usize = 6;
const SIDE: f32 = 300.0;

#[derive(Default)]
pub struct Tidy {
    pub look: Option<Look>,
    /// How far it is, while it looks.
    pub looking: Option<(usize, usize)>,
    /// What is being removed now.
    pub removing: Option<String>,
    pub ticks: BTreeSet<String>,
    /// Kinds of which everything is listed.
    pub whole: BTreeSet<Kind>,
}
impl Tidy {
    fn of(&self, kind: Kind) -> impl Iterator<Item = &Thing> {
        self.look.iter().flat_map(|l| &l.things).filter(move |t| t.kind == kind)
    }
    pub fn ticked(&self) -> Vec<Thing> {
        self.look.iter().flat_map(|l| &l.things).filter(|t| t.blocked.is_none() && self.ticks.contains(&t.id)).cloned().collect()
    }
    fn idle(&self) -> bool {
        self.looking.is_none() && self.removing.is_none()
    }
}

fn weight<'a>(all: impl Iterator<Item = &'a Thing>) -> u64 {
    all.filter_map(|t| t.kb).sum()
}
fn place(h: &HostId) -> String {
    match h { HostId::Local => "This machine".into(), HostId::Wsl(d) => format!("WSL: {d}") }
}

fn group(s: &State, kind: Kind, p: &Pal) -> Option<El> {
    let all: Vec<&Thing> = s.tidy.of(kind).collect();
    if all.is_empty() {
        return None;
    }
    let free: Vec<String> = all.iter().filter(|t| t.blocked.is_none()).map(|t| t.id.clone()).collect();
    let every = !free.is_empty() && free.iter().all(|id| s.tidy.ticks.contains(id));
    let kb = weight(all.iter().copied());
    let note = if kb > 0 { format!("{}. {}", size(kb), kind.after()) } else { kind.after().into() };
    let end = (!free.is_empty() && s.tidy.idle()).then(|| link(format!("tidy-all-{}", kind as usize), if every { "Clear" } else { "Select all" }, p).on_press(move |s: &mut State| {
        for id in &free {
            if every { s.tidy.ticks.remove(id); } else { s.tidy.ticks.insert(id.clone()); }
        }
    }));
    let shown = if s.tidy.whole.contains(&kind) { all.len() } else { FIRST.min(all.len()) };
    let room = room(SIDE + 40.0);
    let last = if room > 700.0 { 150.0 } else { 0.0 };
    let several = s.tidy.look.as_ref().is_some_and(|l| l.disks.len() > 1);
    let mut out = panel_with(kind.name(), &note, end, p);
    for (n, t) in all.iter().take(shown).enumerate() {
        let app = t.project.as_ref().and_then(|id| s.apps.iter().find(|a| a.id == *id));
        let name = match (app, t.kind) { (Some(a), _) => a.name.clone(), (_, Kind::Cache) if several => format!("{}, {}", t.what, place(&t.host)), _ => t.what.clone() };
        let what = match (&t.blocked, t.kind) {
            (Some(why), _) => why.clone(),
            (_, Kind::Cache) => t.note.clone(),
            _ if t.note.is_empty() => t.what.clone(),
            _ => format!("{}. {}", t.what, t.note),
        };
        let on = s.tidy.ticks.contains(&t.id) && t.blocked.is_none();
        let mut r = line(p);
        if t.blocked.is_none() && s.tidy.idle() {
            let id = t.id.clone();
            let flip = move |s: &mut State| if !s.tidy.ticks.remove(&id) { s.tidy.ticks.insert(id.clone()); };
            r = r.key(format!("tidy-{}-{n}", kind as usize)).hover(p.muted.alpha(0.14)).on_press(flip.clone())
                .child(checkbox(format!("tidy-tick-{}-{n}", kind as usize), format!("Remove {} of {name}", t.what), on.then_some(8.0), p).on_press(flip));
        } else {
            r = r.child(el().w(16.0));
        }
        let quiet = t.blocked.is_some();
        out = out.child(r.child(t_name(name, quiet, p)).child(body(what, p.muted).w(0.0).grow(1.0).shrink().truncate())
            .children(cell(last, body(t.used_ms.map_or(String::new(), |ms| format!("Commit {}", ago(ms))), p.muted)))
            .child(right(70.0, body(t.kb.map_or(String::new(), size), if quiet { p.muted } else { p.text }))));
    }
    if all.len() > FIRST {
        let more = shown < all.len();
        out = out.child(line(p).child(link(format!("tidy-more-{}", kind as usize), &if more { format!("Show all {}", all.len()) } else { "Show fewer".into() }, p)
            .on_press(move |s: &mut State| if !s.tidy.whole.remove(&kind) { s.tidy.whole.insert(kind); })));
    }
    Some(out)
}
fn t_name(name: String, quiet: bool, p: &Pal) -> El {
    t(name, STRONG, if quiet { p.muted } else { p.text }).w(170.0).truncate()
}

/// What stays a person's to decide: it only leads there.
fn glances(s: &State, look: &Look, p: &Pal) -> El {
    let mut rows = Vec::new();
    for g in &look.glances {
        rows.extend(s.apps.iter().position(|a| a.id == g.project).map(|i| (i, g.text.clone(), if g.git { GIT } else { 0 })));
    }
    for (i, a) in s.apps.iter().enumerate() {
        if a.ahead > 0 {
            rows.push((i, count(a.ahead as usize, "commit to push", "commits to push"), GIT));
        }
        if a.changed > 0 {
            rows.push((i, count(a.changed as usize, "file not committed", "files not committed"), GIT));
        }
    }
    rows.sort_by(|a, b| table::words(&s.apps[a.0].name, &s.apps[b.0].name));
    let mut out = panel("Only you can tell", "", p);
    if rows.is_empty() {
        out = out.child(line(p).child(body("Nothing left lying around.", p.muted)));
    }
    for (n, (i, text, tab)) in rows.into_iter().enumerate() {
        out = out.child(col().px(14.0).py(8.0).gap(2.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(table::name(format!("tidy-see-{n}"), s, i, tab, STRONG, SIDE - 30.0, p)).child(body(text, p.muted).w(SIDE - 30.0).wrap()));
    }
    out
}

fn disks(look: &Look, p: &Pal) -> El {
    let rows = look.disks.iter().map(|(h, (used, all))| (place(h), format!("{} free", size(all.saturating_sub(*used))), *used as f32 / (*all).max(1) as f32));
    let mut out = panel("Disk", "", p);
    for (name, free, part) in rows {
        out = out.child(col().px(14.0).py(10.0).gap(7.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().child(body(name, p.text).w(0.0).grow(1.0).shrink().truncate()).child(body(free, p.muted)))
            .child(row().h(6.0).w_full().radius(3.0).fill(p.muted.alpha(0.2)).child(el().h(6.0).w((SIDE - 30.0) * part.clamp(0.0, 1.0)).radius(3.0).fill(p.muted))));
    }
    out
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let now = &s.tidy;
    let note = match &now.look { Some(l) if now.looking.is_none() => format!("Looked {}", ago(l.at_ms)), _ => String::new() };
    let again = now.idle().then(|| secondary("tidy-look", "Look again", p).on_press(look_around));
    let top = header("Housekeeping", &note, p).children(again);
    let doing = match (&now.looking, &now.removing) {
        (_, Some(what)) => Some(format!("Removing {what}")),
        (Some((n, all)), _) => Some(if *all == 0 { "Measuring".into() } else { format!("Measuring, {n} of {all}") }),
        _ => None,
    };
    let doing = doing.map(|text| row().h(34.0).px(14.0).gap(10.0).items_center().radius(8.0).fill(p.surface).border(1.0, p.line).child(spinner(p)).child(body(text, p.muted)));
    let main = col().px(20.0).py(18.0).gap(12.0).child(top)
        .child(body("What takes space and can be made again. Nothing is removed until you tick it and say so. Your code, settings and .env files are never listed here.", p.muted).wrap())
        .children(s.notice.iter().map(|_| notice(s, p))).children(doing);
    let Some(look) = &now.look else { return main };
    let groups: Vec<El> = Kind::ALL.into_iter().filter_map(|k| group(s, k, p)).collect();
    let empty = (groups.is_empty() && now.looking.is_none()).then(|| panel("All tidy", "", p).child(line(p).child(body("There is nothing here worth removing.", p.muted))));
    let ticked = now.ticked();
    let bar = (!ticked.is_empty() && now.idle()).then(|| {
        let kb = weight(ticked.iter());
        let much = if kb > 0 { format!(", {}", size(kb)) } else { String::new() };
        // Asked once more, with what it means.
        let lost: Vec<&str> = Kind::ALL.into_iter().filter(|k| ticked.iter().any(|t| t.kind == *k)).map(Kind::after).collect();
        row().px(14.0).py(10.0).gap(14.0).items_center().radius(8.0).fill(p.surface).border(1.0, edge(p))
            .child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(t(format!("{} selected{much}", ticked.len()), STRONG, p.text)).child(body(lost.join(". ") + ".", p.muted).wrap()))
            .child(sure(s, "tidy-go".into(), "Remove", &format!("Yes, remove {}", ticked.len()), p, remove_things))
    });
    main.child(row().grow(1.0).min_h(0.0).gap(12.0).items_start()
        .child(col().w(0.0).grow(1.0).shrink().h_full().gap(12.0)
            .child(col().key("tidy-list").grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().gap(12.0).children(empty).children(groups)
                .children(look.problems.iter().map(|e| body(e.clone(), p.warn).wrap())))).children(bar))
        .child(col().key("tidy-side").w(SIDE).min_w(SIDE).h_full().scroll(ScrollSpec::default()).child(col().gap(12.0).child(disks(look, p)).child(glances(s, look, p)))))
}
