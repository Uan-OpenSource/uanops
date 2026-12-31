//! Feeds the window with real projects. File, git, port and server work happens on worker threads; the UI thread only
//! takes finished results out of the inbox.
use crate::ui::project::{Log, OUTPUT, log_shown};
use crate::gui::{Source, State};
use crate::ui::patch::Step;
use crate::ui::table::Sorts;
use uanops_core::needs::Machine;
use uanops_core::notices::{self, Kind, Mark, Notices};
use crate::ui::{ADD, App, DEPENDENCIES, DETAIL, LOGS, PATCHES, SECURITY};
use uanops_core::events::{Area, Event, told};
use uanops_core::release::{self, Release};
use uanops_core::settings::{self, Change, Settings};
use uanops_core::browser::{self, Said};
use uanops_core::archive::{self, Archived};
use uanops_core::online::{self, Answer};
use uanops_core::backup::{self, About as BackupOf, Look, Unlisted, Wish};
use crate::ui::backup::{Back, Form as BackupForm, Restore, Stage as BackupStage};
use uanops_core::add::{self, Looked, New, Ready};
use uanops_core::control::{self, Action, Restarts, Setting};
use uanops_core::host::files::{self, Files};
use uanops_core::host::{Cancel, Host, Load, wsl};
use uanops_core::hosts::Hosts;
use uanops_core::packages::{self, Scan, Severity};
use uanops_core::patch::{self as patches, Patch, Wording};
use uanops_core::project::{self, Details, Task};
use uanops_core::registry::{HostId, Prepare, Project, Registry, Waiting};
use uanops_core::schedule::{self, Told};
use uanops_core::veil::Veil;
use uanops_core::vercel::{self, Deployment, Site, Stage, Team};
use uanops_core::wake;
use uanops_core::leaks::{self, GITLEAKS, Leak};
use uanops_core::project::Pushed;
use uanops_core::tools::{self, About, Paper};
use uanops_core::status::{self, Status};
use uanops_core::store::{JsonStore, Store, data_dir};
use rune::{TextEdit, Tx, Waker};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub struct Fleet {
    pub cats: Vec<String>,
    pub apps: Vec<App>,
}

/// What is known about newer releases of UanOps itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Newer {
    #[default]
    Unknown,
    Checking,
    None,
    Out(Release),
}

/// Asks in the background. A failure is told only when the person asked.
pub fn check_release(s: &mut State, asked: bool) {
    let Some(link) = &s.link else { return };
    if s.release == Newer::Checking {
        return;
    }
    s.release = Newer::Checking;
    let post = link.post.clone();
    std::thread::spawn(move || post.send(Msg::Release(release::newer(uanops_core::VERSION), asked)));
}

/// What UanOps has of a security tool: its version, the oldest if there is one on more machines, and the one to update to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub now: String,
    pub to: Option<String>,
    /// One that is out but not offered yet.
    pub soon: Option<tools::Soon>,
}
#[derive(Debug, Default)]
pub struct Plugins {
    pub checking: bool,
    /// When to look by itself again.
    next_ms: u64,
    /// A check ended without a problem since UanOps started.
    pub checked: bool,
    pub known: BTreeMap<&'static str, Plugin>,
    /// When CVE Lite's database was updated, the oldest if projects are on more machines. Some(None) when one has none,
    /// None until that is known.
    pub base: Option<Option<u64>>,
    /// The report being made.
    pub saving: Option<Paper>,
}
/// What the machines with projects need, and whether it is there.
#[derive(Debug, Default)]
pub struct Needs {
    pub looking: bool,
    pub all: Vec<Machine>,
    /// The projects it was last looked at for.
    asked: Option<Vec<String>>,
}
/// Looks in the background. `again` also finds what was installed since UanOps opened.
pub fn check_needs(s: &mut State, again: bool) {
    let Some(link) = s.link.as_ref().filter(|_| !s.needs.looking) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    let projects: Vec<Project> = s.apps.iter().filter_map(|a| a.project.clone()).collect();
    s.needs.asked = Some(projects.iter().map(|p| p.id.clone()).collect());
    s.needs.looking = true;
    std::thread::spawn(move || post.send(Msg::Needs(uanops_core::needs::look(&hosts, &projects, again))));
}

/// Under this name CVE Lite's database is busy.
pub const BASE: &str = "cve-lite-database";
/// Looks at how old CVE Lite's database is.
pub fn check_base(s: &State) {
    let Some(link) = &s.link else { return };
    let (post, hosts, on) = (link.post.clone(), link.hosts.clone(), machines(s));
    std::thread::spawn(move || {
        let all: Result<Vec<Option<u64>>, String> = on.iter().map(|id| hosts.get(id).and_then(|h| tools::base(h.as_ref()))).collect();
        // A machine that does not answer is told about elsewhere.
        if let Ok(all) = all {
            post.send(Msg::Base(all.into_iter().min().flatten()));
        }
    });
}
/// Downloads the database to every machine with projects, or takes it away.
pub fn change_base(s: &mut State, remove: bool) {
    let quiet = s.scanning.is_none() && s.scanning_now.is_empty() && s.busy.is_empty();
    let Some(link) = s.link.as_ref().filter(|_| quiet) else {
        s.notice = Some("The database can be changed when nothing else is running. Wait for the scan or update to finish.".into());
        return;
    };
    let (post, hosts, on) = (link.post.clone(), link.hosts.clone(), machines(s));
    s.busy.insert(BASE.into(), if remove { "Removing" } else { "Downloading" });
    s.notice = None;
    std::thread::spawn(move || {
        let one = |id: &HostId| {
            let h = hosts.get(id)?;
            let (done, not) = if remove { ("Removed CVE Lite's database", "Could not remove CVE Lite's database") } else { ("Updated CVE Lite's database", "Could not update CVE Lite's database") };
            told(&store()?, Area::Security, None, done, not, if remove { tools::remove_base(h.as_ref()) } else { tools::update_base(h.as_ref(), &Cancel::default()) })
        };
        let failed: Vec<String> = on.iter().filter_map(|id| one(id).err()).collect();
        post.send(Msg::Based(if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }));
    });
}
/// Has CVE Lite write a report about a project, into UanOps's own folder, and shows it there.
pub fn save_paper(s: &mut State, i: usize, what: Paper) {
    let Some(link) = s.link.as_ref().filter(|_| s.plugins.saving.is_none()) else { return };
    let Some(p) = s.apps[i].project.clone() else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    (s.plugins.saving, s.notice) = (Some(what), None);
    std::thread::spawn(move || {
        let make = || -> Result<String, String> {
            let p = tools::equipped(&store()?, &p)?;
            let text = tools::paper(hosts.get(&p.host)?.as_ref(), &p, what, &Cancel::default())?;
            let d = uanops_core::store::data_dir()?.join("reports");
            let file = d.join(what.file(&p, uanops_core::packages::now_ms()));
            std::fs::create_dir_all(&d).and_then(|()| std::fs::write(&file, text)).map_err(|e| format!("{}: {e}", file.display()))?;
            // It is saved either way.
            let _ = crate::launch::reveal(&d);
            Ok(file.display().to_string())
        };
        post.send(Msg::Paper(make()));
    });
}
/// The machines projects are on.
fn machines(s: &State) -> Vec<HostId> {
    let mut on: Vec<HostId> = Vec::new();
    for p in s.apps.iter().filter_map(|a| a.project.as_ref()) {
        if !on.contains(&p.host) {
            on.push(p.host.clone());
        }
    }
    on
}
/// Asks in the background whether there are newer versions of the tools UanOps installed. A failure is told only when the
/// person asked.
pub fn check_plugins(s: &mut State, asked: bool) {
    let Some(link) = s.link.as_ref().filter(|_| !s.plugins.checking) else { return };
    let (post, hosts, on, off) = (link.post.clone(), link.hosts.clone(), machines(s), s.settings.off.clone());
    s.plugins.checking = true;
    std::thread::spawn(move || {
        let (mut known, mut failed) = (BTreeMap::new(), Vec::new());
        for tool in tools::all().filter(|t| !off.contains(t.id)) {
            let one = || -> Result<Option<Plugin>, String> {
                let mut have = Vec::new();
                for id in &on {
                    let h = hosts.get(id)?;
                    have.extend(tools::version(h.as_ref(), tool)?.map(|v| (v, h)));
                }
                let Some((now, h)) = have.into_iter().min_by(|a, b| uanops_core::packages::compare(&a.0, &b.0)) else { return Ok(None) };
                let tools::Newer { to, soon } = tools::newer(h.as_ref(), tool, &now, &Cancel::default())?;
                Ok(Some(Plugin { now, to, soon }))
            };
            match one() {
                Ok(p) => known.extend(p.map(|p| (tool.id, p))),
                Err(e) => failed.push(e),
            }
        }
        post.send(Msg::Plugins(known, failed, asked));
    });
}
/// Updates a tool on every machine that has an older one, then scans with it.
pub fn update_plugin(s: &mut State, tool: &'static About, to: String) {
    // An install that is under way goes through it, and a scan runs it.
    let quiet = s.scanning.is_none() && s.scanning_now.is_empty() && s.busy.is_empty();
    let Some(link) = s.link.as_ref().filter(|_| quiet) else {
        s.notice = Some(format!("{} can be updated when nothing else is running. Wait for the scan or update to finish.", tool.name));
        return;
    };
    let (post, hosts, on) = (link.post.clone(), link.hosts.clone(), machines(s));
    s.busy.insert(tool.id.into(), "Updating");
    s.notice = None;
    std::thread::spawn(move || {
        let one = |id: &HostId| {
            let h = hosts.get(id)?;
            if tools::version(h.as_ref(), tool)?.is_none_or(|v| !uanops_core::packages::compare(&to, &v).is_gt()) {
                return Ok(());
            }
            told(&store()?, Area::Security, None, &format!("Updated {} to {to}", tool.name), &format!("Could not update {}", tool.name), tools::update(h.as_ref(), tool, &to, &Cancel::default()))
        };
        let failed: Vec<String> = on.iter().filter_map(|id| one(id).err()).collect();
        post.send(Msg::Installed(tool, if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }));
    });
}

/// Installs a tool on every host that has projects and lacks it, then scans with it.
/// Held while the settings are read or written, so the window is never told an older state after a newer one.
static SETTINGS: Mutex<()> = Mutex::new(());

/// Shows a choice at once and saves it behind the screen.
pub fn choose(s: &mut State, what: Change) {
    // In the order they were made, whichever thread gets there first.
    static NEXT: Mutex<Vec<Change>> = Mutex::new(Vec::new());
    if s.settings.apply(&what).is_err() {
        return;
    }
    s.light = s.settings.light;
    let Some(link) = &s.link else { return };
    let (post, refresh) = (link.post.clone(), link.refresh.clone());
    s.notice = None;
    NEXT.lock().unwrap().push(what);
    std::thread::spawn(move || {
        let _one = SETTINGS.lock().unwrap();
        let all = std::mem::take(&mut *NEXT.lock().unwrap());
        let saved = store().and_then(|d| all.iter().try_for_each(|c| settings::change(&d, c).map(drop)).map(|_| d));
        match saved {
            Ok(d) => { post.send(Msg::Settings(d.load_settings())); }
            Err(e) => {
                // Back to what is in force.
                post.send(Msg::Settings(store().and_then(|d| d.load_settings())));
                post.send(Msg::Notice(format!("Could not save the setting: {e}")));
            }
        }
        if let Some(Change::Leaks(true)) = all.iter().rfind(|c| matches!(c, Change::Leaks(_))) {
            post.send(Msg::LeaksOn);
        }
        if all.iter().any(|c| matches!(c, Change::Tool(..) | Change::Offline(_) | Change::Osv(_))) {
            post.send(Msg::ToolsChanged);
        }
        if all.iter().any(|c| matches!(c, Change::Status(_))) {
            let _ = refresh.send(0);
        }
    });
}
/// Something worth telling, and whether it was read.
#[derive(Clone, Debug)]
pub struct Bell {
    pub event: Event,
    pub kind: Kind,
    pub new: bool,
}
/// Has to follow every change to the events and the marks.
pub fn ring(s: &mut State) {
    s.bell = s.notices.list(&s.events).into_iter().map(|(e, kind)| Bell { event: e.clone(), kind, new: s.notices.is_new(e) }).collect();
}
/// Shows a mark at once and saves it behind the screen. Marks only add up, so their order does not matter.
pub fn mark(s: &mut State, m: Mark) {
    s.notices.apply(&m);
    ring(s);
    let Some(link) = &s.link else { return };
    let post = link.post.clone();
    std::thread::spawn(move || {
        if let Err(e) = store().and_then(|d| notices::mark(&d, &m)) {
            post.send(Msg::Notice(format!("Could not save what was read: {e}")));
        }
    });
}
pub fn save_webhook(s: &mut State) {
    let c = Change::Webhook(s.webhook.text.trim().into());
    if s.webhook.text.trim().is_empty() {
        return;
    }
    if let Err(e) = s.settings.clone().apply(&c) {
        s.tested = None;
        s.notice = Some(format!("Not saved: {e}"));
        return;
    }
    (s.webhook, s.tested) = (TextEdit::default(), None);
    choose(s, c);
}
/// Saves what was typed: an advisory server, packages that need not wait, registries, or ports for new projects.
pub fn save_typed(s: &mut State, n: usize) {
    use uanops_core::settings::listed;
    let text = s.typed[n].text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let c = match n { 0 => Change::Osv(text), 1 => Change::Free(&s.settings.rules.free | &listed(&text)), 2 => Change::Registries(&s.settings.rules.registries | &listed(&text)),
        4 => Change::Backups(text),
        _ => match uanops_core::settings::ranges(&text) {
            Ok(more) => Change::Ports(&s.settings.ports | &more),
            Err(e) => return s.notice = Some(format!("Not saved: {e}")),
        } };
    if let Err(e) = s.settings.clone().apply(&c) {
        s.notice = Some(format!("Not saved: {e}"));
        return;
    }
    s.typed[n] = TextEdit::default();
    choose(s, c);
}
pub fn test_webhook(s: &mut State) {
    let Some(link) = s.link.as_ref().filter(|_| !s.testing) else { return };
    let (post, hook) = (link.post.clone(), s.settings.webhook.clone());
    (s.testing, s.tested) = (true, None);
    std::thread::spawn(move || post.send(Msg::Tested(notices::test(&hook))));
}

/// Turns a tool on for the installs of every project.
/// Has the system keep to the schedule while no window is open, or no longer.
pub fn background(s: &mut State, on: bool) {
    let Some(link) = &s.link else { return };
    let post = link.post.clone();
    s.notice = None;
    std::thread::spawn(move || {
        let _one = SETTINGS.lock().unwrap();
        let r = store().and_then(|d| wake::set(&d, on));
        post.send(match r {
            Ok(now) => Msg::Settings(Ok(now)),
            Err(e) => Msg::Notice(format!("Could not turn the schedule {}: {e}", if on { "on" } else { "off" })),
        });
    });
}
pub fn prepare_all(s: &mut State, what: Prepare) {
    set_all(s, Setting::Prepare(what), move |p| p.prepare != what);
}
pub fn gate_all(s: &mut State, tool: &'static str, on: bool) {
    set_all(s, Setting::Gate(tool.into(), on), move |p| p.gates.contains(tool) != on);
}
fn set_all(s: &mut State, what: Setting, needs: impl Fn(&Project) -> bool) {
    let Some(link) = &s.link else { return };
    let ids: Vec<String> = s.apps.iter().filter_map(|a| a.project.as_ref()).filter(|p| needs(p)).map(|p| p.id.clone()).collect();
    let (post, refresh) = (link.post.clone(), link.refresh.clone());
    std::thread::spawn(move || {
        let r = store().and_then(|d| ids.iter().try_for_each(|id| control::set(&d, id, &what)));
        if let Err(e) = r {
            post.send(Msg::Notice(format!("Could not change it everywhere: {e}")));
        }
        let _ = refresh.send(0);
    });
}
const TIDYING: &str = "Tidying up";

