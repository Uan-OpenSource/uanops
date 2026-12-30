//! One real project: overview, output, git, packages and settings.
use uanops_core::settings::Companion;
use super::add::field;
use super::live::{about, actions, ago, count, notice, output, packages, refresh, settings, title};
use super::*;
use crate::launch::With;
use super::live::open;
use super::patch::checkbox;
use crate::live::{Finish, act, commit, create_branch, finish, launch, remove, save_details, save_health, scan_one, task};
use uanops_core::control::Action;
use uanops_core::project::{Details, Repo, Task};
use rune::Tx;

pub const OUTPUT: usize = 1;
pub const GIT: usize = 2;
pub const PACKAGES: usize = 3;
pub const SETTINGS: usize = 4;
pub const DEPLOYS: usize = 5;
pub const SAFETY: usize = 6;
pub const LINT: usize = 7;
/// As they are shown, by number.
pub const TABS: [(usize, &str); 8] = [(0, "Overview"), (OUTPUT, "Logs"), (GIT, "Git"), (PACKAGES, "Packages"), (SAFETY, "Security"), (LINT, "Lint"), (DEPLOYS, "Deploys"), (SETTINGS, "Settings")];

/// What the Logs tab shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Log { Server, Activity, Changes, Update }
/// The chosen one. Until one is chosen, an update that is being made comes first.
pub fn log_shown(s: &State, id: &str) -> Log {
    s.open.log.unwrap_or(if s.patching.now.contains_key(id) { Log::Update } else { Log::Server })
}

