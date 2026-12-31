//! What a person can ask for. The window and the command line both go through here.
use crate::events::{Area, How, note, told};
use crate::host::{Host, ServiceState};
use crate::hosts::Hosts;
use crate::project;
use crate::registry::{HostId, Imported, Project, Registry, Waiting};
use crate::status::{GRACE, dev_server, production_server};
use crate::store::{Store, parse_registry};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Start,
    /// Build, then serve the build.
    StartProduction,
    Stop,
    /// In the mode it was last started in.
    Restart,
}

/// Runs to the end: Ok means it happened, not that it was asked for.
pub fn act(hosts: &Hosts, store: &dyn Store, p: &Project, what: Action) -> Result<(), String> {
    let (done, failed) = match what {
        Action::Start => ("Started", "Could not start"),
        Action::StartProduction => ("Built and started", "Could not build and start"),
        Action::Stop => (STOPPED, "Could not stop"),
        Action::Restart => ("Restarted", "Could not restart"),
    };
    told(store, Area::Servers, Some(&p.id), done, failed, act_unseen(hosts, store, p, what))
}
fn act_unseen(hosts: &Hosts, store: &dyn Store, p: &Project, what: Action) -> Result<(), String> {
    let host = hosts.get(&p.host)?;
    // It has the project's port, if UanOps was closed while it looked at the pages. One that is in use stays.
    if !crate::pages::clear_if_left(host.as_ref(), store, p)? {
        return Err(HELD.into());
    }
    // Not while its packages are installed or removed: it would run on half of them.
    let _lock = if what == Action::Stop { None } else { Some(store.lock_patches(&p.id)?.ok_or(HELD)?) };
    if what == Action::Start && p.pull_on_start {
        project::perform(host.as_ref(), p, &project::Task::Pull).map_err(|e| format!("pulling first failed: {e}"))?;
    }
    // Some projects run without, so that is tried. One that does not is no crash: installing them settles it.
    let bare = what != Action::Stop && crate::stale::bare(host.as_ref(), &p.path);
    let begun = act_on(host.as_ref(), p, what);
    if bare && fell(host.as_ref(), p, begun.as_ref().err()) {
        let _ = host.stop(&p.id, GRACE);
        return Err(BARE.into());
    }
    begun.map_err(|e| without_secrets(host.as_ref(), p, e))?;
    if what != Action::Stop {
        hosts.keep_awake(&p.host);
    }
    Ok(())
}

/// Why a server did not start can be the last line it printed. That is written down, so it must not hold a secret.
fn without_secrets(host: &dyn Host, p: &Project, e: String) -> String {
    match crate::veil::Veil::of(host, p) {
        Ok(v) => v.hide(&e),
        Err(_) => "it could not be started. Its output may say why".into(),
    }
}

/// Whether a server without its packages ended. On a busy computer a package manager can take more than 10 seconds to find out
/// that they are missing, and it would look like a crash.
fn fell(host: &dyn Host, p: &Project, error: Option<&String>) -> bool {
    if let Some(e) = error {
        return e.contains("stopped straight away");
    }
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < end && !host.port_open(p.port).unwrap_or(true) {
        match host.services().ok().and_then(|all| all.into_iter().find(|s| s.id == p.id)) {
            Some(s) if s.alive => std::thread::sleep(Duration::from_millis(250)),
            Some(s) => return !s.stopped,
            None => return false,
        }
    }
    false
}

/// Why a server did not start whose packages are not there.
pub const BARE: &str = "its packages are not installed on this computer yet";

/// Stops telling of a server that ended by itself. One that runs again meanwhile is left alone.
pub fn dismiss_crash(hosts: &Hosts, store: &dyn Store, p: &Project) -> Result<(), String> {
    let _lock = store.lock_patches(&p.id)?.ok_or(HELD)?;
    let host = hosts.get(&p.host)?;
    if host.services()?.iter().any(|s| s.id == p.id && !s.alive) {
        host.stop(&p.id, GRACE)?;
    }
    Ok(())
}

const HELD: &str = "UanOps is changing its packages, cleaning up or deploying it right now. Try again when that is done";