/// Measures what could be removed, on every machine with projects.
pub fn look_around(s: &mut State) {
    let Some(link) = s.link.as_ref().filter(|_| s.tidy.looking.is_none() && s.tidy.removing.is_none()) else { return };
    (s.tidy.looking, s.notice) = (Some((0, 0)), None);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let p = Mutex::new(post.clone());
        let look = store().and_then(|d| Ok(uanops_core::tidy::look(&hosts, &d, &d.load_registry()?, &Cancel::default(), &|n, all| { p.lock().unwrap().send(Msg::Measured(n, all)); })));
        post.send(Msg::Around(look.unwrap_or_else(|e| uanops_core::tidy::Look { problems: vec![e], ..Default::default() })));
    });
}
/// Removes what is ticked, one after the other.
pub fn remove_things(s: &mut State) {
    let all = s.tidy.ticked();
    let Some(link) = s.link.as_ref().filter(|_| !all.is_empty() && s.tidy.looking.is_none() && s.tidy.removing.is_none()) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    (s.tidy.removing, s.notice) = (Some(all[0].what.clone()), None);
    let names: HashMap<String, String> = s.apps.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
    // So that none is started meanwhile.
    for id in all.iter().filter_map(|t| t.project.as_ref()) {
        s.busy.entry(id.clone()).or_insert(TIDYING);
    }
    std::thread::spawn(move || {
        let (mut gone, mut freed, mut failed) = (Vec::new(), 0, Vec::new());
        for t in all {
            let whose = t.project.as_ref().and_then(|id| names.get(id)).map_or(String::new(), |n| format!(" of {n}"));
            post.send(Msg::Removing(format!("{}{whose}", t.what)));
            match store().and_then(|d| uanops_core::tidy::remove(&hosts, &d, &t, &Cancel::default())) {
                Ok(kb) => { gone.push(t.id); freed += kb; }
                Err(e) => failed.push(format!("{}{whose} was not removed: {e}", t.what)),
            }
        }
        post.send(Msg::Tidied(gone, freed, failed));
    });
}

pub fn install_tool(s: &mut State, tool: &'static About) {
    let Some(link) = s.link.as_ref().filter(|_| s.scanning.is_none() && !s.busy.contains_key(tool.id)) else { return };
    let on = machines(s);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    s.busy.insert(tool.id.into(), "Installing");
    s.notice = None;
    std::thread::spawn(move || {
        let one = |id: &HostId| {
            let h = hosts.get(id)?;
            if tools::installed(h.as_ref(), tool)? {
                return Ok(());
            }
            told(&store()?, Area::Security, None, &format!("Installed {}", tool.name), &format!("Could not install {}", tool.name), tools::install(h.as_ref(), tool, &Cancel::default()))
        };
        let failed: Vec<String> = on.iter().filter_map(|id| one(id).err()).collect();
        post.send(Msg::Installed(tool, if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }));
    });
}