/// What is typed on the page, and what was read for it. Emptied when another project is opened.
#[derive(Default)]
pub struct Page {
    pub id: String,
    pub details: Option<Result<Details, String>>,
    /// Hides its secrets in what is copied. None until its `.env` files were read, or when they cannot be.
    pub veil: Option<uanops_core::veil::Veil>,
    pub find: TextEdit,
    pub log: Option<Log>,
    pub message: TextEdit,
    /// Files that someone ticked, or cleared the tick of. The others are as [`goes`] has them.
    pub ticks: std::collections::BTreeMap<String, bool>,
    /// Instead of the default message of an update, and whether to leave out the list below it.
    pub wording: TextEdit,
    pub plain: bool,
    /// Whether an answer about an install script goes for all projects.
    pub everywhere: bool,
    pub branch: TextEdit,
    pub health: TextEdit,
    /// The name and the command of a check of one's own.
    pub check: TextEdit,
    pub command: TextEdit,
    pub form: super::add::Form,
    /// Settings of Biome in other projects once looked for, the one chosen, and the rule that is open.
    pub styles: Option<Vec<uanops_core::lint::Style>>,
    pub style: usize,
    /// What its linter finds. None inside when UanOps cannot read what it says.
    pub lint: Option<Result<Option<uanops_core::lint::Linted>, String>>,
    pub rule: Option<String>,
    /// What a tool recorded about it, once it is asked for, and whether to show more than the changes.
    pub record: Option<Result<Vec<uanops_core::record::Entry>, String>>,
    pub recorded: bool,
    pub everything: bool,
    /// The button waiting for a second press.
    pub sure: Option<String>,
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let (i, x) = (s.sel, &s.apps[s.sel]);
    let mut tabs = row().flex_wrap().gap(4.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line);
    // The tab stays when another project is opened, which may not have it.
    let deployed = deploys::linked(s, &x.id).is_some();
    let linted = lint::has(s, x);
    let known = s.open.details.is_some() && s.patching.checks.as_ref().is_some_and(|c| c.0 == x.id);
    let open = if s.tab == DEPLOYS && !deployed || s.tab == LINT && !linted && known { 0 } else { s.tab };
    for (n, name) in TABS.into_iter().filter(|(n, _)| match *n { DEPLOYS => deployed, LINT => linted || open == LINT, _ => true }) {
        let on = open == n;
        let badge = match n { OUTPUT => browser::errors(s, x) as u32, GIT => x.changed, PACKAGES => x.updates, SAFETY => x.fix(), LINT => lint::errors(s, x) as u32, _ => 0 };
        tabs = tabs.child(tip(lively(row().key(format!("tab-{n}")).h(36.0).px(8.0).items_center().gap(6.0))
            .border_sides([0.0, 0.0, if on { 2.0 } else { 0.0 }, 0.0], if s.light { p.text } else { lime() })
            .focusable(true).role("tab").label(name).on_press(move |s: &mut State| {
                (s.tab, s.open.sure) = (n, None);
                if n == LINT {
                    crate::live::find_lint(s);
                }
            })
            .child(t(name, inter(13.5, if on { 600.0 } else { 500.0 }), if on { p.text } else { p.muted }))
            .children((badge > 0).then(|| t(badge.to_string(), SMALL, p.muted))), &format!("tab-{n}")));
    }
    let details = s.open.details.as_ref().filter(|_| s.open.id == x.id);
    let content = match (open, details) {
        (OUTPUT, _) => log(s, x, p),
        (PACKAGES, _) => packages(s, x, p),
        (SAFETY, _) => safety::view(s, x, p),
        (LINT, _) => lint::view(s, x, p),
        (SETTINGS, _) => setup(s, i, p),
        (_, None) => row().gap(10.0).items_center().child(spinner(p)).child(body("Reading the project", p.muted)),
        (_, Some(Err(e))) => col().child(t(e.clone(), BODY, p.bad).wrap()),
        (DEPLOYS, Some(Ok(_))) => deploys::view(s, i, p),
        (GIT, Some(Ok(d))) => match &d.git {
            Some(g) => git(s, x, g, p),
            None => col().child(body("This folder is not a git repository, or git is not installed where it lives.", p.muted)),
        },
        (_, Some(Ok(d))) => overview(s, i, d, p),
    };
    let idle = !x.on && !x.checking && x.problem.is_none() && !s.busy.contains_key(&x.id);
    // All of them, always, at the same place on every tab: someone who reaches for one must not hit another.
    let buttons = actions(s, i, p)
        .child(steady("production", "Build and start", 128.0, idle && x.scripts.iter().any(|(n, _)| n == "build"), p, move |s: &mut State| act(s, i, Action::StartProduction)))
        .children(safety::runs(s, vec![i], p).into_iter().map(|e| e.px(0.0).w(182.0).min_w(182.0)))
        .child(steady("scan-one", "Full scan", 86.0, s.scanning.is_none(), p, move |s: &mut State| scan_one(s, i)));
    // Below the name where both do not fit beside each other, and on as many lines as it takes. Their widths never change, so
    // neither do the lines.
    let (beside, below) = if table::room(0.0) > 1030.0 { (Some(buttons), None) } else { (None, Some(buttons.flex_wrap())) };
    let tool = |key: &str, name: &str, with: With| link(key.into(), name, p).on_press(move |s: &mut State| launch(s, i, with));
    col().px(20.0).py(18.0).gap(12.0)
        .child(row().items_start().gap(8.0).child(title(s, x, None, p).w(0.0).min_w(200.0).grow(1.0))
            .children(beside).child(refresh(s, p)))
        .children(below)
        .children(s.notice.iter().map(|_| notice(s, p)))
        .child(row().flex_wrap().gap(8.0).items_center().child(row().w(0.0).min_w(200.0).grow(1.0).shrink().gap(4.0).items_center().child(body(x.path.clone(), p.muted).shrink().truncate()).child(copy("cp-path", s, "", "Copy the folder", p, |s| s.apps[s.sel].path.clone())))
            .child(if x.on { tool("in-browser", "Browser", With::Browser) } else { gray(small("in-browser".into(), "Browser", p.muted.alpha(0.55), p)).border(1.0, edge(p).alpha(0.22)) })
            .child(tool("in-editor", "Editor", With::Editor)).child(tool("in-terminal", "Terminal", With::Terminal)).child(tool("in-files", "Files", With::Files))
            .children(Companion::ALL.into_iter().filter(|x| s.settings.has(*x)).map(|x| tool(&format!("in-{}", x.id()), x.name(), With::Companion(x)))))
        .child(tabs).child(content.key(format!("content-{}-{}", open, details.is_some())).grow(1.0).min_h(0.0))
}