fn act_on(host: &dyn Host, p: &Project, what: Action) -> Result<(), String> {
    let last = match what {
        Action::Restart => host.services()?.into_iter().find(|s| s.id == p.id),
        _ => None,
    };
    // Worked out before stopping anything that could then not be started again.
    let server = match what {
        Action::Stop => None,
        Action::StartProduction => Some(production_server(host, p)?),
        Action::Restart if last.as_ref().is_some_and(|s| s.production) => Some(production_server(host, p)?),
        Action::Start | Action::Restart => Some(dev_server(p)?),
    };
    if what == Action::Stop || last.is_some_and(|s| s.alive) {
        host.stop(&p.id, GRACE)?;
    }
    server.map_or(Ok(()), |s| host.start(&s).map(|_| ()))
}

/// Starts what is marked to start with UanOps and is not running yet, a second apart. Returns what went wrong.
pub fn autostart(hosts: &Hosts, store: &dyn Store, projects: &[Project]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut started = false;
    for p in projects.iter().filter(|p| p.autostart) {
        let start = || {
            let host = hosts.get(&p.host)?;
            let running = host.services()?.iter().any(|s| s.id == p.id && s.alive) || host.port_open(p.port)?;
            if running { Ok(false) } else { act(hosts, store, p, Action::Start).map(|_| true) }
        };
        if started {
            std::thread::sleep(Duration::from_secs(1));
        }
        match start() {
            Ok(s) => started = s,
            Err(e) => problems.push(format!("Could not start {}: {e}", p.name)),
        }
    }
    problems
}

/// Decides when a server that ended by itself is started again: up to five times, waiting longer each time.
#[derive(Default)]
pub struct Restarts {
    seen: HashMap<String, Tries>,
}
#[derive(Default)]
struct Tries {
    count: usize,
    due: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Leave,
    Restart,
    /// Said once.
    GiveUp,
}

const WAITS: [u64; 5] = [1, 2, 4, 8, 16];
/// Up this long, a server has recovered and gets its five tries back.
const HEALTHY_MS: u64 = 60_000;

impl Restarts {
    pub fn judge(&mut self, s: &ServiceState, now: Instant) -> Verdict {
        if s.alive {
            let t = self.seen.entry(s.id.clone()).or_default();
            t.due = None;
            if s.uptime_ms > HEALTHY_MS {
                t.count = 0;
            }
            return Verdict::Leave;
        }
        // Stopped by a person, or finished without an error.
        if s.stopped || s.exit == Some(0) {
            self.seen.remove(&s.id);
            return Verdict::Leave;
        }
        // One that was already down when UanOps opened stays down.
        let Some(t) = self.seen.get_mut(&s.id) else { return Verdict::Leave };
        match t.due {
            Some(due) if now < due => Verdict::Leave,
            Some(_) => {
                t.due = None;
                Verdict::Restart
            }
            None if t.count == WAITS.len() => {
                self.seen.remove(&s.id);
                Verdict::GiveUp
            }
            None => {
                t.due = Some(now + Duration::from_secs(WAITS[t.count]));
                t.count += 1;
                Verdict::Leave
            }
        }
    }

    /// One look at every project that wants this. Returns whether anything was started, and what to tell the person.
    pub fn check(&mut self, hosts: &Hosts, store: &dyn Store, projects: &[Project]) -> (bool, Vec<String>) {
        let (mut acted, mut news) = (false, Vec::new());
        let mut ids: Vec<_> = projects.iter().filter(|p| p.restart_on_crash).map(|p| &p.host).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            let Ok(all) = hosts.get(id).and_then(|h| h.services()) else { continue };
            for p in projects.iter().filter(|p| p.restart_on_crash && p.host == *id) {
                let Some(s) = all.iter().find(|s| s.id == p.id && s.cwd == p.path) else { continue };
                match self.judge(s, Instant::now()) {
                    Verdict::Leave => {}
                    // A failed start counts as another crash at the next look.
                    Verdict::Restart => {
                        acted = true;
                        let code = s.exit.map_or(String::new(), |c| format!("It ended with code {c}"));
                        match act_unseen(hosts, store, p, Action::Restart) {
                            Ok(()) => note(store, Area::Servers, Some(&p.id), How::Warn, &format!("{CRASHED} and was started again"), &code),
                            // Not a crash: it gets its turn when that is done.
                            Err(e) if e == HELD => if let Some(t) = self.seen.get_mut(&p.id) {
                                t.due = Some(Instant::now() + Duration::from_secs(5));
                            },
                            Err(e) => note(store, Area::Servers, Some(&p.id), How::Failed, &format!("{CRASHED} and could not be started again"), &e),
                        }
                    }
                    Verdict::GiveUp => {
                        note(store, Area::Servers, Some(&p.id), How::Failed, &format!("{CRASHED} {} times and was left", WAITS.len() + 1), "");
                        news.push(format!("{} keeps crashing. UanOps started it again {} times and then left it.", p.name, WAITS.len()));
                    }
                }
            }
        }
        (acted, news)
    }
}

