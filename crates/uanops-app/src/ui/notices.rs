//! What happened while nobody was looking: crashes, updates that went wrong, new serious vulnerabilities.
use super::live::{ago, count, notice, open};
use super::project::{OUTPUT, PACKAGES};
use super::table::{cell, sort, th, words};
use super::*;
use crate::live::{Bell, mark};
use uanops_core::notices::{Kind, Mark};

const SHOW: [(&str, Option<Kind>); 6] = [("All", None), ("New", None), ("Servers", Some(Kind::Server)), ("Updates", Some(Kind::Update)), ("Ready to try", Some(Kind::Ready)), ("Vulnerabilities", Some(Kind::Vulnerability))];
const NEW: usize = 1;

fn shown(b: &Bell, k: usize) -> bool {
    if k == NEW { b.new } else { SHOW[k].1.is_none_or(|kind| kind == b.kind) }
}
fn about(k: Kind) -> &'static str {
    match k { Kind::Server => "Server", Kind::Update => "Update", Kind::Ready => "Ready to try", Kind::Vulnerability => "Vulnerability", Kind::Alert => "Webhook" }
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let new = s.bell.iter().filter(|b| b.new).count();
    let newest = s.bell.first().map_or(0, |b| b.event.at_ms);
    let mut head = header("Notifications", &if new > 0 { format!("{new} new") } else if s.bell.is_empty() { String::new() } else { "Nothing new".into() }, p);
    if new > 0 {
        head = head.child(secondary("read-all", "Mark all as read", p).on_press(move |s: &mut State| mark(s, Mark::ReadTo(newest))));
    }
    if !s.bell.is_empty() {
        head = head.child(secondary("clear-all", "Clear all", p).on_press(move |s: &mut State| mark(s, Mark::GoneTo(newest))));
    }
    let mut chips = row().gap(6.0);
    for (k, (label, _)) in SHOW.iter().enumerate() {
        chips = chips.child(pill(format!("show-{k}"), label, s.bell.iter().filter(|b| shown(b, k)).count(), s.bell_show == k, p).on_press(move |s: &mut State| s.bell_show = k));
    }
    col().px(20.0).py(18.0).gap(12.0).child(head).children(s.notice.iter().map(|_| notice(s, p))).child(chips).child(list(s, p).h(0.0).grow(1.0))
}

fn list(s: &State, p: &Pal) -> El {
    const MOST: usize = 300;
    // New, when, project, about, dismiss.
    const W: [f32; 5] = [48.0, 96.0, 200.0, 104.0, 64.0];
    let at = |b: &Bell| s.apps.iter().position(|x| b.event.project.as_ref() == Some(&x.id));
    // A project that was removed is still known by its id.
    let name = |b: &Bell| at(b).map_or(b.event.project.clone().unwrap_or_default(), |i| s.apps[i].name.clone());
    let mut these: Vec<&Bell> = s.bell.iter().filter(|b| shown(b, s.bell_show)).collect();
    sort(s, "notices", &mut these, |c, a, b| match c {
        0 => a.new.cmp(&b.new),
        1 => a.event.at_ms.cmp(&b.event.at_ms),
        2 => words(&name(a), &name(b)),
        3 => a.kind.cmp(&b.kind),
        _ => words(&a.event.text, &b.event.text),
    });
    let h = |c: usize, label: &'static str, down: bool| th(s, "notices", c, label, down, p);
    let head = line(p).h(28.0).children(cell(W[0], h(0, "New", true))).children(cell(W[1], h(1, "When", false))).children(cell(W[2], h(2, "Project", false)))
        .children(cell(W[3], h(3, "About", false))).child(row().w(0.0).grow(1.0).shrink().child(h(4, "What", false))).child(right(W[4], el()));
    let mut rows = col();
    for b in these.iter().take(MOST) {
        let (e, i) = (&b.event, at(b));
        let id = uanops_core::notices::id(e);
        let key = format!("{}-{}", id.0, id.1);
        let (kind, seen, gone) = (b.kind, id.clone(), id);
        let color = if !b.new { p.muted } else if e.how == uanops_core::events::How::Failed || e.severity == Some(uanops_core::packages::Severity::Critical) { p.bad } else if kind == Kind::Ready { p.text } else { p.warn };
        let strong = |x: &str, c: Color| t(x, if b.new { STRONG } else { BODY }, c);
        let more = e.detail.lines().count().saturating_sub(1);
        let detail = e.detail.lines().next().map(|l| if more > 0 { format!("{l}, and {more} more") } else { l.to_string() });
        let project = match i {
            Some(i) => table::name(format!("notice-name-{key}"), s, i, 0, if b.new { STRONG } else { BODY }, W[2], p),
            None => strong(&name(b), p.text).w(W[2]).min_w(W[2]).truncate(),
        };
        rows = rows.child(line(p).key(format!("notice-{key}")).fill(p.surface).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(format!("{} {}", name(b), e.text))
            .on_press(move |s: &mut State| {
                mark(s, Mark::Read(seen.clone()));
                match (kind, i) {
                    (Kind::Alert, _) => s.page = PREFERENCES,
                    (Kind::Server, Some(i)) => open(i, OUTPUT)(s),
                    (_, Some(i)) => open(i, PACKAGES)(s),
                    _ => {}
                }
            })
            .children(cell(W[0], row().children(b.new.then(|| t("New", STRONG, p.text))))).children(cell(W[1], body(ago(e.at_ms), p.muted).shrink().truncate())).child(project)
            .children(cell(W[3], body(about(kind), p.muted)))
            .child(row().w(0.0).grow(1.0).shrink().gap(10.0).child(strong(&e.text, color).shrink().truncate())
                .children(detail.map(|d| body(d, p.muted).w(0.0).grow(1.0).shrink().truncate())))
            .child(right(W[4], row().key(format!("dismiss-{key}")).hover_alone().focusable(true).role("button").label(format!("Dismiss {}", e.text))
                .child(t("Dismiss", inter(13.0, 500.0), p.muted)).on_press(move |s: &mut State| mark(s, Mark::Gone(gone.clone()))))));
    }
    if these.is_empty() {
        rows = rows.child(row().px(14.0).py(12.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(if s.bell.is_empty() {
            "Nothing to report. Servers that crash, updates that go wrong and new critical or high vulnerabilities turn up here."
        } else { "Nothing that fits." }, p.muted).w(0.0).grow(1.0).shrink().wrap()));
    }
    if these.len() > MOST {
        rows = rows.child(line(p).child(body(format!("{} older ones are not shown.", these.len() - MOST), p.muted)));
    }
    panel("What happened", &count(these.len(), "entry", "entries"), p).min_h(0.0).child(head).child(col().key("notices").grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
}