enum Msg {
    /// The projects of a distro that were not added with the others.
    Copied(String, Result<Vec<Waiting>, String>),
    /// The teams on Vercel, and the projects of the one with this number.
    Sites(String, usize, Result<(Vec<Team>, Vec<Site>), String>),
    Linked(String, Result<(), String>),
    /// How many of how many tries of leaving out overrides are done, and what came of it.
    Trying(String, usize, usize),
    Needed(String, Result<uanops_core::needed::Checked, String>),
    Copies(Vec<uanops_core::copies::Kept>),
    /// Of the last copy: None when it is where it should be.
    CopyTrouble(Option<String>),
    Compared(String, Result<uanops_core::copies::Changes, String>),
    CopyBack(Result<(uanops_core::copies::Changes, uanops_core::settings::Settings), String>),
    Along(String, Cancel, Result<uanops_core::along::Along, String>),
    /// What a backup would hold, with the number of the look.
    BackupLook(u64, Result<Look, String>),
    /// The file, its size, what freeing space did, and the folder it was to go into.
    BackedUp(String, Result<Saved, String>, String),
    Archiving(String, archive::Step),
    /// With the folder it was to go into.
    Archived(String, Result<Box<archive::Done>, String>, String),
    Archives(Result<Vec<(Archived, archive::State)>, String>),
    Watched,
    Settled(Result<(), String>),
    /// What the file says it is, and a folder it could go into.
    BackupRead(String, Result<Box<(BackupOf, String)>, String>),
    Unpacked(Result<Box<Unlisted>, String>),
    Restored(Result<Back, String>),
    Discarded(Result<(), String>),
    /// The WSL distros that do not answer now.
    Silent(Vec<String>),
    Deployments(String, Result<Vec<Deployment>, String>),
    /// The address, or why not.
    Deployed(String, Result<String, String>),
    Fleet(Result<Fleet, String>),
    /// A look at all projects is done, which began after this many presses of Refresh.
    Looked(u64),
    /// How far local time is ahead of UTC.
    Offset(i64),
    /// How busy the machine most projects are on is.
    Machine(String, Option<Load>),
    /// What is being done to a project now.
    Doing(String, &'static str),
    /// An action ended; the text is what to tell the person when it failed.
    Acted(String, Option<String>),
    /// What Gitleaks found in a project's commits. An empty list takes the last one away.
    Leaks(String, Vec<Leak>),
    /// Gitleaks was turned on, so it has to be there.
    LeaksOn,
    Log(String, String),
    /// What the browser said about a project.
    Browser(String, Vec<Said>),
    Notice(String),
    /// Something that went well and is not plain to see otherwise.
    Said(String),
    /// What a security check found, and in which project; none for several.
    Checked(String, Option<String>),
    /// What was chosen, read from disk.
    Settings(Result<Settings, String>),
    Notices(Notices),
    /// Whether the webhook took a test.
    Tested(Result<(), String>),
    /// A scanner was turned on or off, so the last scans no longer say what they should.
    ToolsChanged,
    /// How the tables were sorted last time.
    Sorts(Sorts),
    /// The whole activity, after something was added to it.
    Activity(Vec<Event>),
    /// A tool was installed wherever there are projects, or what went wrong.
    Installed(&'static About, Result<(), String>),
    /// How far looking around for housekeeping is, and what it found.
    Measured(usize, usize),
    Around(uanops_core::tidy::Look),
    /// What is being removed, and in the end which are gone, the kB that freed, and what went wrong.
    Removing(String),
    Tidied(Vec<String>, u64, Vec<String>),
    /// What UanOps has of each tool, what could not be found out, and whether the person asked.
    Base(Option<u64>),
    Based(Result<(), String>),
    /// Where it was saved.
    Paper(Result<String, String>),
    Needs(Vec<Machine>),
    Plugins(BTreeMap<&'static str, Plugin>, Vec<String>, bool),
    /// The answer about newer releases, and whether the person asked.
    Release(Result<Option<Release>, String>, bool),
    Scanned(String, Result<Scan, String>),
    /// A tool gave no answer: what was known stays.
    ScanKept(String),
    ScanBegun(String),
    ScanEnd,
    Distros(Vec<String>),
    Details(String, Box<Result<Details, String>>),
    Veil(String, Result<Veil, String>),
    Committed,
    Branched,
    /// The names of a project's checks, and the updates applied to it.
    Checks(String, Result<patches::Checks, String>),
    Past(String, Vec<Patch>),
    /// What is happening to a project that is being updated, and how it ended.
    Step(String, String),
    StepEnded(String, String),
    Patched(String, Result<Patch, String>),
    Linted(String, Result<Patch, String>),
    /// What a linter finds, and whether its rules were changed for it.
    Lint(String, bool, Result<Option<uanops_core::lint::Linted>, String>),
    Styles(String, Vec<uanops_core::lint::Style>),
    /// What a tool recorded about a project.
    Record(String, Result<Vec<uanops_core::record::Entry>, String>),
    /// The same for updates nobody asked for; the text is why nothing was kept.
    Preparing(String),
    Prepared(String, Option<String>),
    Keeps,
    /// The answers about install scripts that hold for all projects.
    Answers(uanops_core::builds::Builds),
    /// It did not start, because its packages are not installed.
    Bare(String, Action),
    Reinstalled(String, Result<patches::Reinstalled, String>),
    Rescanned(String, Scan),
    Removed(String),
    /// The folder on the Add project form, read, and a category to suggest.
    Found(Result<(Looked, String), String>),
    AddedAll(Result<Vec<String>, String>),
    /// What a machine has installed, and where projects may be.
    Ready(HostId, Result<Ready, String>),
    Added(Result<String, String>),
    /// The shell of a terminal tab.
    Shell(u64, Result<crate::term::Session, String>),
}

pub struct Link {
    inbox: Receiver<Msg>,
    /// Asks for a look at all projects: how often Refresh was pressed so far, or 0 from anything else.
    refresh: Sender<u64>,
    /// Whose log to follow.
    follow: Sender<Option<(Project, String)>>,
    /// The project whose log is read, that log, and whether its own page is open.
    following: Option<(String, String, bool)>,
    /// Patches is open, and when it last asked for scans.
    on_patches: bool,
    asked_scans: Option<Instant>,
    /// When UanOps last scanned without being asked.
    scanned_itself: Option<Instant>,
    /// For which scan, and by what, it was last asked which updates are too new, by project.
    waits: HashMap<String, (u64, String)>,
    rescan: bool,
    /// This window does what is due, and not another one or the system.
    keeps: bool,
    /// Stops the updates being made by themselves.
    unattended: Arc<Mutex<Cancel>>,
    post: Post,
    hosts: Arc<Hosts>,
}

#[derive(Clone)]
struct Post(Sender<Msg>, Waker);
impl Post {
    /// False once the window has gone.
    fn send(&self, m: Msg) -> bool {
        let sent = self.0.send(m).is_ok();
        (self.1)();
        sent
    }
}

/// While a server is on its way up.
const SOON: Duration = Duration::from_secs(1);
/// After this a server that never opened its port is no longer just slow.
const SLOW_START_MS: u64 = 60_000;
/// A production server builds first.
const SLOW_BUILD_MS: u64 = 15 * 60_000;
const CRASH_CHECK: Duration = Duration::from_secs(2);
const LOG_BYTES: u64 = 48 << 10;

fn store() -> Result<JsonStore, String> {
    data_dir().map(JsonStore::new)
}

/// Runs once when the window opens. Scenes and `gui --sample` keep the invented data and start nothing.
pub fn setup(s: &mut State, waker: Waker) {
    if std::env::args().any(|a| a == "--sample" || a == "--scene") {
        return;
    }
    let (tx, inbox) = channel();
    let (refresh, asked) = channel();
    let (follow, wanted) = channel();
    let (post, hosts) = (Post(tx, waker), Arc::new(Hosts::new(crate::AGENT)));
    (s.source, s.apps, s.cats, s.sel) = (Source::Loading, Vec::new(), Vec::new(), 0);
    let (p, h) = (post.clone(), hosts.clone());
    std::thread::spawn(move || watch_fleet(&p, &h, &asked));
    let (p, h) = (post.clone(), hosts.clone());
    std::thread::spawn(move || watch_log(&p, &h, &wanted));
    let (p, h, r) = (post.clone(), hosts.clone(), refresh.clone());
    std::thread::spawn(move || look_after(&p, &h, &r));
    let p = post.clone();
    std::thread::spawn(move || watch_activity(&p));
    let (p, h) = (post.clone(), hosts.clone());
    std::thread::spawn(move || watch_silence(&p, &h));
    let p = post.clone();
    std::thread::spawn(move || keep_copies(&p));
    let unattended = Arc::new(Mutex::new(Cancel::default()));
    let (p, h, u) = (post.clone(), hosts.clone(), unattended.clone());
    std::thread::spawn(move || keep_schedule(&p, &h, &u));
    s.link = Some(Link { inbox, refresh, follow, following: None, on_patches: false, asked_scans: None, scanned_itself: None, waits: HashMap::new(), rescan: false, keeps: false, unattended, post, hosts });
    s.windows = cfg!(windows) || std::env::var_os("WSL_DISTRO_NAME").is_some();
    s.data_dir = data_dir().map_or_else(|e| e, |d| d.display().to_string());
    check_release(s, false);
}

/// Starts what should start with UanOps, then watches for crashes. Hosts with nothing to look after are left asleep.
fn look_after(post: &Post, hosts: &Hosts, refresh: &Sender<u64>) {
    let Ok(d) = store() else { return };
    let projects = || d.load_registry().map(|r| r.projects).unwrap_or_default();
    let at_first = projects();
    uanops_core::pages::clear_left(hosts, &d, &at_first);
    if at_first.iter().any(|p| p.autostart) {
        let problems = control::autostart(hosts, &d, &at_first);
        let _ = refresh.send(0);
        if !problems.is_empty() {
            post.send(Msg::Notice(problems.join("\n")));
        }
    }
    let mut restarts = Restarts::default();
    loop {
        std::thread::sleep(CRASH_CHECK);
        let all = projects();
        let (acted, news) = restarts.check(hosts, &d, &all);
        let crashed = control::look_for_crashes(hosts, &d, &all);
        if (acted || crashed || !news.is_empty()) && refresh.send(0).is_err() {
            return;
        }
        if !news.is_empty() {
            post.send(Msg::Notice(news.join("\n")));
        }
    }
}

/// Sends everything saved about each project; false once the window has gone.
fn send_saved(post: &Post, d: &JsonStore, projects: &[Project]) -> bool {
    projects.iter().all(|p| {
        let scan = d.load_scan(&p.id).filter(|s| s.path == p.path).is_none_or(|s| post.send(Msg::Scanned(p.id.clone(), Ok(s))));
        // Updates from an earlier time may still wait to be committed.
        scan && match patches::stored(d, &p.id) {
            Ok(all) if all.is_empty() => true,
            Ok(all) => post.send(Msg::Past(p.id.clone(), all)),
            Err(e) => post.send(Msg::Notice(e)),
        }
    })
}

/// Prepares updates and sends the summary when they are due. Scans that are due show how far they are: see [`scan_when_due`].
fn keep_schedule(post: &Post, hosts: &Hosts, unattended: &Mutex<Cancel>) {
    let Ok(d) = store() else { return };
    if let Err(e) = wake::mend(&d) {
        post.send(Msg::Notice(format!("The schedule only runs while this window is open: {e}")));
    }
    let mut late = false;
    let _lock = loop {
        if let Ok(Some(l)) = d.lock_schedule() {
            break l;
        }
        late = true;
        std::thread::sleep(Duration::from_secs(5));
    };
    if late && !d.load_registry().is_ok_and(|r| send_saved(post, &d, &r.projects)) {
        return;
    }
    while post.send(Msg::Keeps) {
        std::thread::sleep(Duration::from_secs(60));
        let cancel = Cancel::default();
        *unattended.lock().unwrap() = cancel.clone();
        // What cannot be read is reported where it is used.
        let _ = schedule::run(hosts, &d, false, false, &cancel, &|t| {
            post.send(match t {
                Told::Watched => Msg::Watched,
                Told::ScanBegun(p) => Msg::ScanBegun(p.id.clone()),
                Told::Scanned(p, r) => Msg::Scanned(p.id.clone(), r),
                Told::Begun(p) => Msg::Preparing(p.id.clone()),
                Told::Step(p, patches::Said::Step(t)) => Msg::Step(p.id.clone(), t.into()),
                Told::Step(p, patches::Said::Result(t)) => Msg::StepEnded(p.id.clone(), t.into()),
                Told::Ended(p, r) => {
                    send_saved(post, &d, std::slice::from_ref(p));
                    Msg::Prepared(p.id.clone(), r.err())
                }
            });
        });
    }
}

fn watch_fleet(post: &Post, hosts: &Hosts, asked: &Receiver<u64>) {
    let mut first = true;
    let mut said: HashMap<String, Vec<Said>> = HashMap::new();
    // The last press this look, or the next one, answers.
    let mut press = 0;
    loop {
        press = asked.try_iter().fold(press, u64::max);
        let answers = press;
        // It changes with summer time.
        post.send(Msg::Offset(wake::offset_ms()));
        let registry = store().and_then(|d| d.load_registry());
        // The names come up at once; the rest follows, and may have to wait for a distro to boot.
        if let (true, Ok(r)) = (first, &registry)
            && !r.projects.is_empty()
            && !post.send(Msg::Fleet(Ok(fleet(r, None))))
        {
            return;
        }
        if let (true, Ok(r), Ok(d)) = (first, &registry, store()) {
            send_saved(post, &d, &r.projects);
        }
        first = false;
        let mut wait = store().and_then(|d| d.load_settings()).unwrap_or_default().status_every();
        let latest = registry.map(|r| {
            let statuses = status::read_all(hosts, &r);
            let f = fleet(&r, Some(&statuses));
            if f.apps.iter().any(|a| a.starting) {
                wait = SOON;
            }
            f
        });
        let main = latest.as_ref().ok().and_then(|f| control::main_host(f.apps.iter().filter_map(|a| a.project.as_ref())));
        let on: Vec<Project> = latest.iter().flat_map(|f| &f.apps).filter(|a| a.on && !a.production).filter_map(|a| a.project.clone()).collect();
        if !post.send(Msg::Fleet(latest)) || !post.send(Msg::Looked(answers)) {
            return;
        }
        for p in on {
            let Ok(all) = hosts.get(&p.host).and_then(|h| browser::read(h.as_ref(), &p)) else { continue };
            if said.get(&p.id) != Some(&all) {
                post.send(Msg::Browser(p.id.clone(), all.clone()));
                said.insert(p.id, all);
            }
        }
        if let Some(id) = main {
            let load = hosts.get(&id).and_then(|h| files::ask::<Load>(h.as_ref(), &Files::Load)).ok();
            let name = match id { HostId::Local => "This computer".into(), HostId::Wsl(d) => format!("WSL: {d}") };
            post.send(Msg::Machine(name, load));
        }
        // What was asked for during this look, which may have passed the project already, is waiting here: it looks once more.
        match asked.recv_timeout(wait) {
            Ok(n) => press = press.max(n),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Keeps how the tables are sorted for the next time. A choice made while the last one is being written goes after it.
pub fn save_sorts(s: &State) {
    static NEXT: Mutex<Option<Sorts>> = Mutex::new(None);
    static WRITING: Mutex<()> = Mutex::new(());
    if s.link.is_none() {
        return;
    }
    *NEXT.lock().unwrap() = Some(s.sorts.clone());
    std::thread::spawn(|| {
        let _one = WRITING.lock().unwrap();
        // Bound first: matching on the lock itself would hold it while writing.
        let next = NEXT.lock().unwrap().take();
        if let (Some(all), Ok(d)) = (next, store()) {
            // Losing a sort order is not worth a message.
            let _ = d.save_window("sorts", &all);
        }
    });
}

/// Starting a distro takes a few seconds. When Windows' WSL service hangs it can take forever, and then nobody should have to guess why.
fn watch_silence(post: &Post, hosts: &Hosts) {
    let mut told = Vec::new();
    loop {
        let now = hosts.silent(Duration::from_secs(10));
        if now != told {
            if !post.send(Msg::Silent(now.clone())) {
                return;
            }
            told = now;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Commands add to the activity too, so the file is looked at rather than each action here.
fn watch_activity(post: &Post) {
    let Ok(d) = store() else { return };
    if let Some(all) = d.load_window::<Sorts>("sorts") {
        post.send(Msg::Sorts(all));
    }
    let (mut seen, mut chosen, mut marked) = (None, None, None);
    if let Err(e) = notices::begin(&d) {
        post.send(Msg::Notice(format!("Notifications cannot be kept: {e}")));
    }
    loop {
        {
            // A command may have changed one.
            let _one = SETTINGS.lock().unwrap();
            let now = Some(d.load_settings());
            if chosen != now {
                chosen = now.clone();
                now.map(|x| post.send(Msg::Settings(x)));
            }
        }
        let now = d.load_notices().ok();
        if marked != now {
            marked = now.clone();
            now.map(|n| post.send(Msg::Notices(n)));
        }
        let now = d.events_stamp();
        if seen != Some(now) {
            seen = Some(now);
            let all = d.events();
            if let Some(Ok(c)) = &chosen {
                alert(&d, c, &all);
            }
            if !post.send(Msg::Activity(all)) {
                return;
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Sends what the webhook has not had yet.
fn alert(d: &JsonStore, c: &Settings, all: &[Event]) {
    let due = notices::due(d, &c.webhook, all).unwrap_or_default();
    if due.is_empty() {
        return;
    }
    let (hook, projects) = (c.webhook.clone(), d.load_registry().map(|r| r.projects).unwrap_or_default());
    std::thread::spawn(move || {
        let Ok(d) = store() else { return };
        for e in due {
            let id = e.project.as_deref().unwrap_or("");
            notices::send(&d, &hook, &e, projects.iter().find(|p| p.id == id).map_or(id, |p| &p.name));
        }
    });
}

/// Reads the followed log, and what the browser says, once a second and reports only changes, so an idle window stays idle.
fn watch_log(post: &Post, hosts: &Hosts, wanted: &Receiver<Option<(Project, String)>>) {
    let (mut now, mut shown, mut said) = (None::<(Project, String)>, None, None);
    loop {
        let next = match &now {
            None => wanted.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(_) => wanted.recv_timeout(Duration::from_secs(1)),
        };
        match next {
            Ok(p) => (now, shown, said) = (p, None, None),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some((p, id)) = &now else { continue };
        let text = hosts.get(&p.host).and_then(|h| h.log(id, LOG_BYTES)).unwrap_or_else(|e| e);
        if shown.as_ref() != Some(&text) {
            if !post.send(Msg::Log(id.clone(), text.clone())) {
                return;
            }
            shown = Some(text);
        }
        // Not reaching the host is told above.
        let all = hosts.get(&p.host).and_then(|h| browser::read(h.as_ref(), p)).ok();
        if let Some(all) = all.filter(|a| said.as_ref() != Some(a)) {
            if !post.send(Msg::Browser(p.id.clone(), all.clone())) {
                return;
            }
            said = Some(all);
        }
    }
}

pub fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool {
    let Some(link) = &mut s.link else { return false };
    let msgs: Vec<Msg> = link.inbox.try_iter().collect();
    let changed = !msgs.is_empty();
    let count = msgs.iter().any(|m| matches!(m, Msg::Fleet(Ok(_)) | Msg::Scanned(..) | Msg::Rescanned(..) | Msg::Past(..) | Msg::Patched(..)));
    let looked = msgs.iter().any(|m| matches!(m, Msg::Fleet(Ok(_))));
    for m in msgs {
        apply(s, m);
    }
    if count {
        tally(s);
    }
    if looked {
        if !s.apps.is_empty() && !s.plugins.checking && uanops_core::packages::now_ms() >= s.plugins.next_ms {
            check_plugins(s, false);
            check_base(s);
        }
        // Another project can need something else.
        let now = s.apps.iter().filter_map(|a| a.project.as_ref()).map(|p| &p.id);
        if !s.apps.is_empty() && !s.needs.looking && !s.needs.asked.as_ref().is_some_and(|a| a.iter().eq(now)) {
            check_needs(s, false);
        }
        read_details(s);
        if s.page == DETAIL && s.tab == crate::ui::project::DEPLOYS && s.apps.get(s.sel).and_then(|a| s.deploys.lists.get(&a.id)).is_some_and(|l| l.as_ref().is_ok_and(|l| l.iter().any(|d| matches!(d.stage, Stage::Building | Stage::Waiting)))) {
            deployments(s, s.sel);
        }
    }
    scan_on_open(s);
    // Measuring reads many files, so only for someone who looks at it.
    if s.page == crate::ui::TIDY && s.tidy.look.is_none() && s.tidy.looking.is_none() && !s.apps.is_empty() {
        look_around(s);
    }
    if s.scanning.is_none() && s.link.as_mut().is_some_and(|l| std::mem::take(&mut l.rescan)) {
        scan(s, false);
    }
    scan_when_due(s);
    if count || looked {
        wait_again(s);
    }
    follow_open_project(s);
    // The running times on screen.
    let second = s.patching.seconds();
    let ticked = second != s.patching.second;
    s.patching.second = second;
    changed || ticked
}

fn apply(s: &mut State, m: Msg) {
    match m {
        Msg::Fleet(Ok(f)) => {
            // Keep the same project selected if the list changed underneath.
            let id = s.select.take_if(|id| f.apps.iter().any(|a| a.id == *id)).or_else(|| s.apps.get(s.sel).map(|a| a.id.clone()));
            s.sel = f.apps.iter().position(|a| Some(&a.id) == id.as_ref()).unwrap_or(0);
            if s.filter != crate::ui::archive::FILTER {
                s.filter = s.filter.min(f.cats.len());
            }
            if !s.backup.told && !s.backup.looking {
                look_again(s, Duration::ZERO);
            }
            (s.source, s.apps, s.cats) = (Source::Live, f.apps, f.cats);
            if s.apps.is_empty() && !s.add.asked {
                get_ready(s, false);
            }
            // One that was just brought back says what to do next.
            if s.page == 1 && s.select.is_none() && let Some(i) = s.backup.back.as_ref().and_then(|b| s.fresh.contains(&b.id).then(|| s.apps.iter().position(|a| a.id == b.id))?) {
                (s.page, s.sel, s.tab) = (DETAIL, i, 0);
            }
            // The first look at what was just added.
            if !s.fresh.is_empty() && s.fresh.iter().all(|id| s.apps.iter().any(|a| a.id == *id)) {
                s.fresh.clear();
                if let Some(l) = &mut s.link {
                    l.rescan = true;
                }
            }
        }
        Msg::Looked(n) => s.refreshing &= n < s.presses,
        Msg::Offset(ms) => s.offset_ms = ms,
        Msg::Silent(all) => s.silent = all,
        Msg::Machine(name, load) => s.machine = Some((name, load)),
        Msg::Fleet(Err(e)) => s.source = Source::Failed(e),
        Msg::Doing(id, what) => { s.busy.insert(id, what); }
        Msg::Acted(id, problem) => {
            s.busy.remove(&id);
            // A push or a commit changes what a backup says is only here.
            if s.backup.form.as_ref().is_some_and(|f| f.id == id && f.look.is_some()) {
                look_at_backup(s);
            }
            if problem.is_some() {
                s.notice = problem;
            }
            refresh(s);
        }
        Msg::Bare(id, what) => s.bare = Some((id, what)),
        Msg::Copied(distro, left) => {
            s.busy.remove(&distro);
            match left {
                Err(e) => s.notice = Some(e),
                Ok(left) if left.is_empty() => {
                    s.add.waiting = None;
                    if s.page == ADD { s.page = 1; }
                }
                Ok(left) => {
                    // With projects in the list, the first screen is no longer the one to add some.
                    if s.page != ADD && !s.apps.is_empty() {
                        s.notice = Some(format!("Some projects from {distro} wait for your answer: open Add project."));
                    } else {
                        s.page = ADD;
                    }
                    s.add.ticks.clear();
                    s.add.waiting = Some((distro, left));
                }
            }
            refresh(s);
        }
        Msg::Leaks(id, found) => {
            if found.is_empty() { s.leaks.remove(&id); } else { s.leaks.insert(id, found); }
        }
        Msg::LeaksOn => install_tool(s, &GITLEAKS),
        Msg::Log(id, text) => s.log = (id, text),
        Msg::Browser(id, all) => { s.browser.insert(id, all); }
        Msg::Notice(n) => { s.said = None; s.notice = Some(n); }
        Msg::Said(n) => { s.said = Some(n.clone()); s.notice = Some(n); }
        Msg::Checked(n, id) => { s.lead = Some((n.clone(), id)); s.said = Some(n.clone()); s.notice = Some(n); }
        Msg::Activity(all) => {
            s.events = all;
            ring(s);
        }
        Msg::Notices(all) => {
            s.notices.join(all);
            ring(s);
        }
        Msg::Tested(r) => (s.testing, s.tested) = (false, Some(r)),
        // Not over what was pressed in the meantime.
        Msg::Settings(Ok(all)) => (s.light, s.settings) = (all.light, all),
        Msg::ToolsChanged => if let Some(l) = &mut s.link { l.rescan = true },
        Msg::Settings(Err(e)) => s.notice = Some(format!("Your settings could not be read, so nothing is scanned or saved: {e}")),
        Msg::Sorts(all) => if s.sorts.is_empty() { s.sorts = all },
        Msg::Measured(n, all) => s.tidy.looking = Some((n, all)),
        Msg::Around(l) => (s.tidy.look, s.tidy.looking) = (Some(l), None),
        Msg::Removing(what) => s.tidy.removing = Some(what),
        Msg::Tidied(gone, kb, failed) => {
            s.tidy.removing = None;
            s.busy.retain(|_, doing| *doing != TIDYING);
            if let Some(l) = &mut s.tidy.look {
                l.things.retain(|t| !gone.contains(&t.id));
            }
            s.tidy.ticks.clear();
            let freed = if kb > 0 { format!(" That freed {}.", uanops_core::tidy::size(kb)) } else { String::new() };
            let done = format!("Removed {} {}.{freed}", gone.len(), if gone.len() == 1 { "thing" } else { "things" });
            if failed.is_empty() {
                s.said = Some(done.clone());
                s.notice = Some(done);
            } else {
                s.notice = Some(if gone.is_empty() { failed.join("\n") } else { format!("{done}\n{}", failed.join("\n")) });
            }
            if let Some(l) = &s.link {
                let _ = l.refresh.send(0);
            }
        }
        Msg::Installed(tool, r) => {
            s.busy.remove(tool.id);
            check_plugins(s, false);
            match r {
                // A scan does not use a gate; it only has to see that it is there.
                Ok(()) if tool.id == GITLEAKS.id => {}
                Ok(()) => scan(s, !tools::is_gate(tool.id)),
                Err(e) => s.notice = Some(e),
            }
        }
        Msg::Base(at) => s.plugins.base = Some(at),
        Msg::Based(r) => {
            s.busy.remove(BASE);
            check_base(s);
            match r {
                Ok(()) if s.settings.rules.offline => scan(s, true),
                Ok(()) => {}
                Err(e) => s.notice = Some(capital(&e)),
            }
        }
        Msg::Paper(r) => {
            s.plugins.saving = None;
            match r {
                Ok(at) => { s.said = Some(format!("Saved the report as {at}")); s.notice = s.said.clone(); }
                Err(e) => s.notice = Some(format!("No report was saved. {}", capital(&e))),
            }
        }
        Msg::Needs(all) => (s.needs.looking, s.needs.all) = (false, all),
        Msg::Plugins(known, failed, asked) => {
            (s.plugins.checking, s.plugins.checked) = (false, failed.is_empty());
            // Again every day while UanOps is open, or when a new version is old enough. Sooner after a look that failed.
            let now = uanops_core::packages::now_ms();
            let ripe = known.values().filter_map(|x| Some(x.soon.as_ref()?.from_ms())).min().unwrap_or(u64::MAX);
            s.plugins.next_ms = if failed.is_empty() { ripe.clamp(now + 60_000, now + 24 * 3_600_000) } else { now + 3_600_000 };
            s.plugins.known = known;
            if asked && !failed.is_empty() {
                s.notice = Some(capital(&failed.join("\n")));
            }
        }
        Msg::Release(r, asked) => {
            s.release = match r {
                Ok(Some(r)) => Newer::Out(r),
                Ok(None) => Newer::None,
                Err(e) => {
                    if asked {
                        s.notice = Some(e);
                    }
                    Newer::Unknown
                }
            }
        }
        Msg::ScanBegun(id) => {
            s.scanning_now.insert(id);
        }
        Msg::Scanned(id, r) => {
            s.scanning_now.remove(&id);
            s.scans.insert(id, r);
            if let Some((done, _)) = &mut s.scanning {
                *done += 1;
            }
        }
        Msg::ScanKept(id) => {
            s.scanning_now.remove(&id);
            if let Some((done, _)) = &mut s.scanning {
                *done += 1;
            }
        }
        Msg::ScanEnd => {
            s.scanning = None;
            s.scanning_now.clear();
        }
        Msg::Distros(d) => s.distros = d,
        Msg::Details(id, d) => {
            if s.open.id == id {
                s.open.details = Some(*d);
            }
        }
        Msg::Veil(id, v) => if s.open.id == id {
            s.open.veil = v.ok();
        },
        Msg::Sites(id, team, found) => if let Some(l) = s.deploys.linking.as_mut().filter(|l| l.id == id && (l.teams.is_empty() || l.team == team)) {
            match found {
                Ok((teams, sites)) => (l.teams, l.sites) = (teams, Some(sites)),
                Err(e) => l.problem = Some(e),
            }
        },
        Msg::BackupLook(n, r) => if let Some(f) = s.backup.form.as_mut().filter(|f| f.asked == n && matches!(f.stage, BackupStage::Looking)) {
            f.stage = BackupStage::Ready;
            match r {
                Ok(l) => (f.look, f.problem) = (Some(l), None),
                Err(e) => (f.look, f.problem) = (None, Some(e)),
            }
        },
        Msg::BackedUp(id, r, to) => {
            // Something else may be under way that began before.
            if s.busy.get(&id).is_some_and(|b| *b == "Backing up") {
                s.busy.remove(&id);
            }
            // The first folder that worked is the one for the next backup too.
            if r.is_ok() && s.settings.backups.is_empty() && usual(&to) {
                choose(s, Change::Backups(to));
            }
            let name = s.apps.iter().find(|a| a.id == id).map_or(id.clone(), |a| a.name.clone());
            let elsewhere = s.page != DETAIL || s.apps.get(s.sel).is_none_or(|a| a.id != id);
            if let Some(f) = s.backup.form.as_mut().filter(|f| f.id == id) {
                match r {
                    Ok((file, bytes, freed)) => f.stage = BackupStage::Done { file, bytes, freed },
                    Err(e) => (f.stage, f.problem) = (BackupStage::Ready, Some(if e == "cancelled" { "Stopped. Nothing was saved".into() } else { e })),
                }
                if elsewhere {
                    let done = matches!(f.stage, BackupStage::Done { .. });
                    let text = if done { format!("{name} is backed up.") } else { format!("{name} was not backed up: {}", f.problem.clone().unwrap_or_default()) };
                    s.said = done.then(|| text.clone());
                    s.notice = Some(text);
                }
            }
            refresh(s);
        }
        Msg::Archiving(id, step) => if let Some(f) = s.backup.form.as_mut().filter(|f| f.id == id) { f.step = Some(step) },
        Msg::Archived(id, r, to) => {
            s.busy.remove(&id);
            let name = s.apps.iter().find(|a| a.id == id).map_or(id.clone(), |a| a.name.clone());
            match r {
                Ok(d) => {
                    if s.settings.backups.is_empty() && usual(&to) {
                        choose(s, Change::Backups(to));
                    }
                    s.backup.form = None;
                    s.scans.remove(&id);
                    let mut text = format!("{name} is archived in {}.", d.what.file);
                    match &d.left {
                        Some(l) => text += &format!(" {l}."),
                        None if cfg!(windows) && matches!(d.what.host, HostId::Wsl(_)) => text += " Windows does not see the space that is free now until the disk of WSL is compacted.",
                        None => {}
                    }
                    // Only away from what is gone: the person may be busy elsewhere.
                    if s.page == DETAIL && s.apps.get(s.sel).is_some_and(|a| a.id == id) || s.apps.len() < 2 {
                        (s.page, s.filter, s.only) = (1, crate::ui::archive::FILTER, None);
                    }
                    s.said = Some(format!("{name} is archived."));
                    s.notice = Some(text);
                }
                Err(e) => {
                    let e = if e == "cancelled" { "Stopped. The project is as it was".into() } else { e };
                    if let Some(f) = s.backup.form.as_mut().filter(|f| f.id == id) {
                        (f.stage, f.step, f.problem) = (BackupStage::Ready, None, Some(e.clone()));
                    }
                    if s.page != DETAIL || s.apps.get(s.sel).is_none_or(|a| a.id != id) {
                        s.notice = Some(format!("{name} was not archived: {e}"));
                    }
                }
            }
            look_at_archives(s, true);
            refresh(s);
        }
        Msg::Archives(r) => {
            s.backup.looking = false;
            // Said once, when UanOps opens. The list says it from then on. One that somebody holds may still turn out to be cut
            // off, and another message is not pushed aside, so then it is looked at again.
            if !s.backup.told && let Ok(all) = &r {
                match all.iter().find(|(_, how)| matches!(how, archive::State::PutBack | archive::State::Finish)) {
                    Some((a, _)) if s.notice.is_none() => {
                        s.notice = Some(format!("Archiving {} was cut off. See Archived on Projects for how to go on.", a.name));
                        s.backup.told = true;
                    }
                    Some(_) => {}
                    None => s.backup.told = !all.iter().any(|(_, how)| matches!(how, archive::State::Working)),
                }
                if !s.backup.told && s.notice.is_none() {
                    look_again(s, CRASH_CHECK);
                }
            }
            s.backup.archives = Some(r);
        }
        Msg::Watched => look_again(s, Duration::ZERO),
        Msg::Settled(r) => {
            s.backup.settling = None;
            s.notice = r.err().map(|e| capital(&e));
            look_at_archives(s, true);
            refresh(s);
        }
        Msg::BackupRead(file, r) => if let Some(f) = &mut s.backup.restore {
            f.busy = None;
            // Another file was typed meanwhile.
            if f.file.text.trim() != file {
                return;
            }
            match r {
                Ok(read) => {
                    let (a, to) = *read;
                    if f.to.text.trim().is_empty() { f.to = TextEdit::new(&to); }
                    f.about = Some(a);
                }
                Err(e) => f.problem = Some(stopped(e)),
            }
        },
        Msg::Unpacked(r) => {
            let Some(f) = &mut s.backup.restore else { return };
            f.busy = None;
            match r {
                Ok(u) if u.starts.is_empty() => {
                    f.asks = Some(*u);
                    f.trust = true;
                    keep_restored(s);
                }
                Ok(u) => (f.asks, f.trust) = (Some(*u), false),
                Err(e) => f.problem = Some(stopped(e)),
            }
        }
        Msg::Discarded(r) => if let Some(f) = &mut s.backup.restore {
            f.busy = None;
            match r {
                Ok(()) => (f.asks, f.problem) = (None, Some("Nothing was restored.".into())),
                Err(e) => f.problem = Some(format!("It could not be deleted: {e}")),
            }
        },
        Msg::Restored(Err(e)) => if let Some(f) = &mut s.backup.restore { (f.busy, f.problem) = (None, Some(e)) },
        Msg::Restored(Ok(b)) => {
            s.add = Default::default();
            s.add.asked = true;
            (s.backup.restore, s.fresh) = (None, vec![b.id.clone()]);
            (s.page, s.filter, s.only, s.select) = (1, 0, None, Some(b.id.clone()));
            s.backup.back = Some(b);
            look_at_archives(s, true);
            refresh(s);
        }
        Msg::Linked(id, r) => {
            match r {
                Ok(()) => s.deploys.linking = None,
                Err(e) => if let Some(l) = s.deploys.linking.as_mut().filter(|l| l.id == id) { (l.busy, l.problem) = (false, Some(e)); },
            }
            if s.open.id == id { read_details(s); }
        }
        Msg::Deployments(id, all) => {
            s.deploys.loading.remove(&id);
            s.deploys.lists.insert(id, all);
        }
        Msg::Deployed(id, r) => {
            s.deploys.now.remove(&id);
            let name = s.apps.iter().find(|a| a.id == id).map_or(id.clone(), |a| a.name.clone());
            match r {
                Ok(url) => {
                    s.said = Some(format!("{name} is online at {url}"));
                    s.notice = s.said.clone();
                }
                Err(e) => s.notice = Some(format!("Could not deploy {name}: {e}")),
            }
            // Asked for again when its tab is looked at.
            s.deploys.lists.remove(&id);
        }
        Msg::Committed => {
            s.open.message.clear();
            // What was left out stays out.
            s.open.ticks.retain(|_, on| !*on);
        }
        Msg::Branched => s.open.branch.clear(),
        Msg::Checks(id, found) => {
            let look = s.open.id == id && s.open.styles.is_none() && found.as_ref().is_ok_and(|c| c.no_lint.is_some());
            s.patching.checks = Some((id, found));
            if look {
                s.open.styles = Some(Vec::new());
                find_styles(s);
            }
        }
        Msg::Styles(id, all) => if s.open.id == id { s.open.styles = Some(all) },
        Msg::Lint(id, asked, r) => {
            if asked {
                s.busy.remove(&id);
            }
            match r {
                // What was found before stays when a rule could not be changed.
                Err(e) if asked && s.open.lint.as_ref().is_some_and(|l| l.is_ok()) => s.notice = Some(format!("Could not check again: {e}")),
                r => if s.open.id == id { s.open.lint = Some(r) },
            }
            if asked {
                refresh(s);
            }
        }
        Msg::Linted(id, r) => {
            s.busy.remove(&id);
            match r {
                Ok(p) => if let Some(first) = s.patching.past.get_mut(&id).and_then(|l| l.first_mut()) { *first = p },
                Err(e) => s.notice = Some(format!("Could not check again: {e}")),
            }
        }
        // Saved halfway by what this window is doing right now. What was there before stays on screen until it is done.
        Msg::Past(id, all) if s.busy.contains_key(&id) && all.first().is_some_and(|l| l.stage == patches::Stage::Begun) => {}
        Msg::Past(id, all) => {
            // Kept while the update waits, also when a hook refused the commit.
            if s.open.id == id && !all.first().is_some_and(|l| [patches::Stage::Applied, patches::Stage::Interrupted].contains(&l.stage)) {
                s.open.wording.clear();
                s.open.plain = false;
            }
            s.patching.past.insert(id, all);
        }
        Msg::Step(id, text) => {
            s.patching.steps.entry(id.clone()).or_default().push(Step::begin(&text));
            s.patching.now.insert(id, text);
        }
        Msg::StepEnded(id, result) => {
            if let Some(l) = s.patching.steps.get_mut(&id).and_then(|l| l.last_mut()) {
                l.result = result;
            }
        }
        Msg::Record(id, r) => if s.open.id == id { s.open.record = Some(r) },
        Msg::Patched(id, r) => {
            s.patching.now.remove(&id);
            let title = match s.busy.remove(&id) { Some(MENDING) => "Overrides not fixed", Some(LINTING) => "Biome is not set up", Some(REMOVING) => "Overrides not removed", _ => "Not updated" };
            match r {
                Ok(p) => {
                    s.patching.ticks.remove(&id);
                    s.needed.remove(&id);
                    s.patching.past.entry(id).or_default().insert(0, p);
                }
                Err(e) => {
                    s.patching.failed.insert(id, (title, capital(&e)));
                }
            }
            refresh(s);
        }
        Msg::Answers(all) => s.settings.rules.builds = all,
        Msg::Keeps => if let Some(l) = &mut s.link { l.keeps = true },
        Msg::Preparing(id) => {
            s.patching.failed.remove(&id);
            s.patching.reinstalled.remove(&id);
            s.patching.steps.remove(&id);
            s.busy.insert(id.clone(), "Updating");
            s.patching.now.insert(id, "Getting ready".into());
        }
        Msg::Prepared(id, why) => {
            s.patching.now.remove(&id);
            s.busy.remove(&id);
            s.patching.ticks.remove(&id);
            if let Some(why) = why {
                s.patching.failed.insert(id, ("Not updated", capital(&why)));
            }
            refresh(s);
        }
        Msg::Reinstalled(id, r) => {
            s.patching.now.remove(&id);
            let fresh = s.busy.remove(&id) == Some("Installing");
            let start = s.start_after.remove(&id);
            match r {
                Ok(r) => {
                    // Whoever cancelled the checks did not want to go on.
                    if let Some(what) = start.filter(|_| !r.cut) && let Some(i) = s.apps.iter().position(|a| a.id == id) {
                        act(s, i, what);
                    }
                    s.patching.reinstalled.insert(id, r);
                }
                Err(e) => {
                    // Started from another tab, where the panel with the reason is not on the screen.
                    if start.is_some() && let Some(a) = s.apps.iter().find(|a| a.id == id) {
                        s.notice = Some(format!("Could not install the packages of {}: {e}", a.name));
                    }
                    s.patching.failed.insert(id, (if fresh { "Not installed" } else { "Not reinstalled" }, capital(&e)));
                }
            }
            refresh(s);
        }
        Msg::Trying(id, n, all) => if let Some(x) = s.needed.get_mut(&id) { x.at = Some((n, all)) },
        Msg::Needed(id, r) => if let Some(x) = s.needed.get_mut(&id) {
            (x.at, x.answer, x.ticks) = (None, Some(r.map_err(|e| capital(&e))), Default::default());
        },
        Msg::Copies(all) => (s.copies.busy, s.copies.all) = (false, all),
        Msg::CopyTrouble(e) => s.copies.problem = e.map(|e| capital(&e)),
        Msg::Compared(file, r) => {
            s.copies.busy = false;
            match r {
                Ok(ch) => s.copies.ask = Some((file, ch)),
                Err(e) => s.notice = Some(capital(&e)),
            }
        }
        Msg::CopyBack(r) => {
            (s.copies.busy, s.copies.ask) = (false, None);
            match r {
                Ok((ch, now)) => {
                    (s.light, s.settings) = (now.light, now);
                    let mut said = match ch.back.len() { 1 => "Restored: 1 project is back in the list.".to_string(), n => format!("Restored: {n} projects are back in the list.") };
                    if !ch.enter.is_empty() { said += &format!(" To be entered again: {}.", ch.enter.join("; ")); }
                    s.notice = Some(said.clone());
                    s.said = Some(said);
                    refresh(s);
                }
                Err(e) => s.notice = Some(format!("Could not restore the copy: {e}")),
            }
        }
        // Closed or asked again meanwhile: then this is not the answer to it.
        Msg::Along(id, asked, r) => if let Some(x) = s.along.get_mut(&id).filter(|_| !asked.is_set()) {
            (x.busy, x.answer) = (false, Some(r.map_err(|e| capital(&e))));
        },
        Msg::Rescanned(id, scan) => {
            if s.along.get(&id).is_some_and(|x| matches!(&x.answer, Some(Ok(a)) if !x.busy && a.fingerprint != scan.fingerprint)) {
                s.along.remove(&id);
            }
            // The answers are about other files then.
            if s.needed.get(&id).is_some_and(|x| matches!(&x.answer, Some(Ok(c)) if x.at.is_none() && c.fingerprint != scan.fingerprint)) {
                s.needed.remove(&id);
            }
            s.scans.insert(id, Ok(scan));
        }
        Msg::Removed(id) => {
            s.scans.remove(&id);
            s.page = 1;
            refresh(s);
        }
        Msg::Found(r) => {
            s.add.busy = None;
            match r {
                Ok((Looked::One(f), category)) => s.add.fill(f, &category),
                Ok((Looked::Many(m), category)) => s.add.list(m, &category),
                Err(e) => s.add.problem = Some(e),
            }
        }
        Msg::Shell(id, r) => crate::ui::terminal::began(s, id, r),
        Msg::Ready(host, r) => if s.add.host == host {
            s.add.looking = false;
            match r {
                Ok(r) => {
                    if let (true, true, Some(f)) = (s.add.path.text.is_empty(), s.add.busy.is_none(), r.folders.first()) {
                        s.add.path = TextEdit::new(f);
                    }
                    s.add.ready = Some(r);
                }
                Err(e) => s.add.problem = Some(e),
            }
        },
        Msg::AddedAll(Err(e)) => (s.add.busy, s.add.problem) = (None, Some(e)),
        Msg::AddedAll(Ok(ids)) => {
            (s.page, s.filter, s.only) = (if s.apps.is_empty() { 0 } else { 1 }, 0, None);
            (s.add, s.fresh) = (Default::default(), ids);
            s.add.asked = true;
            refresh(s);
        }
        Msg::Added(Err(e)) => (s.add.busy, s.add.problem) = (None, Some(e)),
        Msg::Added(Ok(id)) => {
            s.add = Default::default();
            // The list on screen has it only after the next look; `Fleet` then selects it.
            s.add.asked = true;
            s.fresh = vec![id.clone()];
            (s.page, s.filter, s.only, s.select) = (1, 0, None, Some(id));
            refresh(s);
        }
    }
}

/// Puts what the scans found on the projects, and together by package.
pub fn tally(s: &mut State) {
    let mut all = Vec::new();
    for a in &mut s.apps {
        (a.critical, a.high, a.updates, a.risky, a.scan_problem) = (0, 0, 0, Vec::new(), None);
        let scan = match s.scans.get(&a.id) {
            None => continue,
            Some(Err(e)) => {
                a.scan_problem = Some(e.clone());
                continue;
            }
            Some(Ok(scan)) => scan,
        };
        if !scan.problems.is_empty() {
            a.scan_problem = Some(scan.problems.join("; "));
        }
        let blank;
        let p = match &a.project {
            Some(p) => p,
            // Sample projects are not registered anywhere.
            None => {
                blank = Project { id: a.id.clone(), name: a.name.clone(), path: a.path.clone(), port: a.port, category: String::new(), description: String::new(),
                    host: Default::default(), scripts: Default::default(), holds: Default::default(), gates: Default::default(), builds: Default::default(), build_rule: None, rules: Default::default(), github: None, autostart: false, restart_on_crash: false, pull_on_start: false, not_on_vercel: false, health_url: None, prepare: Default::default(), checking: Default::default(), false_alarms: Vec::new(), env: Default::default() };
                &blank
            }
        };
        for u in packages::updates(p, scan) {
            // A hold stops the update; it does not make a vulnerability go away.
            match u.severity {
                Some(Severity::Critical) => a.critical += 1,
                Some(_) => a.high += 1,
                None => {}
            }
            if u.severity >= Some(Severity::High) {
                a.risky.push(u.package.clone());
            }
            // What cannot be installed yet is not waiting for anyone.
            let late = patches::too_new(s.patching.past.get(&a.id).map_or(&[], |l| &l[..]), scan, p, &u).is_some();
            a.updates += (!u.held && !late) as u32;
            all.push(u);
        }
    }
    s.groups = packages::group(all);
    s.used = packages::used(s.apps.iter().filter_map(|a| Some((a.id.as_str(), s.scans.get(&a.id)?.as_ref().ok()?))));
    s.problems = packages::problems(s.apps.iter().filter_map(|a| Some((a.id.as_str(), s.scans.get(&a.id)?.as_ref().ok()?))));
}

/// Safe Chain was turned on or off, or its waiting time changed: the lists say so without another scan.
fn wait_again(s: &mut State) {
    let Some(link) = s.link.as_mut().filter(|_| s.scanning.is_none()) else { return };
    let mut todo = Vec::new();
    for a in s.apps.iter().filter(|a| !s.patching.now.contains_key(&a.id)) {
        let (Some(p), Some(Ok(scan))) = (&a.project, s.scans.get(&a.id)) else { continue };
        let p = Project { rules: s.settings.rules.clone(), ..p.clone() };
        let Some(by) = packages::impatient(&p, scan) else { continue };
        let asked = (scan.scanned_ms, by);
        // One that fails is not asked again and again.
        if link.waits.get(&a.id) != Some(&asked) {
            link.waits.insert(a.id.clone(), asked);
            todo.push(p);
        }
    }
    if todo.is_empty() {
        return;
    }
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let Ok(d) = store() else { return };
        for p in todo {
            if let Ok(Some(scan)) = hosts.get(&p.host).and_then(|h| packages::wait_again(h.as_ref(), &d, &p, &Cancel::default())) {
                post.send(Msg::Rescanned(p.id, scan));
            }
        }
    });
}

/// Opening Patches brings old scans up to date; scans that still hold cost next to nothing.
/// The scans UanOps makes by itself, when that was chosen.
fn scan_when_due(s: &mut State) {
    let known = s.scanning.is_none() && s.patching.now.is_empty() && !s.apps.is_empty() && !s.apps.iter().any(|a| a.checking);
    let Some(link) = s.link.as_mut().filter(|l| known && l.keeps && s.settings.scan_hours > 0) else { return };
    // One that keeps failing is not tried all the time.
    if link.scanned_itself.is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) {
        return;
    }
    let due: Vec<Project> = s.apps.iter().filter(|a| s.settings.is_due(s.scans.get(&a.id).and_then(|r| r.as_ref().ok()).map(|c| c.scanned_ms))).filter_map(|a| a.project.clone()).collect();
    if !due.is_empty() {
        link.scanned_itself = Some(Instant::now());
        let asked = link.asked_scans;
        scan_these(s, due, true);
        if let Some(l) = &mut s.link {
            l.asked_scans = asked;
        }
    }
}
fn scan_on_open(s: &mut State) {
    let open = [PATCHES, SECURITY, DEPENDENCIES].contains(&s.page) && !s.apps.is_empty();
    let Some(link) = &mut s.link else { return };
    let opened = open && !link.on_patches;
    link.on_patches = open;
    if opened && link.asked_scans.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
        scan(s, false);
    }
}

pub fn scan(s: &mut State, force: bool) {
    let projects = s.apps.iter().filter_map(|a| a.project.clone()).collect();
    scan_these(s, projects, force);
}
pub fn scan_one(s: &mut State, i: usize) {
    let asked = s.link.as_ref().and_then(|l| l.asked_scans);
    let projects = s.apps[i].project.clone().into_iter().collect();
    scan_these(s, projects, true);
    // The others still want theirs when Patches is opened.
    if let Some(l) = &mut s.link {
        l.asked_scans = asked;
    }
}
/// Has one tool look at these projects. What it found replaces what it had found before; where it fails, that stays.
pub fn scan_tool(s: &mut State, picked: &[usize], tool: &'static About) {
    let projects: Vec<Project> = picked.iter().filter_map(|i| s.apps.get(*i)?.project.clone()).collect();
    let Some(link) = s.link.as_ref().filter(|_| s.scanning.is_none() && !projects.is_empty()) else { return };
    (s.scanning, s.notice) = (Some((0, projects.len())), None);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let d = match store() {
            Ok(d) => d,
            Err(e) => {
                post.send(Msg::Notice(e));
                post.send(Msg::ScanEnd);
                return;
            }
        };
        let looked = uanops_core::status::parallel(&projects, 5, |p| {
            post.send(Msg::ScanBegun(p.id.clone()));
            let r = hosts.get(&p.host).and_then(|h| packages::scan_with(h.as_ref(), &d, p, tool.id, &Cancel::default()));
            let said = r.as_ref().map_err(String::clone).and_then(|scan| match scan.failed(tool) {
                Some(why) => Err(why.to_string()),
                None => Ok((crate::ui::safety::found(scan, &p.false_alarms, tool), scan.found_in(tool.name))),
            });
            // An answer that did not come leaves the last one on the screen.
            post.send(r.map_or_else(|_| Msg::ScanKept(p.id.clone()), |scan| Msg::Scanned(p.id.clone(), Ok(scan))));
            said
        });
        post.send(sum_up(tool.name, &projects, looked));
        post.send(Msg::ScanEnd);
    });
}
fn sum_up(tool: &str, projects: &[Project], looked: Vec<Result<(String, usize), String>>) -> Msg {
    if let ([p], [r]) = (projects, &looked[..]) {
        return match r {
            Ok((found, _)) => Msg::Checked(format!("{} is checked: {found}", p.name), Some(p.id.clone())),
            Err(e) => Msg::Notice(e.clone()),
        };
    }
    let hit = looked.iter().flatten().filter(|(_, n)| *n > 0).count();
    let bad: Vec<(&str, &String)> = projects.iter().zip(&looked).filter_map(|(p, r)| Some((p.name.as_str(), r.as_ref().err()?))).collect();
    let said = format!("{} projects are checked: vulnerable packages in {hit}", looked.len() - bad.len());
    match bad.first() {
        None => Msg::Checked(said, None),
        Some((name, why)) => Msg::Notice(format!("{said}. {tool} gave no answer for {}, such as {name}: {why}", bad.len())),
    }
}
fn scan_these(s: &mut State, projects: Vec<Project>, force: bool) {
    // A tool that is being replaced cannot look. Its end starts a scan.
    if tools::all().any(|t| s.busy.contains_key(t.id)) {
        return;
    }
    let Some(link) = s.link.as_mut().filter(|_| s.scanning.is_none() && !projects.is_empty()) else { return };
    link.asked_scans = Some(Instant::now());
    s.scanning = Some((0, projects.len()));
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        match store() {
            Ok(d) => packages::scan_all(&hosts, &d, &projects, force, &Cancel::default(), &|p| {
                post.send(Msg::ScanBegun(p.id.clone()));
            }, &|p, r| {
                post.send(Msg::Scanned(p.id.clone(), r));
            }),
            Err(e) => {
                post.send(Msg::Notice(e));
            }
        }
        post.send(Msg::ScanEnd);
    });
}

pub fn set(s: &mut State, i: usize, what: Setting) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let (post, refresh, id) = (link.post.clone(), link.refresh.clone(), a.id.clone());
    s.notice = None;
    std::thread::spawn(move || {
        if let Err(e) = store().and_then(|d| control::set(&d, &id, &what)) {
            post.send(Msg::Notice(format!("Could not save the setting: {e}")));
        }
        let _ = refresh.send(0);
    });
}

/// Allows or refuses the install script of a package, or with None has it asked again.
pub fn answer(s: &mut State, i: usize, name: &str, allow: Option<bool>, everywhere: bool) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let (post, refresh, id, name) = (link.post.clone(), link.refresh.clone(), a.id.clone(), name.to_string());
    s.notice = None;
    std::thread::spawn(move || {
        match store().and_then(|d| { uanops_core::builds::answer(&d, &id, &name, allow, everywhere)?; d.load_settings() }) {
            Ok(now) => post.send(Msg::Answers(now.rules.builds)),
            Err(e) => post.send(Msg::Notice(format!("Could not save the answer: {e}"))),
        };
        let _ = refresh.send(0);
    });
}

/// Saves the variable typed on a project's Settings, and empties the field.
pub fn add_variable(s: &mut State, i: usize) {
    match Setting::env(&s.variable.text) {
        Ok(v) => {
            set(s, i, v);
            s.variable.clear();
        }
        Err(e) => s.notice = Some(format!("Could not add the variable: {e}")),
    }
}

/// The log is read only while it is on screen: on its project's page, or on Logs.
fn follow_open_project(s: &mut State) {
    let page = s.page == DETAIL;
    let deploys = page && s.tab == crate::ui::project::DEPLOYS && s.apps.get(s.sel).is_some_and(|a| crate::ui::deploys::linked(s, &a.id).is_some());
    if deploys && !s.deploys.lists.contains_key(&s.apps[s.sel].id) {
        deployments(s, s.sel);
    }
    let open = if page { s.apps.get(s.sel) } else if s.page == LOGS { s.apps.iter().find(|a| s.logs.project.as_ref() == Some(&a.id)) } else { None };
    let (tab, chosen, now) = (s.tab, open.map(|a| log_shown(s, &a.id)), &s.patching.now);
    // Overview shows the server, whatever goes on.
    let of_update = |id: &String| match tab { 0 => false, OUTPUT => chosen == Some(Log::Update), _ => now.contains_key(id) };
    let Some(link) = &mut s.link else { return };
    let log = |id: &String| if deploys { vercel::log_id(id) } else if page && of_update(id) { patches::log_id(id) } else { id.clone() };
    let want = open.map(|a| (a.id.clone(), log(&a.id), page));
    if link.following != want {
        let other = link.following.as_ref().map(|f| (&f.0, f.2)) != want.as_ref().map(|w| (&w.0, w.2));
        link.following = want.clone();
        let _ = link.follow.send(open.and_then(|a| a.project.clone()).zip(want.map(|w| w.1)));
        if !other || !page {
            return;
        }
        if let Some(p) = open.and_then(|a| a.project.clone()) {
            s.deploys.lists.remove(&p.id);
            open_page(s, &p);
            read_details(s);
        }
    }
}

pub fn refresh(s: &mut State) {
    if let Some(l) = &s.link {
        s.presses += 1;
        s.refreshing = l.refresh.send(s.presses).is_ok();
    }
}

/// Starts, stops or restarts a project on its own thread, so one slow stop holds up nothing else.
pub fn act(s: &mut State, i: usize, what: Action) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    let (doing, verb) = match what {
        Action::Start => ("Starting", "start"),
        Action::StartProduction => ("Starting", "start"),
        Action::Stop => ("Stopping", "stop"),
        Action::Restart => ("Restarting", "restart"),
    };
    s.busy.insert(p.id.clone(), doing);
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let problem = store().and_then(|d| control::act(&hosts, &d, &p, what)).err();
        if problem.as_deref() == Some(control::BARE) {
            post.send(Msg::Bare(p.id.clone(), what));
        }
        let problem = problem.map(|e| format!("Could not {verb} {}: {e}", p.name));
        post.send(Msg::Acted(p.id, problem));
    });
}

/// Installs the packages of the project that did not start for want of them, then starts it.
pub fn install_and_start(s: &mut State) {
    let Some((id, what)) = s.bare.take() else { return };
    s.notice = None;
    let Some(i) = s.apps.iter().position(|a| a.id == id && !s.busy.contains_key(&a.id)) else { return };
    // First, as it also says how to call it.
    s.start_after.insert(id, what);
    reinstall(s, i);
}
/// Stops telling of a server that ended by itself.
pub fn dismiss_crash(s: &mut State, i: usize) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let problem = store().and_then(|d| control::dismiss_crash(&hosts, &d, &p)).err().map(|e| format!("Could not dismiss that: {e}"));
        post.send(Msg::Acted(p.id, problem));
    });
}

