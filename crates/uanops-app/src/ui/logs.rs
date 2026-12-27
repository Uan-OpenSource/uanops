//! What UanOps did and noticed, and what each project prints.
use super::live::{ago, count, notice, open, output};
use super::table::{cell, sort, th, words};
use super::*;
use uanops_core::events::{Area, Event, How};

#[derive(Default)]
pub struct Logs {
    /// Index into `SHOW`.
    pub show: usize,
    pub find: TextEdit,
    /// Narrows the activity to one project and shows its output.
    pub project: Option<String>,
    /// The entry whose details are open, by its time.
    pub open: Option<u64>,
}

const SHOW: [(&str, Option<Area>); 7] = [("All", None), ("Problems", None), ("Servers", Some(Area::Servers)), ("Packages", Some(Area::Packages)), ("Git", Some(Area::Git)), ("Security", Some(Area::Security)), ("Projects", Some(Area::Projects))];
const PROBLEMS: usize = 1;

fn shown(e: &Event, k: usize) -> bool {
    if k == PROBLEMS { e.how != How::Done } else { SHOW[k].1.is_none_or(|a| a == e.area) }
}
/// A project that was removed is still known by its id.
fn name<'a>(s: &'a State, e: &'a Event) -> &'a str {
    let id = e.project.as_deref().unwrap_or("");
    s.apps.iter().find(|x| x.id == id).map_or(id, |x| &x.name)
}
/// Its name, leading to it as long as it is still there.
fn project(key: String, s: &State, e: &Event, w: f32, p: &Pal) -> El {
    match s.apps.iter().position(|x| e.project.as_ref() == Some(&x.id)) {
        Some(i) => table::name(key, s, i, 0, inter(13.5, 500.0), w, p),
        None => t(name(s, e), inter(13.5, 500.0), p.text).w(w).truncate(),
    }
}
fn tone(e: &Event, p: &Pal) -> Color {
    match e.how { How::Done => p.text, How::Warn => p.warn, How::Failed => p.bad }
}

fn found<'a>(s: &'a State, id: Option<&str>, find: &str) -> Vec<&'a Event> {
    let find = find.trim().to_lowercase();
    s.events.iter().filter(|e| id.is_none_or(|id| e.project.as_deref() == Some(id)))
        .filter(|e| find.is_empty() || [e.text.as_str(), &e.detail, name(s, e)].iter().any(|t| t.to_lowercase().contains(&find))).collect()
}
/// What UanOps did with one project.
pub(super) fn of<'a>(s: &'a State, id: &str, find: &str) -> Vec<&'a Event> {
    found(s, Some(id), find)
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let one = s.logs.project.as_ref().and_then(|id| s.apps.iter().position(|x| x.id == *id));
    let mine = found(s, one.map(|i| s.apps[i].id.as_str()), &s.logs.find.text);
    let mut chips = row().flex_wrap().shrink().min_w(0.0).gap(6.0);
    for (k, (label, _)) in SHOW.iter().enumerate() {
        chips = chips.child(pill(format!("show-{k}"), label, mine.iter().filter(|e| shown(e, k)).count(), s.logs.show == k, p).on_press(move |s: &mut State| s.logs.show = k));
    }
    let bar = row().flex_wrap().gap(12.0).items_center().child(chips.grow(1.0)).child(search("find-log", "Find in logs", "Find", &s.logs.find, |s| &mut s.logs.find, p));
    let head = header("Logs", &one.map_or("What UanOps did and noticed".into(), |i| s.apps[i].name.clone()), p)
        .children(one.map(|i| secondary("open-project", "Open project", p).on_press(open(i, 0))));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0).child(head).children(s.notice.iter().map(|_| notice(s, p))).child(bar)
        .child(activity(s, &mine, s.logs.show, one.is_none(), p).h(0.0).grow(1.0))
        .children(one.map(|i| output(s, &s.apps[i], &s.apps[i].id, &s.logs.find.text, p).h(0.0).grow(1.4)));
    table::beside(main, side(s, one, p), 200.0, p)
}