/// Asks once more before something that cannot be undone.
pub(super) fn sure(s: &State, key: String, label: &str, again: &str, p: &Pal, go: impl Fn(&mut State) + 'static) -> El {
    let armed = s.open.sure.as_ref() == Some(&key);
    let (text, color) = if armed { (again, p.bad) } else { (label, p.text) };
    small(key.clone(), text, color, p).on_press(move |s: &mut State| {
        if s.open.sure.as_ref() == Some(&key) {
            s.open.sure = None;
            go(s);
        } else {
            s.open.sure = Some(key.clone());
        }
    })
}

/// Two columns that scroll by themselves, or one below the other where there is no room for both.
fn parts(left: El, side: El) -> El {
    if table::room(0.0) < 700.0 {
        return scroll(col().gap(12.0).child(left).child(side)).h_full();
    }
    row().gap(12.0).child(scroll(left).h_full().w(0.0).grow(1.0).shrink()).child(scroll(side).h_full().w(340.0))
}
pub(super) fn scroll(e: El) -> El {
    col().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(e)
}

fn commits(s: &State, g: &Repo, most: usize, p: &Pal) -> El {
    let mut out = panel(if most > 5 { "Commits" } else { "Recent commits" }, &g.branch, p);
    if g.commits.is_empty() {
        out = out.child(line(p).child(body("None yet.", p.muted)));
    }
    // Beside another panel in a narrow window, what was done matters more than by whom.
    let who = table::room(352.0) > 450.0;
    for c in g.commits.iter().take(most) {
        let hash = c.hash.clone();
        out = out.child(line(p).child(body(c.hash.clone(), p.muted).w(70.0)).child(body(c.title.clone(), p.text).grow(1.0).shrink().truncate())
            .children(who.then(|| body(c.author.clone(), p.muted).w(110.0).truncate())).child(right(90.0, body(ago(c.at * 1000), p.muted)))
            .children((most > 5).then(|| copy(&format!("cp-commit-{}", c.hash), s, "", "Copy the commit's number", p, move |_| hash.clone()))));
    }
    out
}