const CRASHED: &str = "Ended by itself";
const STOPPED: &str = "Stopped";

/// One look for crashes on the machines that are connected anyway. Returns whether there was one.
pub fn look_for_crashes(hosts: &Hosts, store: &dyn Store, projects: &[Project]) -> bool {
    let mut ids: Vec<_> = projects.iter().map(|p| &p.host).collect();
    ids.sort();
    ids.dedup();
    let mut any = false;
    for id in ids {
        let Some(all) = hosts.at_hand(id).and_then(|h| h.services().ok()) else { continue };
        let here: Vec<Project> = projects.iter().filter(|p| p.host == *id).cloned().collect();
        any |= note_crashes(store, &here, &here.iter().map(|p| all.iter().find(|s| s.id == p.id && s.cwd == p.path)).collect::<Vec<_>>());
    }
    any
}

/// Notes servers that ended by themselves, each crash once. Those that are started again are noted then.
fn note_crashes(store: &dyn Store, projects: &[Project], services: &[Option<&ServiceState>]) -> bool {
    let down: Vec<_> = projects.iter().zip(services).filter_map(|(p, s)| Some((p, (*s)?)))
        .filter(|(p, s)| !p.restart_on_crash && !s.alive && !s.stopped && s.exit != Some(0)).collect();
    let unknown = || -> Vec<(&Project, &ServiceState)> {
        let past = if down.is_empty() { Vec::new() } else { store.events() };
        // Only a start makes room for another crash, not one that failed, nor stopping what had crashed.
        let last = |id: &String| past.iter().find(|e| e.area == Area::Servers && e.project.as_ref() == Some(id) && (e.how == How::Done && e.text != STOPPED || e.text.starts_with(CRASHED)));
        down.iter().filter(|(p, _)| last(&p.id).is_none_or(|e| !e.text.starts_with(CRASHED))).copied().collect()
    };
    if unknown().is_empty() {
        return false;
    }
    let mut noted = false;
    // Two windows see the same crash in the same moment. What is changed here does not matter, only that one waits for the other.
    let _ = store.change_notices(&mut |_| for (p, s) in unknown() {
        noted = true;
        note(store, Area::Servers, Some(&p.id), How::Failed, &s.exit.map_or(CRASHED.into(), |c| format!("{CRASHED} with code {c}")), "");
    });
    noted
}

/// A change to one project's settings.
#[derive(Clone, Debug)]
pub enum Setting {
    Autostart(bool),
    RestartOnCrash(bool),
    PullOnStart(bool),
    /// Whether it may be on Vercel, so that a missing link is worth telling.
    Vercel(bool),
    /// What becomes of install scripts nobody gave an answer about. None goes by the setting for all projects.
    Builds(Option<crate::builds::Rule>),
    Prepare(crate::registry::Prepare),
    HealthUrl(Option<String>),
    /// Leaves a package out of updates, or lets it back in.
    Hold(String, bool),
    /// Sends its installs through a tool, or no longer.
    Gate(String, bool),
    /// Runs a check before and after updates, or no longer.
    Check(String, bool),
    /// A check with a command of one's own. None goes back to the one UanOps finds, if there is one.
    OwnCheck(String, Option<String>),
    /// Lets a step run that UanOps does not know, or no longer.
    Allow(String, bool),
    /// A finding about an override is false, as the person says.
    FalseAlarm(crate::alarms::Mark),
    /// The finding of this rule about this package and override counts again.
    RealAlarm(String, String, String),
    /// None removes it.
    Env(String, Option<String>),
}