/// Brings in the projects registered inside a distro. `trusted` are those left out before that the person agreed to.
pub fn add_from_distro(s: &mut State, distro: String, trusted: Vec<Waiting>) {
    let Some(link) = s.link.as_ref().filter(|_| !s.busy.contains_key(&distro)) else { return };
    s.busy.insert(distro.clone(), "Connecting");
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let done = store().and_then(|d| control::add_from_distro(&hosts, &d, &distro, &control::Trust::Shown(&trusted)));
        post.send(Msg::Copied(distro, done.map(|d| d.waiting)));
    });
}

type Statuses = Vec<Result<Status, String>>;

fn fleet(r: &Registry, statuses: Option<&Statuses>) -> Fleet {
    let mut cats = r.categories.clone();
    cats.retain(|c| r.projects.iter().any(|p| p.category == *c));
    let apps = r.projects.iter().enumerate().map(|(i, p)| app(p, &mut cats, statuses.map(|s| &s[i]))).collect();
    Fleet { cats, apps }
}

fn uptime(ms: u64) -> String {
    let m = ms / 60_000;
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, 0) => "Under 1m".into(),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

fn app(p: &Project, cats: &mut Vec<String>, status: Option<&Result<Status, String>>) -> App {
    let cat = cats.iter().position(|c| *c == p.category).unwrap_or_else(|| {
        cats.push(p.category.clone());
        cats.len() - 1
    });
    let mut a = App {
        id: p.id.clone(), name: p.name.clone(), path: p.path.clone(), host: p.host.to_string(), cat, port: p.port,
        holds: p.holds.len() as u32, scripts: p.scripts.clone().into_iter().collect(), project: Some(p.clone()), ..App::default()
    };
    match status {
        None => a.checking = true,
        Some(Err(e)) => a.problem = Some(e.clone()),
        Some(Ok(s)) => {
            a.on = s.port_open;
            if let Some(v) = &s.service {
                if v.alive {
                    a.pid = v.pid;
                    (a.ours, a.on) = (true, true);
                    (a.up, a.up_ms, a.mem) = (uptime(v.uptime_ms), v.uptime_ms, (v.memory_kb / 1024) as u32);
                    a.production = v.production;
                    a.starting = !s.port_open && v.uptime_ms < if v.production { SLOW_BUILD_MS } else { SLOW_START_MS };
                    a.silent = !s.port_open && !a.starting;
                } else if !v.stopped && !s.port_open {
                    a.crashed = Some(crate::ui::Crash { code: v.exit, started: uptime(v.uptime_ms).to_lowercase() });
                }
            }
            match &s.git {
                Some(g) => {
                    a.branch = g.branch.clone().unwrap_or_else(|| "Detached".into());
                    (a.changed, a.ahead, a.behind) = (g.changed, g.ahead.unwrap_or(0), g.behind.unwrap_or(0));
                }
                None => a.branch = "No git".into(),
            }
        }
    }
    a
}