fn overview(s: &State, i: usize, d: &Details, p: &Pal) -> El {
    let x = &s.apps[i];
    let mut todo = panel("Needs attention", "", p);
    let mut any = false;
    let mut job = |out: El, tab: usize, label: &str, color: Color, what: String| {
        any = true;
        out.child(line(p).key(format!("job-{label}")).hover(p.muted.alpha(0.14)).focusable(true).role("button").label(what.clone()).on_press(open(i, tab))
            .child(row().w(100.0).child(chip(label.into(), color))).child(body(what, p.text).grow(1.0).shrink().truncate()))
    };
    if let Some(c) = &x.crashed { todo = job(todo, OUTPUT, "Crashed", p.bad, c.short()); }
    if x.crashed.is_some() {
        todo = todo.child(row().px(14.0).pb(8.0).gap(12.0).items_center().child(body("Start it again, or stop being told.", p.muted).grow(1.0).shrink().truncate()).child(link("dismiss-crash".into(), "Dismiss", p).on_press(move |s: &mut State| crate::live::dismiss_crash(s, i))));
    }
    if let Some(h) = d.health.as_ref().filter(|h| !h.ok) { todo = job(todo, OUTPUT, "Unhealthy", p.bad, format!("Health check: {}", h.says)); }
    if x.fix() > 0 {
        let names = if x.risky.is_empty() { String::new() } else { format!(": {}", x.risky.join(", ")) };
        todo = job(todo, PACKAGES, if x.critical > 0 { "Critical" } else { "To fix" }, x.risk_color(p), format!("{}{names}", count(x.fix() as usize, "vulnerable package", "vulnerable packages")));
    }
    if let Some(e) = browser::first(s, x) { todo = job(todo, OUTPUT, "Browser", p.warn, match browser::errors(s, x) { 1 => e, n => format!("{n} errors: {e}") }); }
    let errors = lint::errors(s, x);
    if errors > 0 { todo = job(todo, LINT, "Lint", p.warn, format!("{} in the code", count(errors, "error", "errors"))); }
    if x.changed > 0 { todo = job(todo, GIT, "Uncommitted", p.warn, format!("{} on {}", count(x.changed as usize, "changed file", "changed files"), x.branch)); }
    if x.behind > 0 { todo = job(todo, GIT, "Behind", p.muted, count(x.behind as usize, "commit to pull", "commits to pull")); }
    if x.ahead > 0 { todo = job(todo, GIT, "Not pushed", p.muted, count(x.ahead as usize, "commit to push", "commits to push")); }
    if x.updates > x.fix() { todo = job(todo, PACKAGES, "Routine", p.muted, count((x.updates - x.fix()) as usize, "other update", "other updates")); }
    if !any {
        todo = todo.child(line(p).child(body("Nothing to do.", p.muted)));
    }

    let or = |v: &str| if v.is_empty() { "Unknown".to_string() } else { v.to_string() };
    let mut info = vec![("Version", or(&d.version), p.text), ("Node", or(&d.node), p.text), ("Package manager", or(&d.manager), p.text)];
    if x.ours {
        info.extend([("Process", x.pid.to_string(), p.text), ("CPU", d.cpu.map_or("Unknown".into(), |c| format!("{c:.0}%")), p.text)]);
    }
    if let Some(h) = &d.health {
        info.push(("Health", h.says.clone(), if h.ok { p.good } else { p.bad }));
    }
    let mut scripts = panel("Scripts", "package.json", p);
    if d.scripts.is_empty() {
        scripts = scripts.child(line(p).child(body("None.", p.muted)));
    }
    for (name, cmd) in &d.scripts {
        scripts = scripts.child(line(p).child(t(name.clone(), inter(13.5, 500.0), p.text).w(110.0).truncate()).child(body(cmd.clone(), p.muted).grow(1.0).shrink().truncate()));
    }
    let busy = x.on || s.busy.contains_key(&x.id);
    let size = |kb: u64| if kb >= 1 << 20 { format!("{:.1} GB", kb as f64 / 1048576.0) } else { format!("{} MB", kb.div_ceil(1024)) };
    let mut upkeep = panel("Upkeep", if busy { "Stop it to clean up" } else { "" }, p);
    let mut row_for = |name: String, act: Option<El>| upkeep = std::mem::replace(&mut upkeep, el()).child(line(p).child(body(name, p.text).grow(1.0)).children(act));
    match d.cache_kb {
        Some(kb) => row_for(format!("Next.js build cache, {}", size(kb)), (!busy).then(|| link("clear-cache".into(), "Clear", p).on_press(move |s: &mut State| task(s, i, Task::ClearCache)))),
        None => row_for("No Next.js build cache".into(), None),
    }
    if d.dev_lock {
        row_for("Next.js dev lock file".into(), (!busy).then(|| link("dev-lock".into(), "Delete", p).on_press(move |s: &mut State| task(s, i, Task::DeleteDevLock))));
    }
    let words = (!d.description.is_empty()).then(|| col().px(14.0).pb(8.0).child(body(d.description.clone(), p.muted).w(310.0).wrap()));
    let left = col().gap(12.0).children(backup::view(s, i, p)).child(todo).child(output(s, x, &x.id, "", p).h(260.0)).children(d.git.as_ref().map(|g| commits(s, g, 5, p)));
    let side = col().gap(12.0).children(deploys::unlinked(s, i, p)).children(backup::side(s, i, p)).child(panel("About", "", p).children(words).child(col().px(14.0).pb(8.0).child(facts(p, info)).child(about(s, x, p)))).child(scripts).child(upkeep);
    parts(left, side)
}