impl Setting {
    /// `NAME=value`.
    pub fn env(text: &str) -> Result<Self, String> {
        let (k, v) = text.split_once('=').ok_or("write it as NAME=value")?;
        Ok(Self::Env(k.trim().into(), Some(v.trim().into())))
    }
}

pub fn set(store: &dyn Store, id: &str, what: &Setting) -> Result<(), String> {
    if let Setting::HealthUrl(Some(u)) = what
        && !(u.starts_with("http://") || u.starts_with("https://"))
    {
        return Err("the address starts with http:// or https://".into());
    }
    if let Setting::Gate(id, true) = what
        && !crate::tools::is_gate(id)
    {
        return Err(format!("`{id}` is not a tool that installs can go through"));
    }
    if let Setting::OwnCheck(name, Some(command)) = what {
        let fits = |s: &str, most: usize| !s.trim().is_empty() && s.chars().count() <= most && !s.contains(char::is_control);
        if !fits(name, 40) {
            return Err("a check has a name of at most 40 characters".into());
        }
        if !fits(command, 2000) {
            return Err("a check has a command, on one line".into());
        }
    }
    if let Setting::Env(k, v) = what {
        let word = !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !word || v.as_ref().is_some_and(|v| v.contains('\0')) {
            return Err(format!("`{k}` cannot be used as a variable name"));
        }
        if ["PORT", "NODE_ENV", "FORCE_COLOR"].contains(&k.as_str()) {
            return Err(format!("UanOps sets {k} itself"));
        }
    }
    let on = |x: bool| if x { "on" } else { "off" };
    let (area, text) = match what {
        Setting::Autostart(x) => (Area::Projects, format!("Turned Start with UanOps {}", on(*x))),
        Setting::RestartOnCrash(x) => (Area::Projects, format!("Turned Restart after a crash {}", on(*x))),
        Setting::PullOnStart(x) => (Area::Projects, format!("Turned Pull before starting {}", on(*x))),
        Setting::Vercel(true) => (Area::Projects, "Said that it may be on Vercel".into()),
        Setting::Vercel(false) => (Area::Projects, "Said that it is not on Vercel".into()),
        Setting::Builds(r) => (Area::Security, format!("Set install scripts to {}", r.map_or("the main setting", |r| r.name()))),
        Setting::Prepare(crate::registry::Prepare::Off) => (Area::Packages, "Turned prepared updates off".into()),
        Setting::Prepare(x) => (Area::Packages, format!("Set prepared updates to {}", x.name().to_lowercase())),
        Setting::HealthUrl(_) => (Area::Projects, "Changed the health check".into()),
        Setting::Hold(name, true) => (Area::Packages, format!("Put {name} on hold")),
        Setting::Hold(name, false) => (Area::Packages, format!("Took {name} off hold")),
        Setting::Gate(id, x) => (Area::Security, format!("Turned {} {} for installs", crate::tools::about(id).map_or(id.as_str(), |t| t.name), on(*x))),
        Setting::Check(name, x) => (Area::Packages, format!("Turned the check {name} {}", on(*x))),
        // Commands may hold secrets.
        Setting::OwnCheck(name, Some(_)) => (Area::Packages, format!("Set a command for the check {name}")),
        Setting::OwnCheck(name, None) => (Area::Packages, format!("Removed the command for the check {name}")),
        Setting::Allow(_, true) => (Area::Packages, "Allowed a step to run with checks and installs".into()),
        Setting::Allow(_, false) => (Area::Packages, "Stopped allowing a step to run with checks and installs".into()),
        // Values may be secrets.
        Setting::FalseAlarm(m) => (Area::Security, format!("Marked {} on the override {} as a false alarm", m.rule, m.key)),
        Setting::RealAlarm(rule, _, key) => (Area::Security, format!("{rule} on the override {key} counts again")),
        Setting::Env(k, Some(_)) => (Area::Projects, format!("Set the variable {k}")),
        Setting::Env(k, None) => (Area::Projects, format!("Removed the variable {k}")),
    };
    store.change_registry(&mut |r| {
        let p = r.projects.iter_mut().find(|p| p.id == id).ok_or(format!("no project `{id}`"))?;
        match what.clone() {
            Setting::Autostart(on) => p.autostart = on,
            Setting::RestartOnCrash(on) => p.restart_on_crash = on,
            Setting::PullOnStart(on) => p.pull_on_start = on,
            Setting::Vercel(on) => p.not_on_vercel = !on,
            Setting::Builds(r) => p.build_rule = r,
            Setting::Prepare(x) => p.prepare = x,
            Setting::HealthUrl(u) => p.health_url = u,
            Setting::Hold(name, on) => { if on { p.holds.insert(name); } else { p.holds.remove(&name); } }
            Setting::Gate(id, on) => { if on { p.gates.insert(id); } else { p.gates.remove(&id); } }
            Setting::Check(name, on) => { let name = crate::patch::check_name(&name); if on { p.checking.off.remove(&name); } else { p.checking.off.insert(name); } }
            Setting::OwnCheck(name, command) => {
                let name = crate::patch::check_name(&name);
                p.checking.off.remove(&name);
                match command {
                    Some(c) => p.checking.own.insert(name, c.trim().into()),
                    None => p.checking.own.remove(&name),
                };
            }
            Setting::Allow(step, on) => { if on { p.checking.allowed.insert(step); } else { p.checking.allowed.remove(&step); } }
            Setting::FalseAlarm(m) => {
                p.false_alarms.retain(|x| (&x.rule, &x.package, &x.key) != (&m.rule, &m.package, &m.key));
                p.false_alarms.push(m);
            }
            Setting::RealAlarm(rule, package, key) => p.false_alarms.retain(|x| (&x.rule, &x.package, &x.key) != (&rule, &package, &key)),
            Setting::Env(k, Some(v)) => { p.env.insert(k, v); }
            Setting::Env(k, None) => { p.env.remove(&k); }
        }
        Ok(())
    })?;
    note(store, area, Some(id), How::Done, &text, "");
    Ok(())
}