/// Starts the page of another project with empty fields.
pub fn open_page(s: &mut State, p: &Project) {
    s.open = Default::default();
    s.open.id = p.id.clone();
    s.open.health = TextEdit::new(p.health_url.clone().unwrap_or_default());
    let script = |k: &str| TextEdit::new(p.scripts.get(k).cloned().unwrap_or_default());
    let f = &mut s.open.form;
    (f.name, f.category, f.port) = (TextEdit::new(p.name.clone()), TextEdit::new(p.category.clone()), TextEdit::new(p.port.to_string()));
    (f.dev, f.build, f.description) = (script("dev"), script("build"), TextEdit::new(p.description.clone()));
}

/// Reads the open project again: when it is opened, and after every look at the fleet.
fn read_details(s: &State) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(s.sel).filter(|a| s.page == DETAIL && a.id == s.open.id)) else { return };
    let Some(p) = a.project.clone() else { return };
    let (post, hosts, pid) = (link.post.clone(), link.hosts.clone(), a.ours.then_some(a.pid));
    if s.tab == crate::ui::project::LINT || matches!(s.open.lint, None | Some(Ok(None))) {
        find_lint(s);
    }
    std::thread::spawn(move || {
        post.send(Msg::Veil(p.id.clone(), hosts.get(&p.host).and_then(|h| Veil::of(h.as_ref(), &p))));
        let d = hosts.get(&p.host).and_then(|h| project::details(h.as_ref(), &p, pid));
        post.send(Msg::Details(p.id.clone(), Box::new(d)));
        if let Ok(h) = hosts.get(&p.host) {
            post.send(Msg::Checks(p.id.clone(), patches::checks(h.as_ref(), &p)));
            if let Ok(all) = store().and_then(|d| patches::history(h.as_ref(), &d, &p)) {
                post.send(Msg::Past(p.id.clone(), all));
            }
        }
        post.send(Msg::Record(p.id.clone(), store().and_then(|d| uanops_core::record::history(&d, &p.id))));
    });
}