fn log(s: &State, x: &App, p: &Pal) -> El {
    let (shown, find) = (log_shown(s, &x.id), &s.open.find.text);
    let events = logs::of(s, &x.id, find);
    let mut kinds = row().gap(6.0);
    for (k, key, label, n) in [(Log::Server, "log-server", "Server output", None), (Log::Activity, "log-activity", "Activity", Some(events.len())), (Log::Changes, "log-changes", "Changes", s.open.record.as_ref().and_then(|r| r.as_ref().ok()).map(|r| r.iter().filter(|e| e.change).count())), (Log::Update, "log-update", "Last update", None)] {
        kinds = kinds.child(tip(choice(key.into(), label, n, shown == k, p).on_press(move |s: &mut State| s.open.log = Some(k)), key));
    }
    let bar = row().flex_wrap().gap(12.0).items_center().child(kinds.grow(1.0)).child(search("find-output", "Find in logs", "Find", &s.open.find, |s| &mut s.open.find, p));
    let of_update = uanops_core::patch::log_id(&x.id);
    col().gap(12.0).child(bar).children((shown == Log::Server).then(|| browser::panel(s, x, p)).flatten()).child(match shown {
        Log::Server => output(s, x, &x.id, find, p),
        Log::Update => output(s, x, &of_update, find, p),
        Log::Activity => logs::activity(s, &events, 0, false, p),
        Log::Changes => safety::record(s, None, find, p),
    }.grow(1.0))
}

/// Whether this file belongs to the update that waits for its own commit.
fn of_update(s: &State, x: &App, g: &Repo, path: &str) -> bool {
    s.patching.waiting(&x.id).is_some_and(|d| g.inside(&x.path, path).is_some_and(|f| d.owns(f)))
}
fn goes(s: &State, x: &App, g: &Repo, path: &str) -> bool {
    s.open.ticks.get(path).copied().unwrap_or_else(|| !of_update(s, x, g, path))
}
/// The files that are ticked.
pub fn ticked(s: &State, x: &App, g: &Repo) -> Vec<uanops_core::project::Change> {
    g.files.iter().filter(|f| goes(s, x, g, &f.path)).cloned().collect()
}
/// Why some files are not ticked, and the way to give them their own commit.
fn apart(s: &State, x: &App, n: usize, free: bool, p: &Pal) -> Option<El> {
    let (d, i) = (s.patching.waiting(&x.id).filter(|_| n > 0)?, s.sel);
    let what = if d.linted.is_some() { "The Biome setup" } else { "The update" };
    Some(col().key("apart").px(14.0).py(10.0).gap(8.0).fill(p.page).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body(format!("{what} gets a commit of its own, so its {} not ticked.", if n == 1 { "file is".into() } else { format!("{n} files are") }), p.text).wrap())
        .child(row().gap(8.0).items_center()
            .children((free && d.doubt().is_none()).then(|| secondary("apart-commit", "Commit it first", p).on_press(move |s: &mut State| finish(s, i, Finish::Commit))))
            .child(link("apart-show".into(), "Show it", p).on_press(open(i, PACKAGES)))))
}