pub(super) fn activity(s: &State, mine: &[&Event], show: usize, names: bool, p: &Pal) -> El {
    const MOST: usize = 300;
    const W: [f32; 3] = [104.0, 190.0, 84.0];
    let mut these: Vec<&&Event> = mine.iter().filter(|e| shown(e, show)).collect();
    let how = |e: &Event| match e.how { How::Done => 0, How::Warn => 1, How::Failed => 2 };
    sort(s, "logs", &mut these, |c, a, b| match c {
        0 => a.at_ms.cmp(&b.at_ms),
        1 => words(name(s, a), name(s, b)),
        2 => words(&a.text, &b.text),
        _ => how(a).cmp(&how(b)),
    });
    let h = |c: usize, label: &'static str, down: bool| th(s, "logs", c, label, down, p);
    let head = line(p).h(28.0).children(cell(W[0], h(0, "When", false))).children(names.then(|| cell(W[1], h(1, "Project", false))).flatten())
        .child(row().w(0.0).grow(1.0).shrink().child(h(2, "What", false))).child(right(W[2], h(3, "Result", true)));
    let mut rows = col();
    for (i, e) in these.iter().take(MOST).enumerate() {
        let (at, more) = (e.at_ms, !e.detail.is_empty());
        let on = more && s.logs.open == Some(at);
        let mut r = line(p).key(format!("event-{i}")).fill(if on { p.tint } else { p.surface }).children(cell(W[0], body(ago(at), p.muted).shrink().truncate()));
        if names {
            r = r.child(project(format!("event-name-{i}"), s, e, W[1], p));
        }
        r = r.child(row().w(0.0).grow(1.0).shrink().gap(10.0).child(body(e.text.clone(), tone(e, p)).shrink().truncate())
                .children((more && !on).then(|| body(e.detail.lines().next().unwrap_or("").to_string(), p.muted).w(0.0).grow(1.0).shrink().truncate())))
            .child(right(W[2], match e.how { How::Done => el(), How::Warn => chip("Check".into(), p.warn), How::Failed => chip("Failed".into(), p.bad) }));
        if more {
            r = r.hover(p.muted.alpha(0.14)).focusable(true).role("button").label(e.text.clone()).on_press(move |s: &mut State| s.logs.open = if s.logs.open == Some(at) { None } else { Some(at) });
        }
        rows = rows.child(r);
        if on {
            let id = e.project.clone().unwrap_or_default();
            let whole = format!("{}: {}\n\n{}\n", name(s, e), e.text, e.detail.trim_end());
            rows = rows.child(col().px(14.0).pl(14.0 + W[0] + 12.0 + if names { W[1] + 12.0 } else { 0.0 }).py(9.0).gap(4.0).fill(p.page).child(row().child(copy("cp-event", s, "Copy", "Copy this entry", p, move |s| if id.is_empty() { uanops_core::veil::Veil::default().hide(&whole) } else { super::copy::safe(s, &id, &whole) }))).children(e.detail.lines().map(|l| t(if l.is_empty() { " " } else { l }, inter(12.5, 400.0), p.text).wrap())));
        }
    }
    if these.is_empty() {
        rows = rows.child(line(p).child(body(if s.events.is_empty() || (!names && mine.is_empty() && s.open.find.text.trim().is_empty() && s.logs.find.text.trim().is_empty()) { "Nothing yet. Starts, updates, commits and crashes appear here from now on." } else { "Nothing that fits." }, p.muted)));
    }
    if these.len() > MOST {
        rows = rows.child(line(p).child(body(format!("{} more entries. Use Find to narrow it down.", these.len() - MOST), p.muted)));
    }
    panel("Activity", &count(these.len(), "entry", "entries"), p).min_h(0.0).child(head).child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
}

/// Every project, those that run or crashed first.
fn side(s: &State, one: Option<usize>, p: &Pal) -> El {
    let item = |key: String, name: &str, on: bool, state: (&str, Color)| row().key(key).h(30.0).px(10.0).gap(8.0).items_center().radius(6.0).fill(if on { p.tint } else { p.surface })
        .hover(p.muted.alpha(0.14)).focusable(true).role("button").label(name.to_string())
        .child(t(name, inter(13.5, if on { 600.0 } else { 400.0 }), p.text).w(0.0).grow(1.0).shrink().truncate()).child(t(state.0, SMALL, state.1));
    let mut all: Vec<(usize, &App)> = s.apps.iter().enumerate().collect();
    all.sort_by_key(|(_, x)| (!x.on, x.crashed.is_none(), x.name.to_lowercase()));
    let list = col().gap(1.0).children(all.into_iter().map(|(i, x)| {
        let id = x.id.clone();
        let state = if x.on { ("Running", p.good) } else if x.crashed.is_some() { ("Crashed", p.bad) } else { ("", p.muted) };
        item(format!("log-{i}"), &x.name, one == Some(i), state).on_press(move |s: &mut State| s.logs.project = Some(id.clone()))
    }));
    col().w(260.0).h_full().px(12.0).py(18.0).gap(10.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(row().px(10.0).child(t("Output of", STRONG, p.text)))
        .child(item("log-all".into(), "Activity only", one.is_none(), ("", p.muted)).on_press(|s: &mut State| s.logs.project = None))
        .child(table::rest(list, table::narrow()))
}

/// The last few, on the dashboard.
pub(super) fn recent(s: &State, most: usize, p: &Pal) -> El {
    let mut out = panel("Recent activity", "", p);
    for (i, e) in s.events.iter().take(most).enumerate() {
        let at = e.at_ms;
        out = out.child(line(p).h(29.0).key(format!("recent-{i}-{at}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(e.text.clone())
            .on_press(move |s: &mut State| { s.page = LOGS; s.logs = Logs { open: Some(at), ..Default::default() }; })
            .child(body(ago(at), p.muted).w(64.0).truncate()).child(project(format!("recent-name-{i}"), s, e, 100.0, p))
            .child(body(e.text.clone(), tone(e, p)).w(0.0).grow(1.0).shrink().truncate()));
    }
    if s.events.is_empty() { out.child(line(p).child(body("Nothing yet.", p.muted))) } else { out }
}