/// Installs the updates in each project and checks it, two projects at a time.
pub fn patch(s: &mut State, jobs: Vec<(Project, Vec<packages::Update>)>) {
    let Some(link) = &s.link else { return };
    if s.patching.now.is_empty() || s.patching.cancel.is_set() {
        s.patching.cancel = Cancel::default();
    }
    s.notice = None;
    for (p, _) in &jobs {
        s.patching.failed.remove(&p.id);
        s.patching.reinstalled.remove(&p.id);
        s.patching.steps.remove(&p.id);
        s.patching.now.insert(p.id.clone(), "Waiting for its turn".into());
        s.busy.insert(p.id.clone(), "Updating");
    }
    let (post, hosts, cancel) = (link.post.clone(), link.hosts.clone(), s.patching.cancel.clone());
    std::thread::spawn(move || {
        let d = match store() {
            Ok(d) => d,
            Err(e) => {
                for (p, _) in jobs {
                    post.send(Msg::Patched(p.id, Err(e.clone())));
                }
                return;
            }
        };
        patches::apply_all(&hosts, &d, &jobs, &cancel, &|p, t| {
            post.send(match t {
                patches::Said::Step(t) => Msg::Step(p.id.clone(), t.into()),
                patches::Said::Result(t) => Msg::StepEnded(p.id.clone(), t.into()),
            });
        }, &|p, r| {
            if let Some(scan) = d.load_scan(&p.id).filter(|_| r.is_ok()) {
                post.send(Msg::Rescanned(p.id.clone(), scan));
            }
            post.send(Msg::Patched(p.id.clone(), r));
        });
    });
}
/// What is said of a project whose overrides are being fixed.
pub const MENDING: &str = "Fixing overrides";

/// What is said while a linter is set up, and while it looks again.
pub const LINTING: &str = "Setting up Biome";
pub const LOOKING: &str = "Checking again";

/// Has a tool fix the overrides it can, of one rule or of all.
pub fn mend(s: &mut State, i: usize, tool: &'static About, rule: Option<String>) {
    alone(s, i, MENDING, move |host, d, p, cancel, tell| patches::mend(host, d, p, tool.id, rule.as_deref(), cancel, tell));
}
/// What is said while overrides are taken out.
pub const REMOVING: &str = "Removing overrides";
pub fn drop_overrides(s: &mut State, i: usize, keys: Vec<String>) {
    alone(s, i, REMOVING, move |host, d, p, cancel, tell| patches::drop_overrides(host, d, p, &keys, cancel, tell));
}
/// Makes the copy of the day, also of a day that begins while UanOps is open.
fn keep_copies(post: &Post) {
    loop {
        if let Ok(d) = store() {
            match uanops_core::copies::daily(&d, uanops_core::packages::now_ms(), wake::offset_ms()) {
                Ok(false) => {}
                Ok(true) => { post.send(Msg::CopyTrouble(None)); }
                Err(e) => { post.send(Msg::CopyTrouble(Some(e))); }
            }
            if !post.send(Msg::Copies(uanops_core::copies::list(&d).unwrap_or_default())) {
                return;
            }
        }
        std::thread::sleep(Duration::from_secs(60));
    }
}
fn with_copies(s: &mut State, work: impl FnOnce(&JsonStore) -> Msg + Send + 'static) {
    let Some(link) = s.link.as_ref().filter(|_| !s.copies.busy) else { return };
    let post = link.post.clone();
    (s.copies.busy, s.notice) = (true, None);
    std::thread::spawn(move || match store() {
        Ok(d) => {
            post.send(work(&d));
            post.send(Msg::Copies(uanops_core::copies::list(&d).unwrap_or_default()));
        }
        Err(e) => { post.send(Msg::CopyTrouble(Some(e))); post.send(Msg::Copies(Vec::new())); }
    });
}
pub fn make_copy(s: &mut State) {
    with_copies(s, |d| Msg::CopyTrouble(uanops_core::copies::make(d, uanops_core::packages::now_ms()).err()));
}
/// Shows what restoring it would do, or closes that.
pub fn compare_copy(s: &mut State, file: &str) {
    if s.copies.ask.take().is_some_and(|(f, _)| f == file) {
        return;
    }
    let file = file.to_string();
    with_copies(s, move |d| Msg::Compared(file.clone(), uanops_core::copies::compare(d, &file)));
}
pub fn restore_copy(s: &mut State, file: &str) {
    let file = file.to_string();
    with_copies(s, move |d| {
        let _one = SETTINGS.lock().unwrap();
        Msg::CopyBack(uanops_core::copies::restore(d, &file, uanops_core::packages::now_ms()).and_then(|ch| Ok((ch, d.load_settings()?))))
    });
}
pub fn show_copies(s: &mut State) {
    s.notice = data_dir().and_then(|d| uanops_core::copies::folder(&d)).and_then(|f| crate::launch::reveal(&f)).err();
}
/// Looks at what comes along with the ticked updates. On a copy, so whatever else happens to the project can go on.
pub fn comes_along(s: &mut State, i: usize) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| s.along.get(&p.id).is_none_or(|x| !x.busy)) else { return };
    let (updates, cancel) = (crate::ui::patch::chosen(s, a), Cancel::default());
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    s.along.insert(p.id.clone(), crate::ui::along::Looked { busy: true, answer: None, cancel: cancel.clone() });
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| uanops_core::along::look(h.as_ref(), &p, &updates, &cancel));
        post.send(Msg::Along(p.id, cancel, r));
    });
}
/// Finds out which overrides are still needed. On copies, so whatever else happens to the project can go on.
pub fn try_overrides(s: &mut State, i: usize) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    if s.needed.get(&p.id).is_some_and(|x| x.at.is_some()) {
        return;
    }
    let cancel = Cancel::default();
    s.needed.insert(p.id.clone(), crate::ui::needed::Tried { at: Some((0, 0)), cancel: cancel.clone(), ..Default::default() });
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| uanops_core::needed::check(h.as_ref(), &p, &cancel, &|n, all| { post.send(Msg::Trying(p.id.clone(), n, all)); }));
        post.send(Msg::Needed(p.id, r));
    });
}
/// Sets up Biome, with these settings or its own.
pub fn lint(s: &mut State, i: usize, style: Option<String>) {
    alone(s, i, LINTING, move |host, d, p, cancel, tell| patches::lint(host, d, p, style.as_deref(), cancel, tell));
}
/// Changes one project like an update does, when it is its turn.
fn alone(s: &mut State, i: usize, word: &'static str, work: impl FnOnce(&dyn Host, &JsonStore, &Project, &Cancel, &dyn Fn(patches::Said)) -> Result<Patch, String> + Send + 'static) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    if s.patching.now.is_empty() || s.patching.cancel.is_set() {
        s.patching.cancel = Cancel::default();
    }
    s.notice = None;
    s.patching.failed.remove(&p.id);
    s.patching.steps.remove(&p.id);
    s.patching.reinstalled.remove(&p.id);
    s.patching.now.insert(p.id.clone(), "Waiting for its turn".into());
    s.busy.insert(p.id.clone(), word);
    let (post, hosts, cancel) = (link.post.clone(), link.hosts.clone(), s.patching.cancel.clone());
    std::thread::spawn(move || {
        if !turn(&cancel) {
            post.send(Msg::Patched(p.id, Err("cancelled".into())));
            return;
        }
        let r = || -> Result<Patch, String> {
            let (host, d) = (hosts.get(&p.host)?, store()?);
            let r = work(host.as_ref(), &d, &p, &cancel, &|t| {
                post.send(match t {
                    patches::Said::Step(t) => Msg::Step(p.id.clone(), t.into()),
                    patches::Said::Result(t) => Msg::StepEnded(p.id.clone(), t.into()),
                });
            });
            if let Some(scan) = d.load_scan(&p.id) {
                post.send(Msg::Rescanned(p.id.clone(), scan));
            }
            r
        }();
        *TURNS.0.lock().unwrap() += 1;
        TURNS.1.notify_one();
        post.send(Msg::Patched(p.id, r));
    });
}
/// Has Biome look again, with a rule as a warning or off if one is given.
pub fn lint_again(s: &mut State, i: usize, rule: Option<(String, bool)>) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    s.notice = None;
    s.busy.insert(p.id.clone(), LOOKING);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    if s.patching.waiting(&p.id).is_none_or(|w| w.linted.is_none()) {
        std::thread::spawn(move || {
            let r = || patches::lint_now(hosts.get(&p.host)?.as_ref(), &store()?, &p, rule.as_ref().map(|r| (r.0.as_str(), r.1)), &Cancel::default());
            let r = r();
            post.send(Msg::Lint(p.id, true, r));
        });
        return;
    }
    std::thread::spawn(move || {
        let r = || -> Result<Patch, String> { patches::lint_again(hosts.get(&p.host)?.as_ref(), &store()?, &p, rule.as_ref().map(|r| (r.0.as_str(), r.1)), &Cancel::default()) }();
        post.send(Msg::Linted(p.id, r));
    });
}
/// Has the linter of the open project look, if UanOps can read what it says. Not while its packages may be half installed.
pub fn find_lint(s: &State) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(s.sel).filter(|a| a.id == s.open.id && !s.busy.contains_key(&a.id))) else { return };
    let Some(p) = a.project.clone() else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    // One at a time: it can take longer than the time to the next look.
    static UNDER_WAY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    if !UNDER_WAY.lock().unwrap_or_else(|e| e.into_inner()).insert(p.id.clone()) {
        return;
    }
    std::thread::spawn(move || {
        let r = || patches::lint_now(hosts.get(&p.host)?.as_ref(), &store()?, &p, None, &Cancel::default());
        let r = r();
        UNDER_WAY.lock().unwrap_or_else(|e| e.into_inner()).remove(&p.id);
        post.send(Msg::Lint(p.id, false, r));
    });
}
/// Looks for settings of Biome that other projects use.
fn find_styles(s: &State) {
    let Some(link) = &s.link else { return };
    let (post, hosts, id) = (link.post.clone(), link.hosts.clone(), s.open.id.clone());
    let all: Vec<Project> = s.apps.iter().filter_map(|a| a.project.clone()).collect();
    std::thread::spawn(move || post.send(Msg::Styles(id.clone(), uanops_core::lint::styles(&hosts, &all, &id))));
}
/// Opens a file of a project at a line.
pub fn show_line(s: &mut State, i: usize, file: String, line: u32) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    let (post, editor) = (link.post.clone(), s.settings.editor);
    std::thread::spawn(move || if let Err(e) = crate::launch::at(&p, &file, line, editor) { post.send(Msg::Notice(capital(&e))); });
}
/// Reads what was changed in the open project.
pub fn read_record(s: &State) {
    let (Some(link), id) = (&s.link, s.open.id.clone()) else { return };
    let post = link.post.clone();
    std::thread::spawn(move || {
        let r = store().and_then(|d| uanops_core::record::history(&d, &id));
        post.send(Msg::Record(id, r));
    });
}
/// Shows the file with that record in the file manager.
pub fn show_record(s: &mut State, tool: &'static About) {
    let shown = uanops_core::store::data_dir().map(|d| JsonStore::new(d).record(tool.id, &s.open.id)).and_then(|f| crate::launch::reveal(f.parent().unwrap_or(&f)));
    s.notice = shown.err();
}

/// Waits until one more may install. False when it was cancelled first.
fn turn(cancel: &Cancel) -> bool {
    let mut free = TURNS.0.lock().unwrap();
    while *free == 0 && !cancel.is_set() {
        free = TURNS.1.wait_timeout(free, Duration::from_millis(300)).unwrap().0;
    }
    if cancel.is_set() {
        return false;
    }
    *free -= 1;
    true
}
/// Installs at the same time, however many are asked for. The rest wait.
static TURNS: (Mutex<usize>, Condvar) = (Mutex::new(2), Condvar::new());

