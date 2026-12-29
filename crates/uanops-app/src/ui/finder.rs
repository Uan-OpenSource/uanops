//! Ctrl K: goes to any project or page, or does something to one, from the keyboard.
//!
//! The list is made when it opens and as the query changes, never under the reader's hands: a server that
//! stops meanwhile must not put another action below the highlight. What was picked is checked again when it runs.

use uanops_core::settings::Companion;
use super::live::{count, open};
use super::project::{GIT, OUTPUT, PACKAGES, SAFETY, SETTINGS};
use uanops_core::tools::{SCANNERS, about as tool};
use super::*;
use crate::launch::With;
use uanops_core::control::Action;
use rune::{Key, KeyEvent, Tx};

/// More than fits is found by typing on.
const MOST: usize = 50;

#[derive(Default)]
pub struct Finder {
    pub open: bool,
    pub query: TextEdit,
    /// The query the rows are for.
    made: Option<String>,
    rows: Vec<Entry>,
    sel: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    title: String,
    /// Other words it goes by.
    also: String,
    what: What,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Page(usize),
    ScanAll,
    Refresh,
    Theme,
    /// A page of the manual.
    Help(&'static str),
    Tooltips,
    /// Where a package is used, or a vulnerability is known.
    Find(String),
    /// Something with one project, by id.
    Project(String, Do),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    Tab(usize),
    Act(Action),
    Scan,
    /// With one tool, by its id.
    ScanWith(&'static str),
    Update,
    Launch(With),
}

/// All there is to pick now, in the order of equally good matches.
fn everything(s: &State) -> Vec<Entry> {
    let sample = s.source == Source::Sample;
    let mut out = Vec::new();
    let mut order: Vec<usize> = (0..s.apps.len()).collect();
    order.sort_by(|&a, &b| s.apps[b].on.cmp(&s.apps[a].on).then_with(|| table::words(&s.apps[a].name, &s.apps[b].name)));
    let about = |x: &App, title: String, also: &str, what: Do| Entry { title, also: format!("{also} {}", x.id).to_lowercase(), what: What::Project(x.id.clone(), what) };
    out.extend(order.iter().map(|&i| about(&s.apps[i], s.apps[i].name.clone(), "open details", Do::Tab(0))));
    let mut plain = |title: &str, also: &str, what: What| out.push(Entry { title: title.into(), also: also.into(), what });
    for (i, (name, also)) in [("Dashboard", "home"), ("Projects", ""), ("Patches", "updates"), ("Security", "vulnerabilities overrides"), ("Dependencies", "packages"), ("Logs", "activity output"), ("Terminal", "shell console")].into_iter().enumerate() {
        if !sample || i < 4 {
            plain(name, also, What::Page(i));
        }
    }
    if !sample {
        plain("Housekeeping", "clean tidy disk space cache free", What::Page(TIDY));
        plain("Notifications", "alerts crashes new", What::Page(NOTICES));
        plain("Settings", "preferences options theme editor webhook", What::Page(PREFERENCES));
        plain("Add project", "new import", What::Page(ADD));
        if !s.apps.is_empty() && s.scanning.is_none() {
            plain("Scan all projects", "check", What::ScanAll);
        }
        plain("Refresh", "reload status", What::Refresh);
    }
    plain("Help", "manual how f1", What::Page(HELP));
    plain(if s.explain { "Turn tooltips off" } else { "Show tooltips" }, "explain help f2", What::Tooltips);
    plain(if s.light { "Use dark theme" } else { "Use light theme" }, "switch", What::Theme);
    for &i in &order {
        let x = &s.apps[i];
        if x.project.is_none() {
            continue;
        }
        let n = &x.name;
        if !s.busy.contains_key(&x.id) && !x.checking && x.problem.is_none() {
            if x.ours {
                out.push(about(x, format!("Stop {n}"), "end", Do::Act(Action::Stop)));
                out.push(about(x, format!("Restart {n}"), "", Do::Act(Action::Restart)));
            } else if !x.on {
                out.push(about(x, format!("Start {n}"), "run", Do::Act(Action::Start)));
                if x.scripts.iter().any(|(n, _)| n == "build") {
                    out.push(about(x, format!("Build and start {n}"), "run production", Do::Act(Action::StartProduction)));
                }
            }
        }
        if s.scanning.is_none() {
            out.push(about(x, format!("Full scan of {n}"), "check updates", Do::Scan));
            for t in SCANNERS.iter().map(|t| t.about()).filter(|t| !s.settings.off.contains(t.id)) {
                out.push(about(x, format!("Check security of {n}"), &format!("scan vulnerabilities overrides cve {}", t.name), Do::ScanWith(t.id)));
            }
        }
        if patch::ready(s, x) > 0 {
            out.push(about(x, format!("Update {n}"), "patch fix", Do::Update));
        }
        for (tab, name, also) in [(OUTPUT, "logs", "output activity server"), (GIT, "Git", "commit push pull branch"), (PACKAGES, "packages", "patches updates"), (SAFETY, "security", "vulnerabilities overrides"), (SETTINGS, "settings", "")] {
            out.push(about(x, format!("{n} {name}"), also, Do::Tab(tab)));
        }
        if x.on {
            out.push(about(x, format!("Open {n} in the browser"), "", Do::Launch(With::Browser)));
        }
        for (with, name, also) in [(With::Editor, "in the editor", "code"), (With::Terminal, "in a terminal", "shell"), (With::Files, "in files", "folder")] {
            out.push(about(x, format!("Open {n} {name}"), also, Do::Launch(with)));
        }
        for c in Companion::ALL.into_iter().filter(|c| s.settings.has(*c)) {
            out.push(about(x, format!("Open {n} in {}", c.name()), "", Do::Launch(With::Companion(c))));
        }
    }
    out.extend(help::topics().map(|(file, title, words)| Entry { title: format!("Help: {title}"), also: format!("manual {words}"), what: What::Help(file) }));
    out
}

/// How well an entry fits: every word asked for has to be somewhere in it.
fn fits(e: &Entry, query: &str) -> Option<u32> {
    let title = e.title.to_lowercase();
    query.split_whitespace().map(|q| {
        let words = || title.split(|c: char| !c.is_alphanumeric());
        if words().any(|w| w == q) { Some(4) }
        else if words().any(|w| w.starts_with(q)) { Some(3) }
        else if title.contains(q) { Some(2) }
        else if e.also.contains(q) { Some(1) }
        else { None }
    }).sum()
}

/// Packages with these letters, or the vulnerability of this number. Below what can be opened or done, unless named exactly.
fn places(s: &State, query: &str) -> Vec<(u32, Entry)> {
    const MOST: usize = 8;
    if s.source == Source::Sample || query.len() < 2 {
        return Vec::new();
    }
    if uanops_core::search::is_id(query) {
        let id = query.to_uppercase();
        return vec![(5, Entry { title: format!("Which projects have {id}"), also: String::new(), what: What::Find(id) })];
    }
    let mut all: Vec<_> = s.used.iter().filter(|u| u.package.to_lowercase().contains(query)).collect();
    // Used by most first, as they are; the exact name before all.
    all.sort_by_key(|u| u.package != query);
    all.into_iter().take(MOST).map(|u| (if u.package == query { 3 } else { 1 }, Entry { title: format!("Package {}, in {}", u.package, count(u.projects(false), "project", "projects")), also: String::new(), what: What::Find(u.package.clone()) })).collect()
}

/// Makes the list again if the query is no longer the one it was made for.
pub fn sync(s: &mut State) {
    let query = s.finder.query.text.trim().to_lowercase();
    if !s.finder.open || s.finder.made.as_ref() == Some(&query) {
        return;
    }
    let mut rows: Vec<(u32, Entry)> = everything(s).into_iter().filter_map(|e| Some((fits(&e, &query)?, e))).collect();
    rows.extend(places(s, &query));
    if query.is_empty() {
        // Only the places to go and what concerns everything; the rest is found by typing.
        rows.retain(|(_, e)| !matches!(e.what, What::Help(_)) && !matches!(e.what, What::Project(_, d) if d != Do::Tab(0)));
    }
    rows.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    s.finder.rows = rows.into_iter().map(|r| r.1).take(MOST).collect();
    (s.finder.sel, s.finder.made) = (0, Some(query));
}

pub fn show(s: &mut State) {
    s.finder = Finder { open: true, ..Finder::default() };
    sync(s);
}

fn close(s: &mut State) {
    s.finder = Finder::default();
}

/// Keys nothing else wanted.
pub fn on_key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    let bare = !(e.mods.shift || e.mods.alt || e.mods.ctrl || e.mods.cmd);
    match e.key {
        Key::Function(1) if bare && !s.finder.open && s.listed.is_none() => help::show(s),
        Key::Left | Key::Right if e.mods.alt && !(e.mods.shift || e.mods.ctrl || e.mods.cmd) => super::trail::step(s, e.key == Key::Left),
        Key::Function(2) if bare => s.explain = !s.explain,
        Key::Escape if s.explain => s.explain = false,
        _ => return asks(s, e),
    }
    true
}
fn asks(s: &mut State, e: &KeyEvent) -> bool {
    let asked = (e.is_command('k') && !e.mods.shift && !e.mods.alt) || matches!(&e.key, Key::Text(t) if t == "/");
    if asked && !s.finder.open {
        show(s);
    }
    asked
}

fn run(s: &mut State, n: usize) {
    let Some(e) = s.finder.rows.get(n).cloned() else { return };
    close(s);
    let now = everything(s).iter().any(|x| x.what == e.what);
    match e.what {
        What::Page(ADD) => crate::live::open_add(s),
        What::Page(HELP) => help::show(s),
        What::Page(i) => {
            s.page = i;
            if i == 1 { s.only = None; }
        }
        What::Find(text) => {
            s.page = DEPENDENCIES;
            s.deps = deps::Deps { show: deps::EVERYTHING, package: s.used.iter().find(|u| u.package == text).map(|u| u.package.clone()), ..Default::default() };
            s.deps.find.text = text;
        }
        What::Help(file) => help::open(s, file),
        What::Tooltips => s.explain = !s.explain,
        What::ScanAll => crate::live::scan(s, true),
        What::Refresh => crate::live::refresh(s),
        What::Theme => crate::live::choose(s, uanops_core::settings::Change::Light(!s.light)),
        What::Project(id, what) => {
            let Some(i) = s.apps.iter().position(|a| a.id == id) else { return };
            // Each leads to where it can be followed. One that no longer applies only does that.
            match what {
                Do::Tab(tab) => open(i, tab)(s),
                Do::Launch(with) if now => crate::live::launch(s, i, with),
                Do::Launch(_) => open(i, 0)(s),
                Do::Act(a) => {
                    open(i, if a == Action::Stop { 0 } else { OUTPUT })(s);
                    if now {
                        crate::live::act(s, i, a);
                    }
                }
                Do::ScanWith(id) => {
                    open(i, SAFETY)(s);
                    if let Some(t) = tool(id).filter(|_| now) {
                        crate::live::scan_tool(s, &[i], t);
                    }
                }
                Do::Scan | Do::Update => {
                    open(i, PACKAGES)(s);
                    match what {
                        Do::Scan if now => crate::live::scan_one(s, i),
                        Do::Update if now => patch::update(s, i),
                        _ => {}
                    }
                }
            }
        }
    }
}

/// What to know about an entry before picking it.
fn note(s: &State, e: &Entry) -> String {
    let What::Project(id, what) = &e.what else { return String::new() };
    let Some(x) = s.apps.iter().find(|a| &a.id == id) else { return String::new() };
    match what {
        Do::Tab(0) if x.starting => "Starting".into(),
        Do::Tab(0) if x.on => format!("Running on {}", x.port),
        Do::Tab(0) if x.crashed.is_some() => "Crashed".into(),
        Do::Tab(0) if x.critical + x.high > 0 => format!("{} vulnerable", count((x.critical + x.high) as usize, "package", "packages")),
        Do::Tab(0) => s.cats.get(x.cat).cloned().unwrap_or_default(),
        Do::Act(Action::Start) => format!("Port {}", x.port),
        Do::Update => count(patch::ready(s, x), "package", "packages"),
        Do::Tab(PACKAGES) if x.updates > 0 => count(x.updates as usize, "update", "updates"),
        Do::Tab(GIT) if x.changed > 0 => format!("{} changed", x.changed),
        _ => String::new(),
    }
}

fn step(s: &mut State, by: isize, tx: &mut Tx) {
    let n = s.finder.rows.len();
    if n > 0 {
        s.finder.sel = (s.finder.sel as isize + by).rem_euclid(n as isize) as usize;
        tx.scroll_into_view(format!("found-{}", s.finder.sel));
    }
}

pub(super) fn view(s: &State, p: &Pal) -> Option<El> {
    if !s.finder.open {
        return None;
    }
    let mut rows = col().px(6.0).py(6.0);
    for (n, e) in s.finder.rows.iter().enumerate() {
        rows = rows.child(row().key(format!("found-{n}")).h(34.0).px(12.0).gap(14.0).items_center().radius(6.0)
            .fill(if n == s.finder.sel { p.tint } else { p.surface }).hover_fill(if n == s.finder.sel { p.tint } else { p.muted.alpha(0.08) })
            .role("option").label(e.title.clone()).on_press(move |s: &mut State| run(s, n))
            .child(t(e.title.clone(), if n == s.finder.sel { STRONG } else { BODY }, p.text).grow(1.0).shrink().truncate())
            .child(t(note(s, e), SMALL, p.muted)));
    }
    if s.finder.rows.is_empty() {
        rows = rows.child(row().h(34.0).px(12.0).items_center().child(body("Nothing by that name. Try a project, or start, stop, scan or update.", p.muted)));
    }
    let input = text_input(&s.finder.query, inter(15.0, 400.0)).key("finder").label("Search or run").color(p.text)
        .placeholder("Go to a project, or type start, stop, scan or update", p.muted).single_line().autofocus()
        .active_descendant(format!("found-{}", s.finder.sel)).w(0.0).grow(1.0).shrink().on_edit(|s: &mut State| &mut s.finder.query);
    let panel = col().w(620.0).radius(10.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(10.0)
        .cursor(Cursor::Default).on_press(|_: &mut State| {})
        .child(row().h(48.0).px(18.0).gap(14.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line).child(input).child(t("Esc", SMALL, p.muted)))
        .child(col().key("found").max_h(420.0).scroll(ScrollSpec::default()).child(rows));
    Some(col().key("finder-over").absolute(0.0, 0.0).w_full().h_full().pt(110.0).items_center().fill(Color::srgba(0x00000080))
        .modal(false, close).cursor(Cursor::Default).on_press(close)
        .on_key_preview(|s: &mut State, e: &KeyEvent, tx: &mut Tx| {
            // Typed since the list was made: Enter must mean what is typed now.
            sync(s);
            match &e.key {
                Key::Escape => close(s),
                Key::Down => step(s, 1, tx),
                Key::Up => step(s, -1, tx),
                Key::Enter => run(s, s.finder.sel),
                _ if e.is_command('k') => close(s),
                _ => return false,
            }
            true
        })
        .child(panel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &mut State, query: &str) -> Vec<String> {
        show(s);
        s.finder.query = TextEdit::new(query);
        sync(s);
        s.finder.rows.iter().map(|e| e.title.clone()).collect()
    }

    fn state() -> State {
        let app = |id: &str, name: &str, on: bool| App {
            id: id.into(), name: name.into(), on, ours: on, port: 3000,
            project: Some(serde_json::from_value(serde_json::json!({ "id": id, "name": name, "path": "/x", "port": 3000, "category": "X" })).unwrap()),
            ..App::default()
        };
        State { source: Source::Live, apps: vec![app("tide", "Tidepool", false), app("start-page", "Start page", false), app("orchard-web", "Orchard", true)], ..State::default() }
    }

    #[test]
    fn words_in_any_order_find_the_action_and_the_best_match_comes_first() {
        let mut s = state();
        assert_eq!(typed(&mut s, "tide")[0], "Tidepool");
        assert_eq!(typed(&mut s, "start tide"), typed(&mut s, "TIDE  start"));
        assert_eq!(typed(&mut s, "start tide")[0], "Start Tidepool");
        assert_eq!(typed(&mut s, "stop")[0], "Stop Orchard");
        assert_eq!(typed(&mut s, "orchard-web")[0], "Orchard", "by its id");
        assert_eq!(typed(&mut s, "start orch"), ["Restart Orchard"], "a running one is not started");
        assert!(typed(&mut s, "zzz").is_empty());
        assert_eq!(typed(&mut s, "")[..3], ["Orchard", "Start page", "Tidepool"], "running first; no actions until asked for");
    }

    #[test]
    fn the_list_stands_still_and_what_no_longer_applies_is_not_done() {
        let mut s = state();
        assert_eq!(typed(&mut s, "stop orch")[0], "Stop Orchard");
        (s.apps[2].on, s.apps[2].ours) = (false, false);
        sync(&mut s);
        assert_eq!(s.finder.rows[0].title, "Stop Orchard");
        run(&mut s, 0);
        assert!(!s.finder.open && s.busy.is_empty());
        assert_eq!((s.page, s.sel), (DETAIL, 2));
    }
}