/// Where most of the projects are.
pub fn main_host<'a>(projects: impl IntoIterator<Item = &'a Project>) -> Option<crate::registry::HostId> {
    let mut n = std::collections::BTreeMap::new();
    for p in projects {
        *n.entry(&p.host).or_insert(0) += 1;
    }
    n.into_iter().max_by_key(|(_, n)| *n).map(|(h, _)| h.clone())
}

/// Which imported projects may come in although their Git settings start programs.
pub enum Trust<'a> {
    Nobody,
    /// Those that were shown, as long as they still start the same.
    Shown(&'a [Waiting]),
    /// Without looking.
    All,
}

/// Adds what `take` puts into the list. Before anything else looks at a new project, its Git settings are checked: one
/// that starts programs, or cannot be looked at, stays out.
fn bring_in(hosts: &Hosts, store: &dyn Store, trust: &Trust, take: &dyn Fn(&mut Registry) -> Result<Imported, String>) -> Result<Imported, String> {
    let mut trial = store.load_registry()?;
    let ids = take(&mut trial)?.added;
    let new: Vec<&Project> = ids.iter().filter_map(|id| trial.get(id)).collect();
    let look = |p: &Project| {
        let found = hosts.get(&p.host).and_then(|h| crate::trust::known_programs(h.as_ref(), &p.path));
        let (starts, problem) = match found { Ok(s) => (s, None), Err(e) => (Vec::new(), Some(e)) };
        let one = Waiting { id: p.id.clone(), name: p.name.clone(), path: p.path.clone(), starts, problem };
        let fine = one.problem.is_none() && (one.starts.is_empty() || matches!(trust, Trust::Shown(all) if all.contains(&one)));
        (!fine).then_some(one)
    };
    let waiting: Vec<Waiting> = if matches!(trust, Trust::All) { Vec::new() } else {
        // A few at once: there can be dozens, on a machine that takes its time.
        crate::status::parallel(&new, 6, |p| look(p)).into_iter().flatten().collect()
    };
    let fine: HashSet<&str> = ids.iter().map(String::as_str).filter(|id| !waiting.iter().any(|w| w.id == *id)).collect();
    let gates = store.load_settings()?.new_gates;
    let mut done = Imported::default();
    store.change_registry(&mut |ours| {
        done = take(ours)?;
        ours.projects.retain(|p| fine.contains(p.id.as_str()) || !done.added.contains(&p.id));
        done.added.retain(|id| fine.contains(id.as_str()));
        ours.gate(&done.added, &gates);
        Ok(())
    })?;
    done.waiting = waiting;
    Ok(done)
}