pub fn reinstall(s: &mut State, i: usize) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    if s.patching.now.is_empty() || s.patching.cancel.is_set() {
        s.patching.cancel = Cancel::default();
    }
    s.patching.failed.remove(&p.id);
    s.patching.steps.remove(&p.id);
    s.patching.reinstalled.remove(&p.id);
    s.patching.now.insert(p.id.clone(), "Waiting for its turn".into());
    let bare = s.scans.get(&p.id).and_then(|r| r.as_ref().ok()).is_some_and(|c| c.bare) || s.start_after.contains_key(&p.id);
    s.busy.insert(p.id.clone(), if bare { "Installing" } else { "Reinstalling" });
    // The scan before it could not ask everything.
    let anew = a.scan_problem.is_some();
    let (post, hosts, cancel) = (link.post.clone(), link.hosts.clone(), s.patching.cancel.clone());
    std::thread::spawn(move || {
        if !turn(&cancel) {
            post.send(Msg::Reinstalled(p.id, Err("cancelled".into())));
            return;
        }
        let r = || -> Result<patches::Reinstalled, String> {
            let (host, d) = (hosts.get(&p.host)?, store()?);
            let r = patches::reinstall(host.as_ref(), &d, &p, &cancel, &|t| {
                post.send(match t {
                    patches::Said::Step(t) => Msg::Step(p.id.clone(), t.into()),
                    patches::Said::Result(t) => Msg::StepEnded(p.id.clone(), t.into()),
                });
            });
            // After a failure too: it may have installed some of them.
            if let Ok(scan) = packages::scan_saved(host.as_ref(), &d, &p, anew && r.is_ok(), &Cancel::default()) {
                post.send(Msg::Rescanned(p.id.clone(), scan));
            }
            r
        }();
        *TURNS.0.lock().unwrap() += 1;
        TURNS.1.notify_one();
        post.send(Msg::Reinstalled(p.id, r));
    });
}
/// What is being installed is put back; nothing else is begun.
pub fn stop_patching(s: &mut State) {
    s.patching.cancel.cancel();
    if let Some(l) = &s.link {
        l.unattended.lock().unwrap().cancel();
    }
    s.patching.now.values_mut().for_each(|t| *t = "Cancelling".into());
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Undo,
    Commit,
    Push,
    PullRequest,
}
/// Commits the listed updates one after another; projects can share a repository. Each says which update was on the list.
pub fn commit_listed(s: &mut State, jobs: Vec<(String, u64)>, words: Wording, push: bool) {
    let Some(link) = &s.link else { return };
    let jobs: Vec<(Project, u64)> = jobs.into_iter().filter(|(id, _)| !s.busy.contains_key(id)).filter_map(|(id, at)| Some((s.apps.iter().find(|a| a.id == id)?.project.clone()?, at))).collect();
    if jobs.is_empty() {
        return;
    }
    s.busy.extend(jobs.iter().map(|(p, _)| (p.id.clone(), "Waiting")));
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let mut wrong = Vec::new();
        for (p, at) in &jobs {
            post.send(Msg::Doing(p.id.clone(), if push { "Pushing" } else { "Committing" }));
            let done = || -> Result<(), String> {
                let d = store()?;
                let r = hosts.get(&p.host).and_then(|h| patches::commit_listed(h.as_ref(), &d, p, *at, &words, push));
                if let Ok(all) = patches::stored(&d, &p.id) {
                    post.send(Msg::Past(p.id.clone(), all));
                }
                r
            }();
            wrong.extend(done.err().map(|e| (p.name.clone(), e)));
            post.send(Msg::Acted(p.id.clone(), None));
        }
        let text = patches::told_listed(jobs.len(), &wrong, push);
        post.send(if wrong.is_empty() { Msg::Said(text) } else { Msg::Notice(text) });
    });
}
pub fn finish(s: &mut State, i: usize, how: Finish) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    let (doing, verb) = match how {
        Finish::Undo => ("Undoing", "undo the update"),
        Finish::Commit => ("Committing", "commit"),
        Finish::Push => ("Pushing", "commit and push"),
        Finish::PullRequest => ("Opening", "open a pull request"),
    };
    // Only the open page has a field for it.
    let words = if s.open.id == p.id { Wording { own: s.open.wording.text.clone(), plain: s.open.plain } } else { Wording::default() };
    s.busy.insert(p.id.clone(), doing);
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let done = || -> Result<(), String> {
            let (h, d) = (hosts.get(&p.host)?, store()?);
            let r = match how {
                Finish::Undo => patches::undo(h.as_ref(), &d, &p).map(|kept| if let Some(k) = kept {
                    post.send(Msg::Said(k));
                }),
                Finish::Commit => patches::commit(h.as_ref(), &d, &p, &words),
                Finish::Push => patches::commit(h.as_ref(), &d, &p, &words).and_then(|_| match project::push(h.as_ref(), &d, &p, &[]).map_err(|e| format!("it is committed, but the push failed: {e}"))? {
                    Pushed::Done => { post.send(Msg::Leaks(p.id.clone(), Vec::new())); Ok(()) }
                    Pushed::Held(l) => {
                        let e = format!("it is committed. {}\nThe Git tab says what to do.", leaks::says(&l));
                        post.send(Msg::Leaks(p.id.clone(), l));
                        Err(e)
                    }
                }),
                Finish::PullRequest => patches::pull_request(h.as_ref(), &d, &p, &words).map(|url| {
                    post.send(Msg::Said(format!("Pull request opened: {url}")));
                }),
            };
            if let Some(scan) = d.load_scan(&p.id) {
                post.send(Msg::Rescanned(p.id.clone(), scan));
            }
            if let Ok(all) = patches::stored(&d, &p.id) {
                post.send(Msg::Past(p.id.clone(), all));
            }
            r
        }();
        post.send(Msg::Acted(p.id, done.err().map(|e| format!("Could not {verb}: {e}"))));
    });
}

/// Asks Vercel which projects there are, to link the folder to one.
pub fn find_teams(s: &mut State, i: usize) {
    let Some(a) = s.apps.get(i) else { return };
    s.deploys.linking = Some(super::ui::deploys::Linking { id: a.id.clone(), ..Default::default() });
    ask_sites(s, 0);
}
pub fn find_sites(s: &mut State, team: usize) {
    if let Some(l) = s.deploys.linking.as_mut().filter(|l| !l.busy) {
        (l.team, l.sites, l.problem) = (team, None, None);
        l.find.clear();
        ask_sites(s, team);
    }
}
fn ask_sites(s: &State, team: usize) {
    let (Some(link), Some(l)) = (&s.link, &s.deploys.linking) else { return };
    let Some(p) = s.apps.iter().find(|a| a.id == l.id).and_then(|a| a.project.clone()) else { return };
    let (post, hosts, known) = (link.post.clone(), link.hosts.clone(), l.teams.clone());
    std::thread::spawn(move || {
        let found = hosts.get(&p.host).and_then(|h| {
            let teams = if known.is_empty() { vercel::teams(h.as_ref(), &p)? } else { known };
            let sites = vercel::sites(h.as_ref(), &p, teams.get(team).ok_or("this team is gone")?)?;
            Ok((teams, sites))
        });
        post.send(Msg::Sites(p.id, team, found));
    });
}
pub fn link_site(s: &mut State, i: usize, site: Site) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    let Some((l, team)) = s.deploys.linking.as_mut().filter(|l| l.id == p.id && !l.busy).and_then(|l| l.teams.get(l.team).cloned().map(|t| (l, t))) else { return };
    l.busy = true;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| vercel::link(h.as_ref(), &store()?, &p, &team, &site));
        post.send(Msg::Linked(p.id, r));
    });
}

type Saved = (String, u64, Option<Result<u64, String>>);
/// On Windows, a folder that only one distro has is not one for every project.
fn usual(to: &str) -> bool {
    !cfg!(windows) || to.as_bytes().get(1) == Some(&b':')
}
fn stopped(e: String) -> String {
    if e == "cancelled" { "Stopped. Nothing was restored".into() } else { e }
}
pub fn open_backup(s: &mut State, i: usize) {
    if s.backup.form.as_ref().is_some_and(|f| matches!(f.stage, BackupStage::Working(_))) {
        return;
    }
    let Some(a) = s.apps.get(i) else { return };
    s.backup.form = Some(BackupForm { id: a.id.clone(), to: TextEdit::new(&s.settings.backups), env: true, zip: s.settings.zip, free: false, whole: false, archive: false, links: false, online: None, address: TextEdit::new(""), step: None, look: None, asked: 0, stage: BackupStage::Ready, problem: None });
    look_at_backup(s);
}
pub fn open_archive(s: &mut State, i: usize) {
    open_backup(s, i);
    // The look under way is one for a backup.
    if let Some(f) = s.backup.form.as_mut().filter(|f| matches!(f.stage, BackupStage::Looking)) {
        (f.archive, f.stage) = (true, BackupStage::Ready);
        look_at_backup(s);
    }
}
pub fn make_archive(s: &mut State) {
    let (Some(link), Some(f)) = (&s.link, s.backup.form.as_mut().filter(|f| f.archive && matches!(f.stage, BackupStage::Ready))) else { return };
    let to = f.to.text.trim().to_string();
    let problem = if to.is_empty() { Some("Choose the folder for the archive first.") } else if s.busy.contains_key(&f.id) { Some("Wait until UanOps is done with this project.") } else { None };
    if let Some(p) = problem {
        f.problem = Some(p.into());
        return;
    }
    let says = crate::ui::archive::answer(f);
    s.busy.insert(f.id.clone(), "Archiving");
    let (cancel, ask, id) = (Cancel::default(), archive::Ask { zip: f.zip, links: f.links, online: says }, f.id.clone());
    (f.stage, f.step, f.problem) = (BackupStage::Working(cancel.clone()), None, None);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = store().and_then(|d| archive::run(&hosts, &d, &id, &ask, &to, &|step| { post.send(Msg::Archiving(id.clone(), step)); }, &cancel));
        post.send(Msg::Archived(id, r.map(Box::new), to));
    });
}
/// `ask` also has their machines say whether the files are still there, which starts a distro that is not running.
pub fn look_at_archives(s: &mut State, ask: bool) {
    archives_after(s, ask, Duration::ZERO);
}
/// By itself. The list that is open would no longer know where the files are if nobody were asked.
fn look_again(s: &mut State, wait: Duration) {
    archives_after(s, s.page == 1 && s.filter == crate::ui::archive::FILTER, wait);
}
fn archives_after(s: &mut State, ask: bool, wait: Duration) {
    let Some(link) = &s.link else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    s.backup.looking = true;
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        post.send(Msg::Archives(store().and_then(|d| archive::all(ask.then_some(&*hosts), &d))))
    });
}
/// After archiving was cut off: deletes what is left of the folder, or gives it its name back.
pub fn settle_archive(s: &mut State, at_ms: u64, finish: bool) {
    let Some(link) = s.link.as_ref().filter(|_| s.backup.settling.is_none()) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    (s.backup.settling, s.notice) = (Some(at_ms), None);
    std::thread::spawn(move || post.send(Msg::Settled(store().and_then(|d| if finish { archive::finish(&hosts, &d, at_ms, &Cancel::default()) } else { archive::put_back(&hosts, &d, at_ms) }))));
}
/// Whether the site of an archived project is online, as the person says. None looks its packages up again.
pub fn watch_archive(s: &mut State, at_ms: u64, says: Option<Answer>) {
    let Some(link) = s.link.as_ref().filter(|_| s.backup.settling.is_none()) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    (s.backup.settling, s.notice) = (Some(at_ms), None);
    std::thread::spawn(move || post.send(Msg::Settled(store().and_then(|d| match says {
        Some(a) => online::answer(&hosts, &d, at_ms, &a),
        None => online::check(&hosts, &d, at_ms, &Cancel::default()),
    }))));
}
/// The form for restoring, filled in.
pub fn restore_archived(s: &mut State, a: &Archived) {
    if s.backup.restore.as_ref().is_some_and(|r| r.busy.is_some() || r.asks.is_some()) {
        // What is under way there comes first.
        s.page = ADD;
        return;
    }
    open_add(s);
    s.add.host = a.host.clone();
    get_ready(s, false);
    s.backup.restore = Some(Restore { file: TextEdit::new(&a.file), to: TextEdit::new(&a.folder), ..Default::default() });
    read_backup(s);
}
/// Finds out what would be in it, and what to know about the folder.
pub fn look_at_backup(s: &mut State) {
    static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (Some(link), Some(f)) = (&s.link, s.backup.form.as_mut().filter(|f| matches!(f.stage, BackupStage::Ready))) else { return };
    f.asked = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    (f.stage, f.problem) = (BackupStage::Looking, None);
    let archive = f.archive;
    if s.open.sure.as_deref() == Some("archive-go") {
        // It was asked about another folder.
        s.open.sure = None;
    }
    let (post, hosts, id, n) = (link.post.clone(), link.hosts.clone(), f.id.clone(), f.asked);
    let (wish, to) = (Wish { env: true, whole: f.whole, zip: f.zip }, Some(f.to.text.trim().to_string()).filter(|t| !t.is_empty()));
    std::thread::spawn(move || post.send(Msg::BackupLook(n, store().and_then(|d| if archive { archive::look(&hosts, &d, &id, to.as_deref(), &Cancel::default()) } else { backup::look(&hosts, &d, &id, &wish, to.as_deref(), &Cancel::default()) }))));
}
pub fn make_backup(s: &mut State) {
    let (Some(link), Some(f)) = (&s.link, s.backup.form.as_mut().filter(|f| matches!(f.stage, BackupStage::Ready))) else { return };
    let to = f.to.text.trim().to_string();
    if to.is_empty() {
        f.problem = Some("Choose the folder for the backup first.".into());
        return;
    }
    let free = f.free && !f.whole && s.apps.iter().any(|a| a.id == f.id && !a.on);
    if free {
        if s.busy.contains_key(&f.id) {
            f.problem = Some("Wait until UanOps is done with this project.".into());
            return;
        }
        s.busy.insert(f.id.clone(), "Backing up");
    }
    let (cancel, wish, id) = (Cancel::default(), Wish { env: f.env, whole: f.whole, zip: f.zip }, f.id.clone());
    (f.stage, f.problem) = (BackupStage::Working(cancel.clone()), None);
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = store().and_then(|d| {
            let b = backup::make(&hosts, &d, &id, &wish, &to, &cancel)?;
            Ok((b.file, b.made.bytes, free.then(|| backup::free(&hosts, &d, &id, &b.left_out, &cancel))))
        });
        post.send(Msg::BackedUp(id, r, to));
    });
}

fn restoring(s: &mut State, doing: &'static str) -> Option<(Post, Arc<Hosts>, HostId, Cancel)> {
    let (link, host) = (s.link.as_ref()?, s.add.host.clone());
    let f = s.backup.restore.as_mut().filter(|f| f.busy.is_none())?;
    let cancel = Cancel::default();
    (f.busy, f.problem) = (Some((doing, cancel.clone())), None);
    Some((link.post.clone(), link.hosts.clone(), host, cancel))
}
fn refuse(s: &mut State, why: &str) {
    if let Some(f) = &mut s.backup.restore {
        f.problem = Some(why.into());
    }
}
pub fn read_backup(s: &mut State) {
    let Some(file) = s.backup.restore.as_ref().map(|f: &Restore| f.file.text.trim().to_string()) else { return };
    if file.is_empty() {
        return refuse(s, "Choose the backup first.");
    }
    let near = s.add.ready.as_ref().and_then(|r| r.folders.first().cloned());
    let Some((post, hosts, at, _)) = restoring(s, "Reading it") else { return };
    std::thread::spawn(move || {
        let r = hosts.get(&at).and_then(|h| {
            let a = backup::read(h.as_ref(), &backup::place(h.as_ref(), &at, &file)?)?;
            // The folder it had, beside the other projects.
            let name = a.project.path.trim_end_matches(['/', '\\']).strip_suffix(&a.inside).unwrap_or(&a.project.path).trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().to_string();
            let to = near.map_or(String::new(), |n| format!("{}{}{name}", n.trim_end_matches(['/', '\\']), if h.windows() { '\\' } else { '/' }));
            Ok(Box::new((a, to)))
        });
        post.send(Msg::BackupRead(file, r));
    });
}
pub fn restore_backup(s: &mut State) {
    let Some((file, to)) = s.backup.restore.as_ref().map(|f| (f.file.text.trim().to_string(), f.to.text.trim().to_string())) else { return };
    if to.is_empty() {
        return refuse(s, "Choose a new or empty folder first.");
    }
    let Some((post, hosts, at, cancel)) = restoring(s, "Restoring, and comparing every file") else { return };
    std::thread::spawn(move || post.send(Msg::Unpacked(store().and_then(|d| backup::unpack(&hosts, &d, &at, &file, &to, &cancel)).map(Box::new))));
}
pub fn keep_restored(s: &mut State) {
    let Some(f) = &s.backup.restore else { return };
    if !f.trust {
        return refuse(s, "Say that you trust this backup first.");
    }
    let Some(u) = f.asks.clone() else { return };
    let Some((post, hosts, ..)) = restoring(s, "Adding it") else { return };
    std::thread::spawn(move || post.send(Msg::Restored(store().and_then(|d| backup::list(&d, &u)).map(|(id, _)| {
        // It may have been without packages already when it was backed up.
        let bare = hosts.get(&u.host).is_ok_and(|h| {
            let there = |at: &str, name: &str| h.is_dir(&format!("{at}/{name}")).unwrap_or(true);
            h.read_file(&format!("{}/package.json", u.path())).is_ok() && !there(&u.folder, "node_modules") && !there(&u.path(), "node_modules") && h.read_file(&format!("{}/.pnp.cjs", u.folder)).is_err()
        });
        Back { id, links: u.links, bare }
    }))));
}
pub fn discard_restored(s: &mut State) {
    let Some(u) = s.backup.restore.as_ref().and_then(|f| f.asks.clone()) else { return };
    let Some((post, hosts, ..)) = restoring(s, "Deleting it") else { return };
    std::thread::spawn(move || post.send(Msg::Discarded(backup::discard(&hosts, &u))));
}

