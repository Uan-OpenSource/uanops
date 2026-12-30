//! Add project: where it is, which folder, then the details its package.json suggests, or a list when the folder holds
//! several. Without any projects this is the first screen, which also says what UanOps is and what it needs.
use super::*;
use super::live::count;
use super::patch::checkbox;
use crate::live::{add_from_distro, add_project, add_several, find_folder, get_ready};
use uanops_core::add::{Found, Many, Ready};
use uanops_core::registry::{HostId, Waiting};
use rune::{FileDialogOptions, TextEdit, Tx, text_input};
use std::collections::HashSet;

#[derive(Default)]
pub struct Form {
    pub host: HostId,
    pub path: TextEdit,
    /// Set once the folder has been read; the rest of the form follows from it.
    pub found: Option<Found>,
    /// Whether the person said that they trust a folder that starts programs, or installed the packages that are there.
    pub trust: bool,
    /// Set instead when the folder holds several, with the paths of those to add.
    pub many: Option<Many>,
    pub ticks: HashSet<String>,
    /// Projects of this distro that were not copied with its list, to agree to by id.
    pub waiting: Option<(String, Vec<Waiting>)>,
    /// What the chosen machine has to offer, once asked.
    pub ready: Option<Ready>,
    /// It is being asked now.
    pub looking: bool,
    pub asked: bool,
    /// What is under way.
    pub busy: Option<&'static str>,
    pub problem: Option<String>,
    pub name: TextEdit,
    pub category: TextEdit,
    pub port: TextEdit,
    pub dev: TextEdit,
    pub build: TextEdit,
    pub description: TextEdit,
}

impl Form {
    pub fn list(&mut self, m: Many, category: &str) {
        self.host = m.host.clone();
        self.path = TextEdit::new(&m.folder);
        self.category = TextEdit::new(category);
        // What UanOps can start is surely a project; the rest may be anything. One that starts programs is theirs to tick.
        self.ticks = m.found.iter().filter(|f| !f.dev.is_empty() && !f.asks()).map(|f| f.path.clone()).collect();
        (self.many, self.trust) = (Some(m), false);
    }
    /// One answer for all in the list that have packages already. Those that start programs still are to tick one by one.
    fn mine(&mut self) {
        self.trust = !self.trust;
        for f in self.many.iter().flat_map(|m| &m.found).filter(|f| f.packages && f.starts.is_empty()) {
            if self.trust && !f.dev.is_empty() { self.ticks.insert(f.path.clone()); } else { self.ticks.remove(&f.path); }
        }
    }
    /// The folder changed, so what was read from it no longer counts.
    fn forget(&mut self) {
        (self.found, self.many, self.problem, self.trust) = (None, None, None, false);
    }
    pub fn fill(&mut self, f: Found, category: &str) {
        self.host = f.host.clone();
        self.path = TextEdit::new(&f.path);
        self.name = TextEdit::new(&f.name);
        self.category = TextEdit::new(category);
        self.port = TextEdit::new(f.port.to_string());
        self.dev = TextEdit::new(&f.dev);
        self.build = TextEdit::new(&f.build);
        self.found = Some(f);
    }
}