/// Adds the projects in the settings file of the old HexOps.
pub fn import_file(hosts: &Hosts, store: &dyn Store, text: &str, host: &HostId, trust: &Trust) -> Result<Imported, String> {
    bring_in(hosts, store, trust, &|r| crate::registry::import(text, host, r))
}

/// Adds the projects registered with the UanOps inside a distro to this one.
pub fn add_from_distro(hosts: &Hosts, store: &dyn Store, distro: &str, trust: &Trust) -> Result<Imported, String> {
    let host = hosts.distro(distro)?;
    let dir = host.hello().data_dir.clone().ok_or("the distro has no home folder")?;
    let path = format!("{dir}/registry.json");
    let text = host.read_file(&path).map_err(|e| format!("no UanOps projects found in {distro} ({e})"))?;
    let theirs = parse_registry(&text).map_err(|e| format!("{path} in {distro}: {e}"))?;
    bring_in(hosts, store, trust, &|r| Ok(r.add_from_distro(distro, theirs.clone())))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;
    use crate::registry::{HostId, Registry, import};
    use crate::store::{JsonStore, TempDir};

    fn project(tmp: &TempDir, scripts: serde_json::Value) -> Project {
        let port = crate::store::free_port();
        let old = serde_json::json!({ "projects": [{ "id": "a", "name": "A", "path": tmp.0, "port": port, "category": "X", "scripts": scripts }] });
        let mut r = Registry::default();
        import(&old.to_string(), &HostId::Local, &mut r).unwrap();
        r.projects.remove(0)
    }

    #[test]
    fn why_a_start_failed_is_written_down_without_secrets() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        std::fs::write(tmp.0.join(".env"), "SESSION_TOKEN=anchovy-paste-44\n").unwrap();
        let p = project(&tmp, serde_json::json!({ "dev": "echo cannot use anchovy-paste-44; exit 1" }));
        let e = act_on(&host, &p, Action::Start).unwrap_err();
        assert!(e.contains("anchovy"), "{e}");
        let e = without_secrets(&host, &p, e);
        assert!(e.contains("cannot use [hidden: SESSION_TOKEN]"), "{e}");
    }
    #[test]
    fn restart_keeps_the_mode_and_settings_reach_the_server() {
        let tmp = TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let show = "echo \"$NODE_ENV $GREETING\"; sleep 60";
        let mut p = project(&tmp, serde_json::json!({ "dev": show, "build": "echo building", "start": show }));
        std::fs::write(tmp.0.join(".env"), "GREETING=file\n").unwrap();
        p.env.insert("GREETING".into(), "setting".into());
        act_on(&host, &p, Action::StartProduction).unwrap();
        act_on(&host, &p, Action::Restart).unwrap();
        assert!(host.services().unwrap()[0].production);
        std::thread::sleep(Duration::from_millis(300));
        assert!(host.log("a", 999).unwrap().ends_with("building\nproduction setting\n"));
        act_on(&host, &p, Action::Stop).unwrap();
        p.scripts.remove("start");
        assert!(act_on(&host, &p, Action::StartProduction).is_err());
        std::fs::write(tmp.0.join("package.json"), r#"{"scripts":{"start":"x"}}"#).unwrap();
        p.scripts.insert("build".into(), "pnpm build".into());
        assert_eq!(production_server(&host, &p).unwrap().command, "pnpm run start");
    }

    #[test]
    fn a_page_check_is_ended_only_when_nobody_uses_it() {
        let tmp = TempDir::new();
        let (host, store) = (LocalHost::at(&tmp.0), JsonStore::new(tmp.0.join("data")));
        let p = project(&tmp, serde_json::json!({ "dev": "sleep 60" }));
        let mut s = dev_server(&p).unwrap();
        s.id = "a.pages".into();
        host.start(&s).unwrap();
        let there = || host.services().unwrap().iter().any(|s| s.id == "a.pages" && s.alive);
        let lock = store.lock_patches("a").unwrap().unwrap();
        assert!(!crate::pages::clear_if_left(&host, &store, &p).unwrap() && there());
        host.stop("a.pages", GRACE).unwrap();
        let hosts = Hosts::new(None);
        assert_eq!(act_unseen(&hosts, &store, &p, Action::Start).unwrap_err(), HELD);
        host.start(&s).unwrap();
        drop(lock);
        assert!(crate::pages::clear_if_left(&host, &store, &p).unwrap() && !there());
    }

    #[test]
    fn a_crash_is_retried_five_times_and_a_stop_never() {
        let state = |alive, stopped, exit, uptime_ms| ServiceState {
            id: "a".into(), cwd: "/a".into(), port: 1, pid: 2, alive, uptime_ms, memory_kb: 0, cpu_ms: 0, stopped, production: false, exit,
        };
        let (mut r, t) = (Restarts::default(), Instant::now());
        let crashed = state(false, false, Some(1), 0);
        assert_eq!(r.judge(&crashed, t), Verdict::Leave);
        assert_eq!(r.judge(&crashed, t + Duration::from_secs(99)), Verdict::Leave, "it was down before UanOps looked");
        let mut at = t;
        for wait in WAITS {
            r.judge(&state(true, false, None, 5), at);
            assert_eq!(r.judge(&crashed, at), Verdict::Leave);
            assert_eq!(r.judge(&crashed, at + Duration::from_millis(wait * 1000 - 1)), Verdict::Leave);
            at += Duration::from_secs(wait);
            assert_eq!(r.judge(&crashed, at), Verdict::Restart);
        }
        assert_eq!(r.judge(&crashed, at), Verdict::GiveUp);
        assert_eq!(r.judge(&crashed, at), Verdict::Leave);
        for ended in [state(false, true, None, 0), state(false, false, Some(0), 0)] {
            r.judge(&state(true, false, None, HEALTHY_MS + 1), at);
            r.judge(&ended, at);
            assert_eq!(r.judge(&ended, at + Duration::from_secs(99)), Verdict::Leave);
        }
    }

    #[test]
    fn settings_are_saved_and_checked() {
        let tmp = TempDir::new();
        let store = JsonStore::new(&tmp.0);
        store.save_registry(&Registry { categories: vec!["X".into()], projects: vec![project(&tmp, serde_json::json!({}))] }).unwrap();
        set(&store, "a", &Setting::Autostart(true)).unwrap();
        set(&store, "a", &Setting::env("KEY = a=b ").unwrap()).unwrap();
        let p = store.load_registry().unwrap().projects.remove(0);
        assert_eq!((p.autostart, p.env["KEY"].as_str()), (true, "a=b"));
        set(&store, "a", &Setting::Env("KEY".into(), None)).unwrap();
        assert!(store.load_registry().unwrap().projects[0].env.is_empty());
        for bad in ["PORT=1", "1A=x", "A B=x", "=x"] {
            assert!(set(&store, "a", &Setting::env(bad).unwrap()).is_err(), "{bad}");
        }
        assert!(Setting::env("novalue").is_err());
        let checking = || store.load_registry().unwrap().projects.remove(0).checking;
        set(&store, "a", &Setting::Check("Build".into(), false)).unwrap();
        set(&store, "a", &Setting::Allow("node sync.js".into(), true)).unwrap();
        assert!(checking().off.contains("Build") && checking().allowed.contains("node sync.js"));
        set(&store, "a", &Setting::OwnCheck(" build ".into(), Some(" make all ".into()))).unwrap();
        assert_eq!(checking().own["Build"], "make all", "the same check, however it is written");
        assert!(checking().off.is_empty(), "a new command is there to be run");
        set(&store, "a", &Setting::OwnCheck("Build".into(), None)).unwrap();
        set(&store, "a", &Setting::Allow("node sync.js".into(), false)).unwrap();
        assert!(checking().is_plain());
        for (name, command) in [("", "x"), ("a", " "), ("a", "x\ny"), ("a\tb", "x")] {
            assert!(set(&store, "a", &Setting::OwnCheck(name.into(), Some(command.into()))).is_err(), "{name:?} {command:?}");
        }
        assert!(set(&store, "nope", &Setting::Autostart(true)).is_err());
    }

    #[test]
    fn a_crash_is_noted_once_until_the_next_start() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        let p = project(&tmp, serde_json::json!({}));
        let down = |stopped, exit| ServiceState { id: p.id.clone(), cwd: p.path.clone(), port: p.port, pid: 9, alive: false, uptime_ms: 0, memory_kb: 0, cpu_ms: 0, stopped, production: false, exit };
        let look = |s: &ServiceState| {
            note_crashes(&d, std::slice::from_ref(&p), &[Some(s)]);
            d.events().iter().filter(|e| e.text.starts_with(CRASHED)).count()
        };
        assert_eq!([look(&down(true, None)), look(&down(false, Some(0)))], [0, 0], "stopped or finished is no crash");
        assert_eq!([look(&down(false, Some(1))), look(&down(false, Some(1)))], [1, 1]);
        note(&d, Area::Servers, Some(&p.id), How::Failed, "Could not start", "");
        note(&d, Area::Servers, Some(&p.id), How::Done, STOPPED, "");
        assert_eq!(look(&down(false, Some(1))), 1);
        note(&d, Area::Servers, Some(&p.id), How::Done, "Started", "");
        let d2 = JsonStore::new(&tmp.0);
        let (x, y) = (down(false, None), down(false, None));
        std::thread::scope(|t| {
            t.spawn(|| note_crashes(&d, std::slice::from_ref(&p), &[Some(&x)]));
            t.spawn(|| note_crashes(&d2, std::slice::from_ref(&p), &[Some(&y)]));
        });
        assert_eq!(look(&x), 2, "two windows note it once");
    }

    /// A repository whose filter leaves a mark as soon as Git looks at a changed file.
    fn repository(path: &str, planted: bool) {
        std::fs::create_dir_all(path).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(path).output().unwrap().status.success(), "{args:?}");
        git(&["init", "-q"]);
        std::fs::write(format!("{path}/a.txt"), "one").unwrap();
        std::fs::write(format!("{path}/.gitattributes"), "a.txt filter=mark\n").unwrap();
        git(&["add", "."]);
        if planted {
            git(&["config", "filter.mark.clean", "touch ran; cat"]);
            std::fs::write(format!("{path}/a.txt"), "two").unwrap();
        }
    }

    #[test]
    fn an_import_leaves_out_what_starts_programs_until_someone_agrees() {
        let tmp = TempDir::new();
        let at = |name: &str| format!("{}/{name}", tmp.0.display());
        repository(&at("clean"), false);
        repository(&at("planted"), true);
        let one = |id: &str| serde_json::json!({ "id": id, "name": id, "path": at(id), "port": 3000, "category": "X", "scripts": {} });
        let old = serde_json::json!({ "projects": [one("clean"), one("planted"), one("gone")] }).to_string();
        let (hosts, store) = (Hosts::new(None), JsonStore::new(tmp.0.join("data")));
        let take = |trust: &Trust| import_file(&hosts, &store, &old, &HostId::Local, trust).unwrap();
        let ids = || store.load_registry().unwrap().projects.into_iter().map(|p| p.id).collect::<Vec<_>>();

        let first = take(&Trust::Nobody);
        assert_eq!((first.added, ids()), (vec!["clean".to_string()], vec!["clean".to_string()]));
        let [planted, gone] = &first.waiting[..] else { panic!("{:?}", first.waiting) };
        assert_eq!((planted.id.as_str(), &planted.starts[..], &planted.problem), ("planted", &["filter.mark.clean = touch ran; cat".to_string()][..], &None));
        assert!(gone.id == "gone" && gone.starts.is_empty() && gone.problem.as_ref().unwrap().contains("no folder"), "{gone:?}");
        assert!(!std::path::Path::new(&at("planted/ran")).exists(), "it ran before anyone agreed");

        // Agreed to something else than what is there now.
        let other = Waiting { starts: vec!["filter.mark.clean = cat".into()], ..planted.clone() };
        assert_eq!(take(&Trust::Shown(&[other])).added, Vec::<String>::new());
        // No answer is no yes, also when the person ticked it.
        assert_eq!(take(&Trust::Shown(&[planted.clone(), gone.clone()])).added, ["planted"]);
        assert_eq!(ids(), ["clean", "planted"]);
        let last = take(&Trust::All);
        assert_eq!((last.added, last.waiting), (vec!["gone".to_string()], vec![]));
        // The mark does tell: this is what a look at the project does.
        crate::status::read(&LocalHost::new(), &store.load_registry().unwrap().projects[1]).unwrap();
        assert!(std::path::Path::new(&at("planted/ran")).exists(), "the test itself does not work");
    }
}