/// Asks Vercel for the latest deployments of a project.
pub fn deployments(s: &mut State, i: usize) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    if !s.deploys.loading.insert(p.id.clone()) {
        return;
    }
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let all = hosts.get(&p.host).and_then(|h| vercel::deployments(h.as_ref(), &p));
        post.send(Msg::Deployments(p.id, all));
    });
}

pub fn deploy(s: &mut State, i: usize, production: bool) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    if s.deploys.now.contains_key(&p.id) {
        return;
    }
    s.deploys.now.insert(p.id.clone(), production);
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| vercel::deploy(h.as_ref(), &store()?, &p, production));
        post.send(Msg::Deployed(p.id, r));
    });
}

/// Has Gitleaks look at the commits to push, and only that.
pub fn check_leaks(s: &mut State, i: usize) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    if s.busy.contains_key(&p.id) {
        return;
    }
    s.busy.insert(p.id.clone(), "Looking");
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| leaks::look(h.as_ref(), &store()?, &p, leaks::Reach::ToPush, &Cancel::default()));
        let problem = r.map(|found| {
            if found.is_empty() {
                post.send(Msg::Said("Gitleaks found no secrets in the commits to push.".into()));
            }
            post.send(Msg::Leaks(p.id.clone(), found));
        });
        post.send(Msg::Acted(p.id, problem.err().map(|e| capital(&e))));
    });
}
/// `seen` are the finds of Gitleaks that the person lets through.
pub fn push(s: &mut State, i: usize, seen: Vec<String>) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    if s.busy.contains_key(&p.id) {
        return;
    }
    s.busy.insert(p.id.clone(), "Pushing");
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let r = hosts.get(&p.host).and_then(|h| project::push(h.as_ref(), &store()?, &p, &seen));
        let problem = r.map(|r| post.send(Msg::Leaks(p.id.clone(), match r { Pushed::Done => Vec::new(), Pushed::Held(l) => l })));
        post.send(Msg::Acted(p.id, problem.err().map(|e| format!("Could not push: {e}"))));
    });
}
pub fn task(s: &mut State, i: usize, what: Task) {
    if what == Task::Push {
        return push(s, i, Vec::new());
    }
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i)) else { return };
    let Some(p) = a.project.clone().filter(|p| !s.busy.contains_key(&p.id)) else { return };
    let (doing, verb) = match &what {
        Task::Commit { .. } => ("Committing", "commit"),
        Task::Fetch => ("Checking", "check the remote"),
        Task::Pull => ("Pulling", "pull"),
        Task::Push => ("Pushing", "push"),
        Task::Switch(_) => ("Switching", "switch branch"),
        Task::Create(_) => ("Creating", "create the branch"),
        Task::Stash => ("Stashing", "stash"),
        Task::StashPop(_) => ("Putting back", "put the stash back"),
        Task::StashDrop(_) => ("Deleting", "delete the stash"),
        Task::ClearCache => ("Clearing", "clear the cache"),
        Task::DeleteDevLock => ("Deleting", "delete the lock file"),
    };
    s.busy.insert(p.id.clone(), doing);
    s.notice = None;
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let done = hosts.get(&p.host).and_then(|h| project::task(h.as_ref(), &store()?, &p, &what));
        match (&done, &what) {
            (Ok(()), Task::Commit { .. }) => drop(post.send(Msg::Committed)),
            (Ok(()), Task::Create(_)) => drop(post.send(Msg::Branched)),
            _ => {}
        }
        post.send(Msg::Acted(p.id, done.err().map(|e| format!("Could not {verb}: {e}"))));
    });
}
pub fn commit(s: &mut State) {
    let Some(Ok(Details { git: Some(g), .. })) = &s.open.details else { return };
    let Some(x) = s.apps.get(s.sel) else { return };
    let files = crate::ui::project::ticked(s, x, g);
    if files.is_empty() {
        return;
    }
    let own = s.open.message.text.trim();
    let message = if own.is_empty() { project::default_message(&files) } else { own.to_string() };
    let what = Task::Commit { message, files: files.into_iter().map(|f| f.path).collect() };
    task(s, s.sel, what);
}
pub fn create_branch(s: &mut State) {
    let name = s.open.branch.text.trim().to_string();
    task(s, s.sel, Task::Create(name));
}
/// Starts a shell for a terminal tab.
pub fn shell(s: &State, i: usize, id: u64, size: crate::term::Size) {
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    let (post, hosts) = (link.post.clone(), link.hosts.clone());
    std::thread::spawn(move || {
        let there = hosts.get(&p.host).and_then(|h| h.is_dir(&p.path));
        let shell = there.and_then(|there| if there { crate::term::start(&p, size, post.1.clone()) } else { Err(format!("there is no folder {}", p.path)) });
        post.send(Msg::Shell(id, shell));
    });
}
pub fn launch(s: &mut State, i: usize, with: crate::launch::With) {
    if with == crate::launch::With::Terminal && s.settings.terminal == settings::Terminal::Inside {
        return crate::ui::terminal::open_in(s, i);
    }
    let (Some(link), Some(p)) = (&s.link, s.apps.get(i).and_then(|a| a.project.clone())) else { return };
    let (post, chosen) = (link.post.clone(), (s.settings.editor, s.settings.terminal));
    std::thread::spawn(move || {
        match crate::launch::open(&p, with, chosen) {
            Ok(None) => {}
            Ok(Some(x)) => { post.send(Msg::Said(x)); }
            Err(e) => { post.send(Msg::Notice(capital(&e))); }
        }
    });
}
pub fn capital(s: &str) -> String {
    // The name of a file stays as it is.
    if s.split_whitespace().next().is_some_and(|w| w.trim_end_matches(['.', ':', ',']).contains('.')) {
        return s.into();
    }
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

pub fn save_health(s: &mut State) {
    let url = s.open.health.text.trim();
    let url = (!url.is_empty()).then(|| url.to_string());
    set(s, s.sel, Setting::HealthUrl(url));
}
pub fn save_details(s: &mut State) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(s.sel)) else { return };
    let f = &s.open.form;
    let new = New {
        name: f.name.text.clone(), description: f.description.text.clone(), category: f.category.text.clone(), port: f.port.text.clone(),
        dev: f.dev.text.clone(), build: f.build.text.clone(), ..New::default()
    };
    if a.ours && new.port.trim() != a.port.to_string() {
        s.notice = Some("Stop it before changing its port.".into());
        return;
    }
    s.notice = None;
    let (post, refresh, id) = (link.post.clone(), link.refresh.clone(), a.id.clone());
    std::thread::spawn(move || {
        if let Err(e) = store().and_then(|d| add::edit(&d, &id, &new)) {
            post.send(Msg::Notice(e));
        }
        let _ = refresh.send(0);
    });
}
pub fn remove(s: &mut State, i: usize) {
    let (Some(link), Some(a)) = (&s.link, s.apps.get(i).filter(|a| !a.ours)) else { return };
    let (post, id) = (link.post.clone(), a.id.clone());
    std::thread::spawn(move || {
        post.send(match store().and_then(|d| add::remove(&d, &id)) {
            Ok(()) => Msg::Removed(id),
            Err(e) => Msg::Notice(e),
        })
    });
}

/// Distros exist only as seen from Windows; inside one, every project is on this computer.
fn find_distros(s: &State) {
    let Some(link) = s.link.as_ref().filter(|_| cfg!(windows)) else { return };
    let post = link.post.clone();
    std::thread::spawn(move || post.send(Msg::Distros(wsl::distros().unwrap_or_default())));
}

pub fn open_add(s: &mut State) {
    // What waits for an answer still does.
    let waiting = s.add.waiting.take();
    (s.page, s.notice, s.add) = (ADD, None, super::ui::add::Form { waiting, ..Default::default() });
    get_ready(s, false);
}

/// Asks the chosen machine what is installed and where projects may be. This starts a distro that is not running.
pub fn get_ready(s: &mut State, again: bool) {
    s.add.asked = true;
    find_distros(s);
    let Some(link) = &s.link else { return };
    let (post, hosts, host) = (link.post.clone(), link.hosts.clone(), s.add.host.clone());
    s.add.looking = true;
    std::thread::spawn(move || {
        let r = add::ready(&hosts, &host, again);
        post.send(Msg::Ready(host, r))
    });
}

/// Reads the folder on the form, starting its distro when needed.
pub fn find_folder(s: &mut State) {
    let Some(link) = s.link.as_ref().filter(|_| s.add.busy.is_none()) else { return };
    (s.add.busy, s.add.problem, s.add.found, s.add.many) = (Some("Looking"), None, None, None);
    let (post, hosts, host, path) = (link.post.clone(), link.hosts.clone(), s.add.host.clone(), s.add.path.text.clone());
    std::thread::spawn(move || {
        let found = store().and_then(|d| Ok((d.load_registry()?, d.load_settings()?.ports))).and_then(|(r, ports)| {
            Ok((add::look_over(&hosts, &r, &ports, &host, &path)?, r.categories.first().cloned().unwrap_or("Projects".into())))
        });
        post.send(Msg::Found(found));
    });
}

pub fn add_several(s: &mut State) {
    let (Some(link), Some(m)) = (s.link.as_ref().filter(|_| s.add.busy.is_none() && !s.add.ticks.is_empty()), &s.add.many) else { return };
    let new: Vec<New> = m.found.iter().filter(|f| s.add.ticks.contains(&f.path)).map(|f| f.clone().into_new(&s.add.category.text)).collect();
    let post = link.post.clone();
    (s.add.busy, s.add.problem) = (Some("Adding"), None);
    std::thread::spawn(move || post.send(Msg::AddedAll(store().and_then(|d| add::add_all(&d, &new)))));
}

pub fn add_project(s: &mut State) {
    let (Some(link), Some(f)) = (s.link.as_ref().filter(|_| s.add.busy.is_none()), &s.add.found) else { return };
    if !f.starts.is_empty() && !s.add.trust {
        s.add.problem = Some("Say that you trust this folder first: its Git settings start programs.".into());
        return;
    }
    if f.packages && !s.add.trust {
        s.add.problem = Some("Say first that you installed the packages in this folder yourself.".into());
        return;
    }
    let new = New {
        host: f.host.clone(), path: f.path.clone(), description: f.description.clone(), name: s.add.name.text.clone(), category: s.add.category.text.clone(),
        port: s.add.port.text.clone(), dev: s.add.dev.text.clone(), build: s.add.build.text.clone(),
    };
    let post = link.post.clone();
    (s.add.busy, s.add.problem) = (Some("Adding"), None);
    std::thread::spawn(move || post.send(Msg::Added(store().and_then(|d| add::add(&d, &new)))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use uanops_core::host::ServiceState;
    use uanops_core::registry::{HostId, import};
    use uanops_core::status::Git;

    fn registry() -> Registry {
        let old = r#"{"categories":["Empty","X"],"projects":[
            {"id":"a","name":"A","path":"/a","port":1,"category":"X","holds":["eslint"]},
            {"id":"b","name":"B","path":"/b","port":2,"category":"Y"},
            {"id":"c","name":"C","path":"/c","port":3,"category":"X"}]}"#;
        let mut r = Registry::default();
        import(old, &HostId::Local, &mut r).unwrap();
        r
    }

    #[test]
    fn statuses_land_on_the_right_project() {
        let r = registry();
        let git = Git { branch: Some("main".into()), changed: 3, ahead: Some(2), behind: None };
        let s = vec![Ok(Status { port_open: true, git: Some(git), service: None }), Err("gone".into()), Ok(Status { port_open: false, git: None, service: None })];
        let f = fleet(&r, Some(&s));
        assert_eq!(f.cats, ["X", "Y"], "empty categories are left out");
        let [a, b, c] = &f.apps[..] else { panic!() };
        assert_eq!((a.on, a.ours, a.branch.as_str(), a.changed, a.ahead, a.holds, a.cat), (true, false, "main", 3, 2, 1, 0));
        assert_eq!((b.on, b.problem.as_deref(), b.cat), (false, Some("gone"), 1));
        assert_eq!((c.on, c.branch.as_str(), c.problem.is_none()), (false, "No git", true));
        assert!(fleet(&r, None).apps.iter().all(|a| a.checking));
    }

    #[test]
    fn an_update_that_is_put_back_waits_until_that_is_done() {
        let one = |stage| {
            let all = r#"[{"at_ms":1,"stage":"STAGE","changes":[],"checks":[],"still":[],"notes":[],"fingerprint":""}]"#;
            Msg::Past("a".into(), serde_json::from_str(&all.replace("STAGE", stage)).unwrap())
        };
        let mut s = State::default();
        apply(&mut s, one("interrupted"));
        s.busy.insert("a".into(), "Undoing");
        apply(&mut s, one("begun"));
        assert!(s.patching.waiting("a").is_some(), "it looks done, and its packages are only half back");
        apply(&mut s, one("undone"));
        assert!(s.patching.waiting("a").is_none());
        // Another window or a command does it: that is no update of this one that waits.
        s.busy.clear();
        apply(&mut s, one("begun"));
        assert_eq!(s.patching.past["a"][0].stage, patches::Stage::Begun);
    }

    #[test]
    fn a_look_from_before_the_press_does_not_answer_it() {
        let r = registry();
        // Pressed at the moment an earlier look ended, whose result is still on its way.
        let mut s = State { refreshing: true, ..State::default() };
        apply(&mut s, Msg::Fleet(Ok(fleet(&r, None))));
        assert!(s.refreshing, "it was not looked at since the press");
        s.presses = 2;
        apply(&mut s, Msg::Looked(1));
        assert!(s.refreshing, "that was the press before");
        apply(&mut s, Msg::Looked(2));
        assert!(!s.refreshing);
    }

    #[test]
    fn a_server_is_starting_running_silent_crashed_or_stopped() {
        let r = registry();
        let look = |port_open, alive, stopped, uptime_ms| {
            let service = ServiceState { id: "a".into(), cwd: "/a".into(), port: 1, pid: 9, alive, uptime_ms, memory_kb: 2048, cpu_ms: 0, stopped, production: false, exit: Some(7) };
            let a = app(&r.projects[0], &mut Vec::new(), Some(&Ok(Status { port_open, git: None, service: Some(service) })));
            (a.on, a.starting, a.silent, a.crashed.is_some())
        };
        assert_eq!(look(false, true, false, 5_000), (true, true, false, false));
        assert_eq!(look(true, true, false, 5_000), (true, false, false, false));
        assert_eq!(look(false, true, false, 90_000), (true, false, true, false));
        assert_eq!(look(false, false, false, 90_000), (false, false, false, true));
        assert_eq!(look(false, false, true, 90_000), (false, false, false, false));
        assert_eq!([uptime(5), uptime(125_000), uptime(3_720_000), uptime(100_000_000)], ["Under 1m", "2m", "1h 2m", "1d 3h"]);
        let crash = |code| crate::ui::Crash { code, started: "2m".into() };
        assert_eq!([crash(Some(7)).short(), crash(None).short()], ["Ended by itself with code 7", "Ended by itself"]);
        assert_eq!(crash(Some(7)).full(), "The server ended by itself with code 7 (started 2m ago)");
    }
}