pub(super) fn field(key: &'static str, label: &str, hint: &str, edit: &TextEdit, get: fn(&mut State) -> &mut TextEdit, go: fn(&mut State), p: &Pal) -> El {
    col().gap(6.0).child(t(label, SMALL, p.muted)).child(row().h(34.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
        .child(text_input(edit, BODY).key(key).label(label.to_string()).color(p.text).placeholder(hint.to_string(), p.muted).single_line()
            .w(0.0).grow(1.0).shrink().on_edit(get).on_submit(move |s: &mut State, _: &mut Tx| go(s))))
}

pub(super) fn choice(key: String, label: &str, on: bool, p: &Pal) -> El {
    lively(row().key(key).h(32.0).px(14.0).center().radius(6.0).fill(if on { p.tint } else { p.surface }).border(1.0, if on { p.text } else { edge(p) }))
        .focusable(true).role("radio").checked(on).label(label.to_string()).child(t(label, if on { STRONG } else { BODY }, p.text))
}

fn browse(s: &mut State, tx: &mut Tx) {
    let directory = match &s.add.host {
        HostId::Local => None,
        HostId::Wsl(d) => Some(format!(r"\\wsl.localhost\{d}\home").into()),
    };
    let options = FileDialogOptions { title: "Choose the project's folder".into(), directory, ..FileDialogOptions::new() };
    tx.open_folder(options, |s: &mut State, picked, _| match picked {
        Ok(Some(path)) => {
            s.add.path = TextEdit::new(path.to_string_lossy());
            find_folder(s);
        }
        Ok(None) => {}
        Err(e) => s.add.problem = Some(format!("The folder window did not open ({}). Type the path instead.", e.0)),
    });
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let f = &s.add;
    if let Some((distro, all)) = &f.waiting {
        return page(waiting(s, distro, all, p), s, p);
    }
    let first = s.apps.is_empty();
    let mut place = row().gap(8.0).child(choice("at-local".into(), "This computer", f.host == HostId::Local, p).on_press(|s: &mut State| at(s, HostId::Local)));
    for d in &s.distros {
        let host = HostId::Wsl(d.clone());
        place = place.child(choice(format!("at-{d}"), &format!("WSL: {d}"), f.host == host, p).on_press(move |s: &mut State| at(s, host.clone())));
    }
    let hint = if f.host == HostId::Local && cfg!(windows) { r"C:\Projects" } else { "~/Projects" };
    let mut form = col().w(640.0).gap(18.0);
    if first && f.many.is_none() {
        form = form.child(col().key("about").gap(6.0)
            .child(body("UanOps starts and stops your Node.js projects, shows which packages are outdated or vulnerable, and updates them one project at a time, running each project's own checks.", p.text).wrap())
            .child(body("Adding a project changes nothing in its folder.", p.muted)));
    }
    if !s.distros.is_empty() {
        form = form.child(col().key("where").gap(6.0).child(t("Where are they?", SMALL, p.muted)).child(place)
            .children(matches!(f.host, HostId::Wsl(_)).then(|| t("UanOps works there through a small helper program that it puts in your home folder.", SMALL, p.muted))));
    }
    if let Some(r) = &s.backup.restore {
        return page(form.child(super::backup::restoring(s, r, p)), s, p);
    }
    let mut folder = col().key("folder").gap(8.0).child(row().gap(8.0).items_end()
        .child(field("path", "A project, or the folder your projects are in", hint, &f.path, |s| { s.add.forget(); &mut s.add.path }, find_folder, p).w(0.0).grow(1.0).shrink())
        .child(secondary("browse", "Browse", p).h(34.0).on_press(browse)));
    let others: Vec<&String> = f.ready.iter().flat_map(|r| &r.folders).filter(|x| **x != f.path.text).take(3).collect();
    if !others.is_empty() && f.found.is_none() && f.many.is_none() {
        let mut row = row().gap(14.0).items_center().flex_wrap().child(t("Or look in", SMALL, p.muted));
        for (i, x) in others.into_iter().enumerate() {
            let x = x.clone();
            row = row.child(link(format!("usual-{i}"), &x, p).on_press(move |s: &mut State| {
                s.add.forget();
                s.add.path = TextEdit::new(&x);
                find_folder(s);
            }));
        }
        folder = folder.child(row);
    }
    form = form.child(folder);
    // Beside what was pressed, which can be far below the folder on a small screen.
    let problem = f.problem.as_ref().map(|e| row().key("problem").child(t(e.clone(), BODY, p.bad).wrap().w(0.0).grow(1.0).shrink()));
    let (above, below) = if f.found.is_some() { (None, problem) } else { (problem, None) };
    form = form.children(above);
    if let Some(m) = &f.many {
        return page(form, s, p).child(several(s, m, p));
    }
    let Some(found) = &f.found else {
        form = form.child(row().key("go").child(primary("find-projects", f.busy.unwrap_or("Find projects")).on_press(find_folder)));
        if let HostId::Wsl(d) = &f.host {
            let (d, busy) = (d.clone(), s.busy.contains_key(d));
            form = form.child(col().key("copy").pt(14.0).gap(10.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                .child(body(format!("If you already use UanOps inside {d}, you can copy its project list instead."), p.muted).wrap())
                .child(secondary("copy-list", if busy { "Copying" } else { "Copy project list" }, p).on_press(move |s: &mut State| add_from_distro(s, d.clone(), Vec::new()))));
        }
        form = form.child(col().key("bring-back").pt(14.0).gap(10.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(body("Do you have a backup that UanOps made of a project?", p.muted))
            .child(secondary("restore", "Restore a backup", p).on_press(|s: &mut State| (s.backup.restore, s.add.problem) = (Some(Default::default()), None)))
            .children(super::archive::number(s).map(|n| link("show-archived".into(), &format!("Show archived projects ({n})"), p).on_press(super::archive::show))));
        return page(form, s, p);
    };
    let note = match found.has_package {
        false => "This folder has no package.json, so there was nothing to fill in the details from.",
        _ => "",
    };
    if !note.is_empty() {
        form = form.child(body(note, p.muted).wrap());
    }
    let mut cats = row().gap(6.0).flex_wrap();
    for (i, c) in s.cats.iter().enumerate() {
        let name = c.clone();
        cats = cats.child(choice(format!("cat-{i}"), c, f.category.text == *c, p).h(26.0).px(11.0).on_press(move |s: &mut State| s.add.category = TextEdit::new(&name)));
    }
    let half = |e: El| e.w(0.0).grow(1.0).shrink();
    if !found.starts.is_empty() {
        let on = f.trust;
        form = form.child(col().key("trust").gap(8.0).px(14.0).py(12.0).radius(6.0).border(1.0, p.warn)
            .child(t("This folder starts programs of its own", STRONG, p.warn))
            .child(body("Its Git settings name programs that run as soon as UanOps looks at it. That is normal if you set them up yourself. Do not add it if the folder came from someone else and you do not know them.", p.text).wrap())
            .children(found.starts.iter().take(5).map(|x| t(x.clone(), inter(12.5, 400.0), p.muted).wrap()))
            .children(found.packages.then(|| body(PACKAGES, p.text).wrap()))
            .child(row().gap(10.0).items_center().child(checkbox("trust-folder".into(), "I trust this folder".into(), on.then_some(8.0), p).on_press(|s: &mut State| s.add.trust = !s.add.trust)).child(body("I trust this folder", p.text))));
    }
    if !found.lacks.is_empty() {
        form = form.child(col().key("lacks").gap(6.0).px(14.0).py(12.0).radius(6.0).border(1.0, p.warn).child(t("It will not run properly yet", STRONG, p.warn))
            .children(found.lacks.iter().map(|x| body(x.clone(), p.text).wrap())).child(body("You can add it now and install that later.", p.muted).wrap()));
    }
    if found.packages && found.starts.is_empty() {
        form = form.child(packages("This folder already has its packages", PACKAGES, f.trust, p));
    }
    form = form
        .child(row().gap(12.0).child(half(field("name", "Name", "", &f.name, |s| &mut s.add.name, add_project, p)))
            .child(field("port", "Port", "3000", &f.port, |s| &mut s.add.port, add_project, p).w(120.0)))
        .child(col().gap(8.0).child(field("category", "Category, or type a new one", "", &f.category, |s| &mut s.add.category, add_project, p)).child(cats))
        .child(row().gap(12.0).child(half(field("dev", "Start command", "None", &f.dev, |s| &mut s.add.dev, add_project, p)))
            .child(half(field("build", "Build command", "None", &f.build, |s| &mut s.add.build, add_project, p))))
        .child(row().gap(12.0).items_center().child(primary("save", f.busy.unwrap_or("Add project")).on_press(add_project)).children(below.map(|b| b.w(0.0).grow(1.0).shrink())))
        .child(t(TRUST, SMALL, p.muted).wrap());
    page(form, s, p)
}

/// Said wherever something can be added.
const TRUST: &str = "Scans and checks run tools that are in the folder. Only add projects you trust.";

const PACKAGES: &str = "UanOps runs tools from its node_modules, for instance to check the code. That is normal for a project you work on. If the folder came from someone else, such as in a zip file, delete its node_modules folder first and look again.";

/// Asks whose packages those are. It is the usual case, so it is no warning.
fn packages(title: &str, about: &str, on: bool, p: &Pal) -> El {
    const YES: &str = "I installed these packages myself";
    col().key("packages").gap(8.0).px(14.0).py(12.0).radius(6.0).border(1.0, edge(p))
        .child(t(title.to_string(), STRONG, p.text)).child(body(about.to_string(), p.muted).wrap())
        .child(row().gap(10.0).items_center().child(checkbox("trust-packages".into(), YES.into(), on.then_some(8.0), p).on_press(|s: &mut State| s.add.mine())).child(body(YES, p.text)))
}

/// What the list of a distro had, but nobody has agreed to yet.
fn waiting(s: &State, distro: &str, all: &[Waiting], p: &Pal) -> El {
    let (n, on) = (all.len(), s.add.ticks.len());
    let mut out = col().key("waiting").w(640.0).gap(14.0)
        .child(t(if n == 1 { "1 project is not added yet".to_string() } else { format!("{n} projects are not added yet") }, STRONG, p.text))
        .child(body(format!("UanOps looks at the Git settings of each project before it adds it. The others in the list of {distro} are added."), p.muted).wrap());
    for w in all {
        let mut one = col().key(format!("wait-{}", w.id)).gap(8.0).px(14.0).py(12.0).radius(6.0).border(1.0, p.warn)
            .child(t(w.name.clone(), STRONG, p.text)).child(t(w.path.clone(), SMALL, p.muted).wrap());
        if let Some(e) = &w.problem {
            one = one.child(body(format!("Its Git settings could not be checked: {e}"), p.warn).wrap()).child(body("Copy the list again when that is solved.", p.muted));
        } else {
            let (id, ticked) = (w.id.clone(), s.add.ticks.contains(&w.id));
            one = one.child(body("Its Git settings name programs that run as soon as UanOps looks at it. That is normal if you set them up yourself.", p.text).wrap())
                .children(w.starts.iter().map(|x| t(x.clone(), inter(12.5, 400.0), p.muted).wrap()))
                .child(row().gap(10.0).items_center().child(checkbox(format!("trust-{}", w.id), format!("I trust the folder of {}", w.name), ticked.then_some(8.0), p)
                    .on_press(move |s: &mut State| if !s.add.ticks.remove(&id) { s.add.ticks.insert(id.clone()); })).child(body("I trust this folder", p.text)));
        }
        out = out.child(one);
    }
    let mut end = row().gap(12.0);
    if all.iter().any(|w| w.problem.is_none()) {
        let label = match (s.busy.contains_key(distro), on) { (true, _) => "Adding".into(), (_, 0) => "Add projects".into(), _ => format!("Add {}", count(on, "project", "projects")) };
        end = end.child(primary("add-waiting", &label).on_press(|s: &mut State| {
            let Some((distro, all)) = s.add.waiting.clone() else { return };
            let trusted: Vec<Waiting> = all.into_iter().filter(|w| s.add.ticks.contains(&w.id)).collect();
            if trusted.is_empty() {
                s.notice = Some("Tick the folders you trust first.".into());
            } else {
                add_from_distro(s, distro, trusted);
            }
        }));
    }
    out.child(end.child(secondary("leave-waiting", "Leave them out", p).on_press(|s: &mut State| {
        (s.add.waiting, s.notice) = (None, None);
        if !s.apps.is_empty() { s.page = 1; }
    })))
}

fn at(s: &mut State, host: HostId) {
    if s.add.busy.is_none() && s.backup.restore.as_ref().is_none_or(|r| r.busy.is_none() && r.asks.is_none()) {
        s.add = Form { host, ..Form::default() };
        if let Some(r) = &mut s.backup.restore {
            (r.about, r.problem) = (None, None);
        }
        get_ready(s, false);
    }
}

/// The projects in the folder, to choose from.
fn several(s: &State, m: &Many, p: &Pal) -> El {
    const W: [f32; 3] = [210.0, 60.0, 50.0];
    let f = &s.add;
    let (n, on) = (m.found.len(), f.ticks.len());
    let mut note = Vec::new();
    if m.here > 0 {
        note.push(format!("{} already here", m.here));
    }
    if m.more {
        note.push("There may be more: this folder is too large to search completely".into());
    }
    if n == 0 {
        return body(if m.here > 0 { "Every project in this folder is already here." } else { "None of the projects in this folder can be read." }, p.muted);
    }
    let mut list = panel(&count(n, "project found", "projects found"), &note.join(". "), p);
    let mark = match on { 0 => None, x if x == n => Some(8.0), _ => Some(2.0) };
    list = list.child(line(p).h(28.0).child(checkbox("every-project".into(), "Select all projects".into(), mark, p).on_press(|s: &mut State| {
        let all: HashSet<String> = s.add.many.iter().flat_map(|m| &m.found).filter(|f| f.starts.is_empty() && (s.add.trust || !f.packages)).map(|f| f.path.clone()).collect();
        // One that starts programs is ticked by itself or not at all.
        s.add.ticks = if all.is_subset(&s.add.ticks) { HashSet::new() } else { &s.add.ticks | &all };
    })).child(t("Name", SMALL, p.muted).w(W[0])).child(t("Folder", SMALL, p.muted).grow(1.0)).child(t("Uses", SMALL, p.muted).w(W[1])).child(right(W[2], t("Port", SMALL, p.muted))));
    let mut rows = col();
    for (i, x) in m.found.iter().enumerate() {
        let (path, ticked) = (x.path.clone(), f.ticks.contains(&x.path));
        let inside = x.path.strip_prefix(&m.folder).unwrap_or(&x.path).trim_start_matches(['/', '\\']);
        rows = rows.child(line(p).key(format!("project-{i}")).hover(p.muted.alpha(0.14)).focusable(true).role("checkbox").checked(ticked).label(format!("Add {}", x.name))
            .on_press(move |s: &mut State| if !s.add.ticks.remove(&path) { s.add.ticks.insert(path.clone()); })
            .child(checkbox(format!("project-tick-{i}"), String::new(), ticked.then_some(8.0), p).focusable(false))
            .child(t(x.name.clone(), inter(13.5, 500.0), p.text).w(W[0]).truncate())
            .child(row().w(0.0).grow(1.0).shrink().gap(12.0).child(body(inside, p.muted).truncate())
                .children(x.dev.is_empty().then(|| body("No start command", p.warn)))
                .children((x.packages && x.starts.is_empty() && !f.trust).then(|| body("Already has packages", p.muted)))
                .children(x.starts.first().map(|one| body(format!("Starts programs of its own: {one}"), p.warn).truncate())))
            .child(body(x.manager.clone(), p.muted).w(W[1])).child(right(W[2], body(x.port.to_string(), p.text))));
    }
    let mut end = col().gap(10.0);
    if !m.broken.is_empty() {
        end = end.child(body(format!("Left out, because package.json cannot be read: {}", m.broken.join(", ")), p.warn).wrap());
    }
    if !m.lacking.is_empty() {
        end = end.child(body(format!("Not installed yet, and needed by some of these: {}", m.lacking.join(", ")), p.warn).wrap());
    }
    let label = f.busy.map_or_else(|| if on == 0 { "Add projects".into() } else { format!("Add {}", count(on, "project", "projects")) }, String::from);
    end = end.child(row().gap(12.0).items_end()
        .child(field("category", "Category", "", &f.category, |s| &mut s.add.category, add_several, p).w(220.0))
        .child(primary("save-all", &label).h(34.0).on_press(add_several)))
        .child(t("UanOps then looks up their packages in the npm registry, to find updates and vulnerabilities.", SMALL, p.muted).wrap())
        .child(t(TRUST, SMALL, p.muted).wrap());
    let theirs = m.found.iter().filter(|f| f.packages && f.starts.is_empty()).count();
    col().key("several").grow(1.0).min_h(0.0).gap(14.0)
        .children((theirs > 0).then(|| packages(&format!("{} already", if theirs == 1 { "1 project has its packages".into() } else { format!("{theirs} projects have their packages") }),
            "UanOps runs tools from their node_modules, for instance to check the code. That is normal for projects you work on. Tick this to select them, then untick any folder that came from someone else, such as in a zip file.", f.trust, p)))
        .child(list.shrink().min_h(0.0).child(col().shrink().min_h(0.0).scroll(ScrollSpec::default()).child(rows)))
        .child(end)
}

/// What UanOps needs from the system. Beside the form on the first screen, and later only when something is missing.
fn needs(s: &State, p: &Pal) -> Option<El> {
    let ready = s.add.ready.as_ref();
    let missing = ready.is_some_and(|r| r.programs.iter().any(|x| x.version.is_none()));
    // The projects that were found need the room.
    if !missing && (!s.apps.is_empty() || s.add.many.is_some()) {
        return None;
    }
    // Always there, so that it is found, and in one place. Whoever installs something does not have to open UanOps again.
    let again = if s.add.looking { spinner(p) } else { secondary("check-needs", "Check again", p).h(26.0).on_press(|s: &mut State| get_ready(s, true)) };
    let mut out = panel_with(&super::needs::place(&s.add.host), "", Some(again), p).key("needs").w(330.0);
    let Some(ready) = ready else {
        return Some(out.child(line(p).key("looking").child(body(if s.add.problem.is_some() { "Unknown" } else { "Looking for Node.js and Git" }, p.muted))));
    };
    for x in &ready.programs {
        out = out.child(super::needs::program(x, 0, p));
    }
    Some(if missing { out.child(col().px(14.0).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body("After installing something, press Check again. UanOps can stay open.", p.text).wrap())) } else { out })
}

fn page(form: El, s: &State, p: &Pal) -> El {
    let mut head = header(if s.apps.is_empty() { "Add your projects" } else { "Add project" }, "", p);
    if !s.apps.is_empty() {
        head = head.child(secondary("cancel", "Cancel", p).on_press(|s: &mut State| s.page = 1));
    }
    let mut out = col().px(20.0).py(18.0).gap(20.0).h_full().child(head);
    if let Some(n) = &s.notice {
        out = out.child(row().key("notice").child(t(n.clone(), BODY, p.bad).wrap().w(0.0).grow(1.0).shrink()));
    }
    out = out.children(super::copies::offer(s, p));
    let form = row().key("form").gap(40.0).items_start().child(form.shrink().min_w(0.0)).children(needs(s, p));
    // With several projects their list scrolls, and what is above and below it stays in view.
    if s.add.many.is_some() { out.child(form) } else { out.child(col().key("scroll").grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(form)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without it everything compiles and Browse only says that it did not open. The click tests answer in its place, so they do not notice.
    #[test]
    fn rune_is_built_with_the_folder_window() {
        let rune = include_str!("../../Cargo.toml").lines().find(|l| l.starts_with("rune = ")).unwrap();
        assert!(rune.contains("\"native-file-dialog\""), "{rune}");
    }

    #[test]
    fn packages_from_who_knows_where_are_asked_about() {
        let found = |n: &str, packages, starts: &[&str]| Found { host: HostId::Local, path: n.into(), name: n.into(), description: String::new(), port: 1, dev: "x".into(), build: String::new(),
            manager: "npm".into(), has_package: true, starts: starts.iter().map(|s| s.to_string()).collect(), packages, lacks: vec![] };
        let mut f = Form::default();
        f.list(Many { host: HostId::Local, folder: "/".into(), found: vec![found("bare", false, &[]), found("full", true, &[]), found("odd", true, &["a = b"])], here: 0, broken: vec![], more: false, lacking: vec![] }, "");
        let ticks = |f: &Form| { let mut t: Vec<String> = f.ticks.iter().cloned().collect(); t.sort(); t };
        assert_eq!(ticks(&f), ["bare"]);
        f.mine();
        assert_eq!(ticks(&f), ["bare", "full"], "never one that starts programs");
        f.mine();
        assert_eq!(ticks(&f), ["bare"]);
    }
}