fn git(s: &State, x: &App, g: &Repo, p: &Pal) -> El {
    const FILES: usize = 200;
    let i = s.sel;
    let free = !s.busy.contains_key(&x.id);
    let does = |key: String, label: &str, what: Task| free.then(|| link(key, label, p).on_press(move |s: &mut State| task(s, i, what.clone())));
    let mut files = panel("Changes", &if g.files.is_empty() { String::new() } else { count(g.files.len(), "file", "files") }, p);
    if g.files.is_empty() {
        files = files.child(line(p).child(body("Everything is committed.", p.muted)));
    } else {
        // Those of an update come first, below the line that is about them.
        let (theirs, own): (Vec<_>, Vec<_>) = g.files.iter().partition(|f| of_update(s, x, g, &f.path));
        let on = own.iter().filter(|f| goes(s, x, g, &f.path)).count();
        let mark = match on { 0 => None, n if n == own.len() => Some(8.0), _ => Some(2.0) };
        let every = |s: &mut State| {
            let Some(Ok(Details { git: Some(g), .. })) = &s.open.details else { return };
            let x = &s.apps[s.sel];
            let own: Vec<String> = g.files.iter().filter(|f| !of_update(s, x, g, &f.path)).map(|f| f.path.clone()).collect();
            let all = own.iter().all(|f| goes(s, x, g, f));
            s.open.ticks.extend(own.into_iter().map(|f| (f, !all)));
        };
        files = files.children(apart(s, x, theirs.len(), free, p));
        let mut list = col();
        for (n, f) in theirs.iter().chain(&own).take(FILES).enumerate() {
            if n == theirs.len() && own.len() > 1 {
                list = list.child(line(p).key("every-file-row").h(28.0).hover(p.muted.alpha(0.14)).on_press(every).child(checkbox("every-file".into(), "Every file".into(), mark, p).on_press(every)).child(body(if theirs.is_empty() { "All files" } else { "All other files" }, p.muted)));
            }
            let on = goes(s, x, g, &f.path);
            let path = f.path.clone();
            let flip = move |s: &mut State| { s.open.ticks.insert(path.clone(), !on); };
            list = list.child(line(p).key(format!("file-row-{n}")).hover(p.muted.alpha(0.14)).on_press(flip.clone())
                .child(checkbox(format!("file-tick-{n}"), format!("Commit {}", f.path), on.then_some(8.0), p).on_press(flip)).child(body(f.what, if f.what == "Conflict" { p.bad } else { p.muted }).w(70.0)).child(body(f.path.clone(), if on { p.text } else { p.muted }).w(0.0).grow(1.0).shrink().truncate()));
        }
        if g.files.len() > FILES {
            list = list.child(line(p).child(body(format!("And {} more, {}.", g.files.len() - FILES, if on == own.len() { "which are committed too" } else if on == 0 { "which stay out too" } else { "some of them ticked" }), p.muted)));
        }
        let chosen = ticked(s, x, g);
        files = files.child(scroll(list).max_h(300.0)).child(row().px(14.0).py(10.0).gap(8.0).items_center().flex_wrap().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().w(220.0).min_w(220.0).grow(1.0).h(32.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
                .child(text_input(&s.open.message, BODY).key("message").label("Commit message").color(p.text).placeholder(if chosen.is_empty() { "Tick the files to commit".into() } else { uanops_core::project::default_message(&chosen) }, p.muted).single_line()
                    .w(0.0).grow(1.0).shrink().on_edit(|s: &mut State| &mut s.open.message).on_submit(|s: &mut State, _: &mut Tx| commit(s))))
            .children(does("stash".into(), "Stash", Task::Stash))
            .children((free && !chosen.is_empty()).then(|| primary("commit", &format!("Commit {}", count(chosen.len(), "file", "files"))).on_press(commit))));
    }
    let push = if g.upstream.is_none() { "This branch is not on the remote yet".into() } else if x.ahead > 0 { count(x.ahead as usize, "commit to push", "commits to push") } else { "Nothing to push".into() };
    let mut remote = panel("Remote", g.upstream.as_deref().unwrap_or(""), p);
    let to_push = x.ahead > 0 || g.upstream.is_none();
    if g.has_remote {
        remote = remote
            .child(line(p).child(body(push, p.text).grow(1.0)).children(to_push.then(|| does("push".into(), "Push", Task::Push)).flatten()))
            .child(line(p).child(body(if x.behind > 0 { count(x.behind as usize, "commit to pull", "commits to pull") } else { "Nothing to pull as of the last check".into() }, p.text).grow(1.0).shrink().truncate())
                .children(if x.behind > 0 { does("pull".into(), "Pull", Task::Pull) } else { does("fetch".into(), "Check", Task::Fetch) }));
        if s.settings.gitleaks {
            let says = if to_push { "Secrets in them" } else { "Gitleaks is on" };
            remote = remote.child(line(p).child(body(says, p.muted).w(0.0).grow(1.0).shrink().truncate())
                .children((free && to_push).then(|| link("check-leaks".into(), "Look now", p).on_press(move |s: &mut State| crate::live::check_leaks(s, i)))));
        }
    } else {
        remote = remote.child(line(p).child(body("This repository has no remote.", p.muted)));
    }
    let mut branches = panel("Branches", "", p);
    for (n, b) in g.branches.iter().take(15).chain(g.remote_branches.iter().take(10)).enumerate() {
        let now = *b == g.branch;
        branches = branches.child(line(p).child(body(b.clone(), if now { p.text } else { p.muted }).grow(1.0).shrink().truncate())
            .children(if now { Some(body("Current", p.muted)) } else { does(format!("branch-{n}"), "Switch", Task::Switch(b.clone())) }));
    }
    branches = branches.child(line(p).h(48.0).child(row().w(0.0).grow(1.0).h(30.0).px(10.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
        .child(text_input(&s.open.branch, BODY).key("new-branch").label("New branch").color(p.text).placeholder("New branch", p.muted).single_line()
            .w(0.0).grow(1.0).shrink().on_edit(|s: &mut State| &mut s.open.branch).on_submit(|s: &mut State, _: &mut Tx| create_branch(s))))
        .children(free.then(|| link("create-branch".into(), "Create", p).on_press(create_branch))));
    let mut stashes = panel("Stash", "", p);
    if g.stashes.is_empty() {
        stashes = stashes.child(line(p).child(body("Nothing stashed.", p.muted)));
    }
    for (n, h) in g.stashes.iter().enumerate() {
        let hash = h.hash.clone();
        stashes = stashes.child(line(p).child(body(h.title.clone(), p.text).grow(1.0).shrink().truncate())
            .children(does(format!("pop-{n}"), "Put back", Task::StashPop(h.hash.clone())))
            .children(free.then(|| sure(s, format!("drop-{}", h.hash), "Delete", "Really delete?", p, move |s| task(s, i, Task::StashDrop(hash.clone()))))));
    }
    let left = col().gap(12.0).children(leaks::panel(s, x, p)).child(files).child(commits(s, g, 20, p));
    parts(left, col().gap(12.0).child(remote).child(branches).child(stashes))
}

fn setup(s: &State, i: usize, p: &Pal) -> El {
    let (f, x) = (&s.open.form, &s.apps[i]);
    let half = |e: El| e.w(0.0).grow(1.0).shrink();
    let details = panel("Details", "", p).child(col().px(14.0).pb(14.0).gap(12.0)
        .child(row().gap(12.0).child(half(field("e-name", "Name", "", &f.name, |s| &mut s.open.form.name, save_details, p))).child(field("e-port", "Port", "", &f.port, |s| &mut s.open.form.port, save_details, p).w(100.0)))
        .child(row().gap(12.0).child(half(field("e-category", "Category", "", &f.category, |s| &mut s.open.form.category, save_details, p)))
            .child(half(field("e-description", "Description", "None", &f.description, |s| &mut s.open.form.description, save_details, p))))
        .child(row().gap(12.0).child(half(field("e-dev", "Start command", "None", &f.dev, |s| &mut s.open.form.dev, save_details, p))).child(half(field("e-build", "Build command", "None", &f.build, |s| &mut s.open.form.build, save_details, p))))
        .child(row().child(primary("e-save", "Save details").on_press(save_details))));
    let health = panel("Health check", "Asked for while it runs", p).child(row().px(14.0).pb(14.0).gap(8.0).items_end()
        .child(half(field("health", "Address", &format!("http://localhost:{}/api/health", x.port), &s.open.health, |s| &mut s.open.health, save_health, p)))
        .child(secondary("save-health", "Save", p).h(34.0).on_press(save_health)));
    let away = panel("Remove from UanOps", "", p).child(line(p).h(48.0).child(body(if x.ours { "Stop it first." } else { "Takes it off the list. The folder and its files stay." }, p.muted).grow(1.0).shrink().wrap())
        .children((!x.ours && !s.busy.contains_key(&x.id)).then(|| sure(s, "remove".into(), "Remove", "Really remove?", p, move |s| remove(s, i)))));
    let (left, right) = settings(s, i, p);
    let (left, right) = (col().gap(12.0).child(details).children(left), col().gap(12.0).child(health).children(right).child(away));
    scroll(if table::narrow() { col().gap(12.0).child(left).child(right) } else { row().gap(12.0).items_start().child(half(left)).child(half(right)) })
}
