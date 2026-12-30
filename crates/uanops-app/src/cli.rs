//! Command line verbs. Until the daemon exists these open the data folder directly.
use crate::AGENT;
use uanops_core::builds;
use uanops_core::leaks;
use uanops_core::add;
use uanops_core::control::{self, Action, Setting};
use uanops_core::events::{self, How};
use uanops_core::host::{Cancel, wsl};
use uanops_core::hosts::Hosts;
use uanops_core::packages::{self, Scan};
use uanops_core::patch;
use uanops_core::registry::{HostId, Imported, Prepare, Project, Registry};
use uanops_core::search;
use uanops_core::status::{self, Status};
use uanops_core::tools;
use uanops_core::store::{JsonStore, Store, data_dir};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Mutex;

pub const USAGE: &str = "usage: uanops <command>

  gui                                         open the desktop app (default)
  projects list [--status] [--json]           list projects; --status adds port and git state
  projects show <id> [--json]                 one project with its status
  projects add <folder> [--host wsl:<distro>] [--name <name>] [--category <category>] [--port <port>] [--trust] [--json]
                                              add a project; the rest comes from its package.json
  projects find <folder> [--host wsl:<distro>] [--add [--trust]] [--category <category>] [--json]
                                              the projects in a folder; --add adds those it can start
  projects import <hexops.config.json> [--host wsl:<distro>] [--trust]
                                              add the projects from the old HexOps
  projects import --from wsl:<distro> [--trust]   add the projects registered with UanOps inside a distro
  projects backup <id> [--to <folder>] [--yes] [--zip|--tar] [--without-env] [--whole] [--free] [--json]
                                              what a backup would hold; with --yes, make it. --whole takes the repository
                                              around it too, --free then removes what can be made again
  projects archive <id> [--to <folder>] [--yes] [--zip|--tar] [--links] [--offline | --keep-online <address>] [--json]
                                              what archiving a finished project means; with --yes, save it in one checked
                                              file, delete its folder and take it out of the list. --links goes on without
                                              what links outside the project lead to. If UanOps cannot tell, say whether its
                                              site is online: one that stays online is watched for known vulnerabilities
  projects archived [--json]                  the archived projects, and where their files are
  projects archived check                     look up the packages of those whose site is online
  projects archived offline <id> | online <id> [<address>]   say whether its site is online
  projects archived put-back|finish <id>      after archiving was cut off: give the folder its name back, or finish deleting it
  projects restore <file> [<new folder> [--trust]] [--host wsl:<distro>] [--json]
                                              check a backup; with a folder, restore it there and add the project
  projects start <id> [--production]          run its `dev` script, or build it and run `start`
  projects stop|restart <id>                  end it, or run it again in the same mode
  projects set <id> autostart|restart-on-crash on|off
  projects set <id> vercel on|off             whether to say that its folder is not linked to Vercel
  projects set <id> install-scripts main|ask|manager|never
                                              whether its packages may run a command when they are installed: as in the
                                              main settings, asked first, as the package manager would, or none
  projects set <id> safe-chain on|off         check what UanOps installs there for malware
  projects set <id> prepare off|security|routine
                                              updates made by themselves and left uncommitted: none, those that fix
                                              a vulnerability, or all but new major versions
  projects set <id> hold|release <package>    leave a package out of updates, or no longer
  projects set <id> env NAME=value            for its server, from the next start; `NAME` alone removes it
  projects checks <id> [--json]               what is run before and after its updates, and what is left out
  projects set <id> check NAME=<command>      a check of your own, or another command for one; `NAME` alone removes it
  projects set <id> check-on|check-off NAME
  projects set <id> allow-step|leave-out-step <step>
                                              lets a left out step run with checks, installs and prepared updates
  projects logs <id>                          the end of its output
  projects browser <id> [--json]              errors and warnings its pages gave in the browser (Next.js 16, in development)
  patches scan [<id>...] [--force] [--json]   look for updates and vulnerabilities; reuses recent scans
  patches list [<id>...] [--json]             what the last scans found, by package
  patches apply <id> [<package>...] [--json]  install updates in the project's folder and run its checks before and
                                              after; without packages, the security fixes that are not a new major
  patches undo|commit|pr <id>                 put it back; commit it; or commit on a new branch and open a pull request
                                              commit, pr and commit-all take --message <text> instead of the default
                                              message, and --no-list to leave out the packages and checks below it
  patches commit-all [<id>...] [--push] [--yes]
                                              commit every finished update that is fixed and passes its checks; those with
                                              a check that failed before too only when named; without --yes it only shows
                                              what it would do
  patches needed <id> [--json]                leaves out each override on a copy, to see which still keep a known
                                              vulnerability out. Changes nothing; npm and pnpm
  patches overrides <id> [--rule <rule>] [--yes] [--json]
                                              has CVE Lite fix the overrides it can, then installs and checks like an
                                              update; without --yes it only shows what it would do
  patches scripts <id> [--allow|--refuse|--forget <package>] [--all-projects] [--json]
                                              the install scripts of packages that wait for your answer, and your answers
  patches lint <id> [--like <project>] [--yes] [--json]
                                              sets up Biome where the lint script cannot run, with the settings of
                                              another project or its own; without --yes it only says what is wrong
  patches lint <id> --again | --warn <rule> | --off <rule>
                                              shows what Biome finds now, after changing one rule if you name it
  patches history <id> [--json]               the updates applied to a project
  patches changes <id> [--json]               what was changed in it, newest first: updates with their checks, and what was
                                              undone, committed or reinstalled
  packages find <name>[@<version>] [--json]   which projects have it, themselves or through others, as of the last scans
  packages find <CVE or GHSA number> [--json] which projects it affects, which have a version it does not, and which are unknown
  activity [<id>...] [--problems] [--json]    what UanOps did and noticed, newest first
  notifications list [--new] [--json]         crashes, updates that went wrong and new serious vulnerabilities
  notifications read|clear                    mark all of them as read, or take them off the list
  notifications test                          send a test to the webhook
  tools list [--host wsl:<distro>] [--json]   security tools and whether they are installed
  tools install <id> [--host wsl:<distro>]    into UanOps's own folder
  tools updates [--host wsl:<distro>] [--json]   newer versions of the tools UanOps installed
  tools update <id> [--now] [--host wsl:<distro>]   to the newest version, or back to the old one if that does not work;
                                              with --now also to one that is not two days old yet
  tools database [update | remove] [--host wsl:<distro>]   CVE Lite's own list of vulnerabilities: how old it is
  tools report <project> html | sarif | cyclonedx | spdx   what CVE Lite finds, or lists, as a file; add > and its name
  tools run <scanner> <project>... [--json]   has one tool, such as cve-lite, look at these projects now
  tools run gitleaks <project>... [--all] [--json]
                                              looks for secrets in the commits to push, or with --all in every commit
  tools log <scanner> <project> [--all] [--json]
                                              the tool's record of changes; --all adds what it saw, --json is the file
  release check [--json]                      whether a newer UanOps has been published
  settings list [--json]                      the choices for UanOps as a whole
  settings set <name> <value>                 change one; the window follows
  settings copies [--json]                    the copies of the list and settings, newest first
  settings copy                               make one now
  settings restore <copy> [--yes]             what restoring one changes; with --yes, do it
  schedule status|on|off                      whether the system runs what is due every hour while no window is open
  schedule run [--now]                        do what is due; --now does everything that is turned on
  vercel list <id> [--json]                   the latest deployments of a project that is linked to Vercel
  vercel link <id> [<project on Vercel>] [--team <team>] [--json]
                                              tell UanOps which project there a folder belongs to; without one, lists them.
                                              Deploys nothing and makes no new project on Vercel
  vercel deploy <id> [--production]           send its folder as it is, and wait until Vercel has built it
  check [--json]                              whether Node.js, Git and the package managers your projects use are there;
                                              ends with 1 when one is missing or too old
  check --has <program>                       whether this computer has node, npm, git, curl, pnpm, yarn or bun
  tidy [--json]                               what takes space and can be made again, on every machine with projects
  tidy <id>... --yes                          removes these; the ids are in the list
  hosts list [--json]                         this machine and its WSL distros
  mcp                                         lets a coding assistant look at the projects; the assistant starts it.
                                              `claude mcp add uanops -- <this program> mcp` adds it to Claude Code
  version                                     which UanOps this is
  agent --stdio                               serve this machine to another UanOps";

/// 0 when done, 1 when it failed, 2 when the command line was wrong.
pub fn main(verb: fn(&[String]) -> Result<(), Fail>, args: &[String]) -> i32 {
    if cfg!(target_os = "macos") {
        eprintln!("uanops: {}\n", uanops_core::NEW_ON_MAC);
    }
    match verb(args) {
        Ok(()) => 0,
        Err(Fail::Usage(e)) => {
            eprintln!("{e}\n\n{USAGE}");
            2
        }
        Err(Fail::Failed(e)) => {
            eprintln!("uanops: {e}");
            1
        }
    }
}

pub enum Fail {
    Usage(String),
    Failed(String),
}
impl From<String> for Fail {
    fn from(e: String) -> Self {
        Self::Failed(e)
    }
}

/// What UanOps needs, on each machine with projects.
pub fn check(args: &[String]) -> Result<(), Fail> {
    if let [has, name] = args && has == "--has" {
        return if uanops_core::needs::has(name)? { println!("{name} is there"); Ok(()) } else { Err(Fail::Failed(format!("{name} is not installed"))) };
    }
    let json = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => false,
        ["--json"] => true,
        _ => return Err(Fail::Usage("expected `check` or `check --json`".into())),
    };
    let store = JsonStore::new(data_dir()?);
    let all = uanops_core::needs::look(&Hosts::new(AGENT), &store.load_registry()?.projects, false);
    if json {
        println!("{}", json!(all));
    }
    let mut wrong = false;
    for m in &all {
        wrong |= m.problem.is_some() || m.programs.iter().any(|p| p.version.is_none() || !p.too_old_for.is_empty());
        if json {
            continue;
        }
        println!("{}", match &m.host { HostId::Local => "This computer".into(), HostId::Wsl(d) => d.clone() });
        if let Some(e) = &m.problem {
            println!("  could not look there: {e}");
        }
        for p in &m.programs {
            println!("  {:<9} {}", p.name, match p.version.as_deref() { None => format!("not installed. Get it from {}", p.site), Some("") => "installed".into(), Some(v) => v.into() });
            if p.version.is_none() && !p.used_by.is_empty() {
                println!("            used by {}", p.used_by.join(", "));
            }
            for (who, range) in &p.too_old_for {
                println!("            {who} asks for {range}, which is newer");
            }
        }
    }
    #[cfg(all(target_os = "linux", feature = "gui"))]
    if let Some(why) = uanops_core::desktop::trouble() {
        // Of no use on a computer without a desktop, where only the commands are used.
        wrong |= uanops_core::desktop::here();
        if !json {
            println!("The window\n  {why}");
        }
    }
    if wrong { Err(Fail::Failed("not everything UanOps and your projects need is there".into())) } else { Ok(()) }
}

pub fn tidy(args: &[String]) -> Result<(), Fail> {
    use uanops_core::tidy::{Kind, look, remove, size};
    if let Some(odd) = args.iter().find(|a| a.starts_with('-') && !["--json", "--yes"].contains(&a.as_str())) {
        return Err(Fail::Usage(format!("`{odd}` is not an option of `tidy`")));
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let wanted: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let (store, hosts) = (JsonStore::new(data_dir()?), Hosts::new(AGENT));
    let found = look(&hosts, &store, &store.load_registry()?, &Cancel::default(), &|_, _| {});
    if wanted.is_empty() {
        if has("--yes") {
            return Err(Fail::Usage("say which, with the ids `uanops tidy` lists".into()));
        }
        if has("--json") {
            println!("{}", json!(found));
            return Ok(());
        }
        for kind in Kind::ALL {
            let these: Vec<_> = found.things.iter().filter(|t| t.kind == kind).collect();
            if these.is_empty() { continue }
            let kb: u64 = these.iter().filter_map(|t| t.kb).sum();
            println!("{}{}. {}", kind.name(), if kb > 0 { format!(" ({})", size(kb)) } else { String::new() }, kind.after());
            for t in these {
                println!("  {:<40} {:>9}  {}{}", t.id, t.kb.map_or(String::new(), size), t.blocked.as_ref().map_or(String::new(), |w| format!("[{w}] ")), if t.note.is_empty() { &t.what } else { &t.note });
            }
        }
        found.glances.iter().for_each(|g| println!("  {:<40} {}", g.project, g.text));
        found.problems.iter().for_each(|e| eprintln!("{e}"));
        return Ok(());
    }
    let mut these = Vec::new();
    for id in wanted {
        these.push(found.things.iter().find(|t| t.id == *id).ok_or(format!("there is no `{id}` to remove"))?);
    }
    if !has("--yes") {
        these.iter().for_each(|t| println!("Would remove {} ({})", t.id, t.kb.map_or(t.what.clone(), size)));
        println!("Add --yes to do it.");
        return Ok(());
    }
    let mut failed = 0;
    for t in these {
        match remove(&hosts, &store, t, &Cancel::default()) {
            Ok(kb) => println!("Removed {}{}", t.id, if kb > 0 { format!(", {}", size(kb)) } else { String::new() }),
            Err(e) => { failed += 1; eprintln!("{}: {e}", t.id) }
        }
    }
    if failed > 0 { Err(Fail::Failed(format!("{failed} not removed"))) } else { Ok(()) }
}

pub fn mcp(args: &[String]) -> Result<(), Fail> {
    use std::io::IsTerminal;
    if !args.is_empty() {
        return Err(Fail::Usage("`mcp` takes nothing else".into()));
    }
    if std::io::stdin().is_terminal() {
        let program = uanops_core::program()?;
        eprintln!("An assistant starts this by itself. To add it to Claude Code:\n\n  {}", uanops_core::mcp::command(&program.display().to_string(), false));
        return Ok(());
    }
    Ok(uanops_core::mcp::serve(std::io::stdin().lock(), std::io::stdout(), Hosts::new(AGENT), JsonStore::new(data_dir()?))?)
}

pub fn tools(args: &[String]) -> Result<(), Fail> {
    let (mut words, mut json, mut every, mut early, mut host) = (Vec::new(), false, false, false, HostId::Local);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--now" => early = true,
            "--all" => every = true,
            "--host" => host = it.next().ok_or(Fail::Usage("--host needs a value".into()))?.parse().map_err(Fail::Usage)?,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            w => words.push(w),
        }
    }
    let host = Hosts::new(AGENT).get(&host)?;
    match words[..] {
        ["list"] => {
            for t in tools::all() {
                let there = tools::installed(host.as_ref(), t)?;
                if json {
                    println!("{}", json!({ "id": t.id, "name": t.name, "installed": there, "network": t.network }));
                } else {
                    println!("{:<12} {:<14} {}. {}", t.id, if there { "installed" } else { "not installed" }, t.does, t.network);
                }
            }
        }
        ["install", id] => {
            let t = tools::about(id).ok_or(format!("no tool `{id}`; `tools list` shows them all"))?;
            let store = JsonStore::new(data_dir()?);
            events::told(&store, events::Area::Security, None, &format!("Installed {}", t.name), &format!("Could not install {}", t.name), tools::install(host.as_ref(), t, &Cancel::default()))?;
            println!("Installed {} {}", t.name, t.version);
        }
        ["updates"] => {
            for t in tools::all() {
                let Some(now) = tools::version(host.as_ref(), t)? else { continue };
                let n = tools::newer(host.as_ref(), t, &now, &Cancel::default())?;
                if json {
                    println!("{}", json!({ "id": t.id, "installed": now, "newer": n.to, "too_new": n.soon }));
                } else {
                    let soon = n.soon.map(|x| format!("{} came out {} and is offered once it is two days old", x.version, ago(x.out_ms)));
                    let says: Vec<String> = n.to.map(|v| format!("{v} is out")).into_iter().chain(soon).collect();
                    println!("{:<12} {now:<10} {}", t.id, if says.is_empty() { "up to date".into() } else { says.join("; ") });
                }
            }
        }
        ["update", id] => {
            let t = tools::about(id).ok_or(format!("no tool `{id}`; `tools list` shows them all"))?;
            let now = tools::version(host.as_ref(), t)?.ok_or(format!("UanOps has not installed {} there; `tools install {id}` does", t.name))?;
            let n = tools::newer(host.as_ref(), t, &now, &Cancel::default())?;
            match n.soon.as_ref().filter(|_| early).map(|x| x.version.clone()).or(n.to) {
                None if n.soon.is_some() => println!("{} came out {}. Bad versions are usually found within two days; add --now to install it anyway", n.soon.as_ref().map_or("", |x| &x.version), ago(n.soon.as_ref().map_or(0, |x| x.out_ms))),
                None => println!("{} {now} is the newest", t.name),
                Some(to) => {
                    let store = JsonStore::new(data_dir()?);
                    events::told(&store, events::Area::Security, None, &format!("Updated {} to {to}", t.name), &format!("Could not update {}", t.name), tools::update(host.as_ref(), t, &to, &Cancel::default()))?;
                    println!("Updated {} from {now} to {to}", t.name);
                }
            }
        }
        ["database", ref what @ ..] if matches!(what, [] | ["update"] | ["remove"]) => {
            let store = JsonStore::new(data_dir()?);
            match what {
                ["update"] => events::told(&store, events::Area::Security, None, "Updated CVE Lite's database", "Could not update CVE Lite's database", tools::update_base(host.as_ref(), &Cancel::default()))?,
                ["remove"] => events::told(&store, events::Area::Security, None, "Removed CVE Lite's database", "Could not remove CVE Lite's database", tools::remove_base(host.as_ref()))?,
                _ => {}
            }
            let (at, used) = (tools::base(host.as_ref())?, store.load_settings()?.rules.offline);
            if json {
                println!("{}", json!({ "updated_ms": at, "used": used }));
            } else {
                println!("{}. Scans {} it.", at.map_or("No database there".into(), |t| format!("Database updated {} ago", ago(t).trim())), if used { "use" } else { "do not use" });
            }
        }
        ["report", project, form] => {
            let what = tools::Paper::ALL.into_iter().find(|w| w.id() == form).ok_or(Fail::Usage("a report is html, sarif, cyclonedx or spdx".into()))?;
            let store = JsonStore::new(data_dir()?);
            let all = store.load_registry()?.projects;
            let p = tools::equipped(&store, all.iter().find(|p| p.id == *project).ok_or(format!("no project `{project}`; `projects list` shows them all"))?)?;
            print!("{}", tools::paper(Hosts::new(AGENT).get(&p.host)?.as_ref(), &p, what, &Cancel::default())?);
        }
        ["log", id, project] => {
            let t = tools::scanner(id).filter(|t| t.mends()).ok_or(format!("`{id}` keeps no record; `tools list` shows the tools"))?.about();
            let store = JsonStore::new(data_dir()?);
            if json {
                print!("{}", store.load_record(t.id, project)?);
            } else {
                changes(&store, project, every)?;
            }
        }
        ["run", "gitleaks", ref ids @ ..] if !ids.is_empty() => {
            let all = JsonStore::new(data_dir()?).load_registry()?.projects;
            let hosts = Hosts::new(AGENT);
            let picked = ids.iter().map(|id| all.iter().find(|p| p.id == **id).ok_or(format!("no project `{id}`; `projects list` shows them all"))).collect::<Result<Vec<_>, _>>()?;
            let (mut failed, mut hit) = (0, 0);
            for p in picked {
                let reach = if every { leaks::Reach::All } else { leaks::Reach::ToPush };
                match hosts.get(&p.host).and_then(|h| leaks::look(h.as_ref(), &JsonStore::new(data_dir()?), p, reach, &Cancel::default())) {
                    Ok(found) => {
                        hit += usize::from(!found.is_empty());
                        if json {
                            println!("{}", json!({ "project": p.id, "found": found }));
                        } else {
                            println!("{}: {}", p.name, if found.is_empty() { "nothing found".into() } else { leaks::count(found.len()) });
                            found.iter().for_each(|l| println!("  {}  {}  commit {}", l.place(), l.rule, l.short()));
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!("{}: {e}", p.name);
                    }
                }
            }
            if failed > 0 {
                return Err(format!("{failed} projects could not be looked at").into());
            }
            if hit > 0 {
                return Err(format!("{hit} projects may have a secret in their commits").into());
            }
        }
        ["run", id, ref ids @ ..] if !ids.is_empty() => {
            let t = tools::scanner(id).ok_or(format!("no scanner `{id}`; `tools list` shows the tools"))?.about();
            let store = JsonStore::new(data_dir()?);
            let all = store.load_registry()?.projects;
            let hosts = Hosts::new(AGENT);
            let mut failed = 0;
            // All of them known before the first is looked at.
            let picked = ids.iter().map(|id| all.iter().find(|p| p.id == **id).ok_or(format!("no project `{id}`; `projects list` shows them all"))).collect::<Result<Vec<_>, _>>()?;
            for p in picked {
                let looked = hosts.get(&p.host).and_then(|h| packages::scan_with(h.as_ref(), &store, p, id, &Cancel::default()));
                match looked.and_then(|s| match s.failed(t) { Some(e) => Err(e.to_string()), None => Ok(s) }) {
                    Ok(s) if json => println!("{}", json!({ "project": p.id, "findings": s.found_by(t.name).collect::<Vec<_>>(), "overrides": s.hygiene, "problems": s.problems })),
                    Ok(s) => print_found(p, &s, t),
                    Err(e) => {
                        failed += 1;
                        eprintln!("{}: {e}", p.name);
                    }
                }
            }
            if failed > 0 {
                return Err(format!("{failed} projects could not be scanned").into());
            }
        }
        _ => return Err(Fail::Usage("expected `tools list`, `tools install <id>`, `tools updates`, `tools update <id>`, `tools database`, `tools report <project> <kind>`, `tools run <scanner> <project>...` or `tools log <scanner> <project>`".into())),
    }
    Ok(())
}

/// What one tool found in a project.
fn print_found(p: &Project, s: &Scan, t: &tools::About) {
    println!("{}, {} {}", p.name, t.name, if s.tools.get(t.id) == Some(&tools::Fared::Nothing) { "found nothing it can look at" } else { "looked" });
    for f in s.found_by(t.name) {
        println!("  {:<9} {} {}", f.severity.word(), f.package, f.current.as_deref().unwrap_or(""));
        for a in f.advisories.iter().filter(|a| a.seen_by.iter().any(|b| b == t.name)) {
            println!("            {}: {}{}", a.number().unwrap_or("no number"), a.title, if a.early { " (new, not in the OSV database yet)" } else { "" });
        }
        for u in packages::updates(p, s).iter().filter(|u| u.package == f.package) {
            println!("            {}", u.held_why().unwrap_or_else(|| u.to.as_ref().map_or("No fixed version yet".into(), |v| format!("Fixed in {v}"))));
        }
    }
    let (counted, not) = uanops_core::alarms::sorted(&s.hygiene, &p.false_alarms);
    for h in &counted {
        println!("  {:<9} override {} ({}): {}", h.severity.word(), h.package, h.rule, h.message);
    }
    for (h, m) in &not {
        println!("  False alarm, as you marked it: override {} ({}). {}", m.key, h.rule, m.reason);
    }
    for e in &s.problems {
        println!("  Not everything could be checked: {e}");
    }
    println!("  {} vulnerable, {} about overrides", s.found_in(t.name), counted.len());
}

pub fn activity(args: &[String]) -> Result<(), Fail> {
    let (mut ids, mut json, mut problems) = (Vec::new(), false, false);
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "--problems" => problems = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            id => ids.push(id),
        }
    }
    let mut all = JsonStore::new(data_dir()?).events();
    all.retain(|e| (!problems || e.how != How::Done) && (ids.is_empty() || e.project.as_deref().is_some_and(|p| ids.contains(&p))));
    if json {
        println!("{}", serde_json::to_string_pretty(&all).unwrap());
        return Ok(());
    }
    for e in all.iter().take(200) {
        println!("{:>5}  {:<28} {}{}", ago(e.at_ms), e.project.as_deref().unwrap_or(""), if e.how == How::Failed { "FAILED: " } else { "" }, e.text);
        e.detail.lines().for_each(|l| println!("{:36}{l}", ""));
    }
    Ok(())
}

pub fn packages_verb(args: &[String]) -> Result<(), Fail> {
    let (json, words): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| *a == "--json");
    let [verb, what] = words[..] else { return Err(Fail::Usage("expected `packages find <name>[@<version>]|<CVE or GHSA number>`".into())) };
    if verb != "find" {
        return Err(Fail::Usage(format!("`packages {verb}` is not a command")));
    }
    let (name, version) = match what.rfind('@') { Some(i) if i > 0 => (&what[..i], Some(&what[i + 1..])), _ => (what.as_str(), None) };
    let store = JsonStore::new(data_dir()?);
    let projects = store.load_registry()?.projects;
    let scans: Vec<(&str, Scan)> = projects.iter().filter_map(|p| Some((p.id.as_str(), store.load_scan(&p.id)?))).collect();
    let all: Vec<(&str, Option<&Scan>)> = projects.iter().map(|p| (p.id.as_str(), scans.iter().find(|(id, _)| *id == p.id).map(|x| &x.1))).collect();
    if search::is_id(what) {
        return vulnerability(&all, what, !json.is_empty());
    }
    let newest = search::newest(scans.iter().map(|x| &x.1), name);
    let mut found = packages::used(scans.iter().map(|(id, s)| (*id, s))).into_iter().find(|u| u.package == name).map_or(Vec::new(), |u| u.uses);
    found.retain(|u| version.is_none_or(|v| u.version.as_deref() == Some(v)));
    let unknown = search::unknown(&all);
    let unread: Vec<&str> = unknown.iter().map(|u| u.0).filter(|id| !scans.iter().any(|(s, _)| s == id)).collect();
    let partly: Vec<&str> = unknown.iter().map(|u| u.0).filter(|id| !unread.contains(id)).collect();
    if !json.is_empty() {
        println!("{}", serde_json::to_string_pretty(&json!({ "uses": found, "newest": newest, "not_scanned": unread, "not_scanned_completely": partly })).unwrap());
        return Ok(());
    }
    for u in &found {
        println!("{:<28} {:<14} {}{}", u.project, u.version.as_deref().unwrap_or("not locked"), u.range.as_deref().unwrap_or("through others"), u.severity.map_or(String::new(), |s| format!("  {}", s.word())));
    }
    println!("{} of {} scanned projects have {what}.", found.iter().map(|u| &u.project).collect::<std::collections::BTreeSet<_>>().len(), scans.len());
    if let Some(v) = newest {
        println!("The newest version is {v}.");
    }
    if !unread.is_empty() {
        println!("Not scanned, so not known: {}", unread.join(", "));
    }
    if !partly.is_empty() {
        println!("Not scanned completely, so not certain: {}", partly.join(", "));
    }
    Ok(())
}

/// Which projects a vulnerability affects, as far as their last scans can tell.
fn vulnerability(all: &[(&str, Option<&Scan>)], id: &str, json: bool) -> Result<(), Fail> {
    let found = search::vulnerability(all, id);
    if json {
        println!("{}", serde_json::to_string_pretty(&json!({ "vulnerability": found, "not_certain": search::unknown(all).iter().map(|u| u.0).collect::<Vec<_>>() })).unwrap());
        return Ok(());
    }
    let Some(v) = found else {
        println!("No scan reports {id}. That does not show that no project is affected.");
        return Ok(());
    };
    println!("{}: {} ({}, in {})", v.ids.join(", "), v.title, v.severity.word(), v.packages.join(", "));
    for h in &v.projects {
        let standing = match h.standing { search::Standing::Affected => "affected", search::Standing::Unknown => "unknown", search::Standing::NotAffected => "not affected" };
        let copies: Vec<String> = h.copies.iter().map(|(n, v)| if v.is_empty() { n.clone() } else { format!("{n} {v}") }).collect();
        println!("{:<28} {:<13} {:<28} {}", h.project, standing, copies.join(", "), h.note);
    }
    println!("{} without the package.", v.without);
    Ok(())
}

pub fn notifications(args: &[String]) -> Result<(), Fail> {
    use uanops_core::notices::{self, Mark};
    let store = JsonStore::new(data_dir()?);
    let events = store.events();
    let newest = events.first().map_or(0, |e| e.at_ms);
    match args.first().map(String::as_str) {
        Some("list") if args[1..].iter().all(|a| ["--new", "--json"].contains(&a.as_str())) => {
            let has = |f: &str| args.iter().any(|a| a == f);
            let marks = store.load_notices()?;
            let all: Vec<_> = marks.list(&events).into_iter().map(|(e, k)| (e, k, marks.is_new(e))).filter(|x| x.2 || !has("--new")).collect();
            if has("--json") {
                let all: Vec<_> = all.iter().map(|(e, k, new)| json!({ "event": e, "kind": k, "new": new })).collect();
                println!("{}", serde_json::to_string_pretty(&all).unwrap());
                return Ok(());
            }
            for (e, _, new) in &all {
                println!("{:<4} {:>5}  {:<28} {}", if *new { "new" } else { "" }, ago(e.at_ms), e.project.as_deref().unwrap_or(""), e.text);
                e.detail.lines().for_each(|l| println!("{:41}{l}", ""));
            }
        }
        Some("read") if args.len() == 1 => notices::mark(&store, &Mark::ReadTo(newest))?,
        Some("clear") if args.len() == 1 => notices::mark(&store, &Mark::GoneTo(newest))?,
        Some("test") if args.len() == 1 => {
            let hook = store.load_settings()?.webhook;
            if hook.url.is_empty() {
                return Err(Fail::Failed("there is no webhook; `settings set webhook -` sets one".into()));
            }
            notices::test(&hook)?;
            println!("sent to {}", hook.host());
        }
        _ => return Err(Fail::Usage("expected `notifications list`, `read`, `clear` or `test`".into())),
    }
    Ok(())
}
fn ago(ms: u64) -> String {
    match packages::now_ms().saturating_sub(ms) / 60_000 { m @ 0..60 => format!("{m}m"), m @ 60..1440 => format!("{}h", m / 60), m => format!("{}d", m / 1440) }
}
pub fn settings(args: &[String]) -> Result<(), Fail> {
    use uanops_core::copies;
    use uanops_core::settings::{Change, NAMES, change};
    let store = JsonStore::new(data_dir()?);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["list", "--json"] => {
            let s = store.load_settings()?;
            let mut all = serde_json::to_value(&s).unwrap();
            // The address itself is as good as a password.
            all["webhook"]["url"] = json!(s.webhook.host());
            println!("{all}");
        }
        ["list"] => {
            let s = store.load_settings()?;
            let on = |x: bool| if x { "on" } else { "off" }.to_string();
            let time = |n: u64| if n < 60 { format!("{n}s") } else { format!("{}m", n / 60) };
            let set = |all: &std::collections::BTreeSet<String>| if all.is_empty() { "off".to_string() } else { all.iter().cloned().collect::<Vec<_>>().join(",") };
            // One for each name, in the same order.
            let now: [String; NAMES.len()] = [time(s.status_secs), format!("{}h", s.reuse_hours), if s.scan_hours == 0 { "never".into() } else { format!("{}h", s.scan_hours) }, format!("{}h", s.hour), if s.ports.is_empty() { "off".into() } else { uanops_core::settings::span(&s.ports) }, if s.backups.is_empty() { "off".into() } else { s.backups.clone() }, if s.zip { "zip" } else { "tar.gz" }.into(), s.editor.command().into(),
                s.terminal.id().into(), on(s.companions.contains("claude-desktop")), on(s.companions.contains("orca")), on(s.companions.contains("hermes")), on(s.vercel), on(!s.off.contains("cve-lite")), on(s.new_gates.contains("safe-chain")), on(s.gitleaks),
                on(s.rules.offline), if s.rules.osv.is_empty() { "off".into() } else { s.rules.osv.clone() }, s.rules.age_hours.map_or("own".into(), |h| format!("{h}h")), set(&s.rules.free), set(&s.rules.registries), on(s.rules.encoded), on(s.rules.strict), on(s.rules.block), s.rules.build_rule.id().into(), if s.light { "light" } else { "dark" }.into(),
                if s.webhook.url.is_empty() { "off".into() } else { s.webhook.host().to_string() }, on(s.webhook.crashes), on(s.webhook.critical), on(s.summary)];
            for ((name, says), now) in NAMES.iter().zip(now) {
                println!("{name:<20} {now:<18} {says}");
            }
        }
        ["set", name, value] => {
            let mut typed = String::new();
            if (name, value) == ("webhook", "-") {
                std::io::stdin().read_line(&mut typed).map_err(|e| e.to_string())?;
                if typed.trim().is_empty() {
                    return Err(Fail::Failed("no address was given".into()));
                }
            }
            let s = change(&store, &Change::parse(name, if typed.is_empty() { value } else { &typed }).map_err(Fail::Usage)?)?;
            println!("{name} is now {}", if name == "webhook" && !s.webhook.url.is_empty() { s.webhook.host() } else { value });
        }
        ["copies"] => {
            let all = copies::list(&store)?;
            if all.is_empty() { println!("There are none yet."); }
            for k in all { println!("{:<40} {:>4} {}", k.file, k.projects, if k.projects == 1 { "project" } else { "projects" }); }
        }
        ["copies", "--json"] => println!("{}", serde_json::to_string_pretty(&copies::list(&store)?).unwrap()),
        ["copy"] => println!("{}", if copies::make(&store, uanops_core::packages::now_ms())? { "Made a copy of the list and settings." } else { "The last copy is the same already." }),
        ["restore", file, ref rest @ ..] if rest.is_empty() || rest == ["--yes"] => {
            let yes = !rest.is_empty();
            let c = if yes { copies::restore(&store, file, uanops_core::packages::now_ms())? } else { copies::compare(&store, file)? };
            let say = |what: &str, all: &[String]| if !all.is_empty() { println!("{what}: {}", all.join(", ")) };
            say("Back in the list", &c.back);
            say("With their own settings of then", &c.changed);
            say("Not in the copy, and staying", &c.stay);
            if c.settings { println!("The settings of UanOps become as they were."); }
            if c.archives > 0 { println!("Archives back in the list: {}", c.archives); }
            say("To be entered again, because copies hold no secrets", &c.enter);
            println!("{}", if c.is_none() { "Nothing changes: all of it is as it was then." } else if yes { "Restored." } else { "Nothing was changed. Add --yes to do it." });
        }
        _ => return Err(Fail::Usage("expected `settings list`, `set <name> <value>`, `copies`, `copy` or `restore <copy>`".into())),
    }
    Ok(())
}
pub fn release(args: &[String]) -> Result<(), Fail> {
    let json = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["check"] => false,
        ["check", "--json"] => true,
        _ => return Err(Fail::Usage("expected `release check`".into())),
    };
    let new = uanops_core::release::newer(uanops_core::VERSION)?;
    if json {
        println!("{}", json!({ "running": uanops_core::VERSION, "newer": new }));
    } else {
        match new {
            Some(r) => println!("UanOps {} is out, this is {}: {}", r.version, uanops_core::VERSION, r.url),
            None => println!("No newer release than this one, {}", uanops_core::VERSION),
        }
    }
    Ok(())
}

fn link_vercel(words: &[&str]) -> Result<(), Fail> {
    use uanops_core::vercel;
    let (mut rest, mut team, mut json) = (Vec::new(), None, false);
    let mut it = words.iter();
    while let Some(w) = it.next() {
        match *w {
            "--team" => team = Some(*it.next().ok_or(Fail::Usage("--team needs a value".into()))?),
            "--json" => json = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            w => rest.push(w),
        }
    }
    let (id, name) = match rest[..] {
        [id] => (id, None),
        [id, name] => (id, Some(name)),
        _ => return Err(Fail::Usage("expected `vercel link <id> [<project on Vercel>] [--team <team>]`".into())),
    };
    let store = JsonStore::new(data_dir()?);
    let p = store.load_registry()?.projects.into_iter().find(|p| p.id == id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?;
    let host = Hosts::new(AGENT).get(&p.host)?;
    let mut teams = vercel::teams(host.as_ref(), &p)?;
    if let Some(want) = team {
        teams.retain(|t| [&t.slug, &t.name, &t.id].iter().any(|x| x.as_str() == want));
        if teams.is_empty() {
            return Err(format!("no team `{want}` on Vercel").into());
        }
    }
    let mut all = Vec::new();
    for t in teams {
        for site in vercel::sites(host.as_ref(), &p, &t)? {
            all.push((t.clone(), site));
        }
    }
    let Some(name) = name else {
        if json {
            println!("{}", json!(all.iter().map(|(t, s)| json!({ "team": t.slug, "project": s.name, "url": s.url })).collect::<Vec<_>>()));
        } else {
            for (t, s) in &all { println!("{:<32} {:<24} {}", s.name, t.slug, s.url); }
        }
        return Ok(());
    };
    all.retain(|(_, s)| s.name == name || s.id == name);
    match &all[..] {
        [] => Err(format!("no project `{name}` on Vercel; `vercel link {id}` lists them").into()),
        [(team, site)] => {
            vercel::link(host.as_ref(), &store, &p, team, site)?;
            if json { println!("{}", json!({ "id": id, "team": team.slug, "project": site.name })) } else { println!("Linked {} to {} of {}", p.name, site.name, team.name) }
            Ok(())
        }
        _ => Err(format!("more than one team has a project `{name}`; say which with --team").into()),
    }
}

pub fn vercel(args: &[String]) -> Result<(), Fail> {
    use uanops_core::vercel;
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if words.first() == Some(&"link") {
        return link_vercel(&words[1..]);
    }
    let (id, flag) = match words[..] {
        ["list" | "deploy", id] => (id, false),
        ["list", id, "--json"] | ["deploy", id, "--production"] => (id, true),
        _ => return Err(Fail::Usage("expected `vercel list <id> [--json]`, `vercel link <id>` or `vercel deploy <id> [--production]`".into())),
    };
    let store = JsonStore::new(data_dir()?);
    let p = store.load_registry()?.projects.into_iter().find(|p| p.id == id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?;
    let host = Hosts::new(AGENT).get(&p.host)?;
    if words[0] == "deploy" {
        println!("{}", vercel::deploy(host.as_ref(), &store, &p, flag)?);
        return Ok(());
    }
    let all = vercel::deployments(host.as_ref(), &p)?;
    if flag {
        println!("{}", serde_json::to_string_pretty(&all).unwrap());
        return Ok(());
    }
    for d in &all {
        println!("{:>5}  {:<10} {:<11} {:<20} {}", ago(d.at_ms), format!("{:?}", d.stage).to_lowercase(), d.target, d.branch, if d.title.is_empty() { &d.url } else { &d.title });
    }
    Ok(())
}

pub fn schedule(args: &[String]) -> Result<(), Fail> {
    use uanops_core::schedule::{Told, run};
    use uanops_core::{notices, wake};
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["tick", "--data", dir] = words[..] {
        // SAFETY: nothing else runs yet that could read it.
        unsafe { std::env::set_var("UANOPS_DATA_DIR", dir) };
    }
    let store = JsonStore::new(data_dir()?);
    let (tick, now) = match words[..] {
        ["on" | "off"] => {
            wake::set(&store, words[0] == "on")?;
            println!("{}", if words[0] == "on" { "The system now runs what is due every hour, also while no window is open." } else { "Only an open window keeps to the schedule now." });
            return Ok(());
        }
        // Only for the uninstaller.
        ["leave"] => return Ok(wake::leave(&store)?),
        ["status"] => {
            let (s, projects) = (store.load_settings()?, store.load_registry()?.projects);
            let entered = wake::is_on(uanops_core::store::other_dir().as_deref());
            println!("While no window is open: {}", match (s.background, entered) { (true, true) => "on", (false, false) => "off", (true, false) => "on, but the system no longer has it; `schedule on` enters it again", (false, true) => "off, but the system still has it; `schedule off` removes it" });
            println!("Scans: {}", if s.scan_hours == 0 { "never".into() } else { format!("every {} hours", s.scan_hours) });
            let on: Vec<String> = projects.iter().filter(|p| p.prepare != Prepare::Off).map(|p| format!("{} ({})", p.id, p.prepare.id())).collect();
            println!("Prepared updates, from {}:00: {}", s.hour, if on.is_empty() { "none".into() } else { on.join(", ") });
            println!("Weekly summary: {}", if !s.summary { "off" } else if s.webhook.url.is_empty() { "on, but there is no webhook" } else { "Mondays" });
            return Ok(());
        }
        ["tick"] | ["tick", "--data", _] => (true, false),
        ["run"] => (false, false),
        ["run", "--now"] => (false, true),
        _ => return Err(Fail::Usage("expected `schedule status`, `on`, `off` or `run`".into())),
    };
    if tick && !store.load_settings()?.background {
        return Ok(());
    }
    let Some(_lock) = store.lock_schedule()? else {
        return if tick { Ok(()) } else { Err(Fail::Failed("an open window, or the system, is keeping to the schedule right now".into())) };
    };
    notices::begin(&store)?;
    let done = run(&Hosts::new(AGENT), &store, true, now, &Cancel::default(), &|t| if !tick {
        match t {
            Told::ScanBegun(_) | Told::Watched => {}
            Told::Scanned(p, r) => eprintln!("{}: {}", p.name, r.map_or_else(|e| format!("not scanned: {e}"), |_| "scanned".into())),
            Told::Begun(p) => eprintln!("{}: updating", p.name),
            Told::Step(p, patch::Said::Step(t)) => eprintln!("{}: {t}", p.name),
            Told::Step(p, patch::Said::Result(t)) => eprintln!("{}:   {t}", p.name),
            Told::Ended(p, r) => eprintln!("{}: {}", p.name, r.map_or_else(|e| e, |_| "ready to try".into())),
        }
    });
    // Whatever happened, the alerts about it are due.
    notices::send_due(&store, &store.load_settings()?.webhook)?;
    let done = done?;
    if !tick {
        done.ready.iter().for_each(|l| println!("Ready to try: {l}"));
        done.left.iter().for_each(|l| println!("Left as it was: {l}"));
        println!("Scanned {}. {}", done.scanned, if done.summary { "Sent the weekly summary." } else { "" });
    }
    Ok(())
}
pub fn hosts(args: &[String]) -> Result<(), Fail> {
    let json = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["list"] => false,
        ["list", "--json"] => true,
        _ => return Err(Fail::Usage("expected `hosts list`".into())),
    };
    let mut all = vec!["local".to_string()];
    match wsl::distros() {
        Ok(d) => all.extend(d.into_iter().map(|d| HostId::Wsl(d).to_string())),
        Err(e) => eprintln!("uanops: {e}"),
    }
    if json { println!("{}", json!(all)) } else { println!("{}", all.join("\n")) }
    Ok(())
}

/// `projects backup`, `restore`, `archive` and `archived`.
fn backup(args: &[String]) -> Result<(), Fail> {
    use uanops_core::archive;
    use uanops_core::backup::{self, Wish};
    use uanops_core::tidy::size;
    let (mut words, mut json, mut yes, mut trust, mut wish, mut to, mut host) = (Vec::new(), false, false, false, Wish { env: true, ..Wish::default() }, None, HostId::Local);
    use uanops_core::online::{self, Answer, Found, Online};
    let (mut free, mut kind, mut links, mut says) = (false, None, false, None);
    let archiving = args[0].starts_with("archive");
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--yes" => yes = true,
            "--trust" => trust = true,
            "--links" if archiving => links = true,
            "--offline" if archiving => says = Some(Answer::Offline),
            "--keep-online" if archiving => says = Some(Answer::Keep(it.next().ok_or(Fail::Usage("--keep-online needs the address".into()))?.clone())),
            "--without-env" | "--whole" | "--free" if archiving => return Err(Fail::Usage(format!("`{a}` is not for archiving: everything is saved, and the folder goes"))),
            "--without-env" => wish.env = false,
            "--whole" => wish.whole = true,
            "--free" => free = true,
            "--zip" => kind = Some(true),
            "--tar" => kind = Some(false),
            "--to" => to = Some(it.next().ok_or(Fail::Usage("--to needs a folder".into()))?.as_str()),
            "--host" => host = it.next().ok_or(Fail::Usage("--host needs a value".into()))?.parse().map_err(Fail::Usage)?,
            x if x.starts_with('-') => return Err(Fail::Usage(format!("`{x}` is not an option of `projects {}`", args[0]))),
            x => words.push(x),
        }
    }
    let (store, hosts, cancel) = (JsonStore::new(data_dir()?), Hosts::new(AGENT), Cancel::default());
    let usual = store.load_settings()?;
    wish.zip = kind.unwrap_or(usual.zip);
    let to = to.or((!usual.backups.is_empty()).then_some(usual.backups.as_str()));
    match words[..] {
        ["backup", id] if !yes => {
            let l = backup::look(&hosts, &store, id, &wish, to, &cancel)?;
            if json {
                println!("{}", json!(l));
                return Ok(());
            }
            if let Some(top) = l.around {
                println!("It is a folder in the repository in {top}, which has its commits. Add --whole to back up all of that.");
                return Ok(());
            }
            println!("Would save {} files of {}, {} before they are packed", l.files, l.folder, size(l.bytes / 1024));
            if !l.left_out.is_empty() { println!("Left out, because it can be made again ({}): {}", size(l.left_kb), l.left_out.join(", ")) }
            if !l.only_here.is_empty() { println!("Only on this computer: {}", l.only_here.join("; ")) }
            if l.to_push > 0 { println!("Push first, then your code is safe on the remote too. The backup also works without.") }
            if !l.env.is_empty() { println!("{}: {}", if wish.env { "With variables, which are often passwords" } else { "Without" }, l.env.join(", ")) }
            if !l.vars.is_empty() { println!("{}, set in UanOps: {}", if wish.env { "With variables" } else { "Without the variables" }, l.vars.join(", ")) }
            l.warnings.iter().for_each(|w| println!("{w}."));
            println!("{}", to.map_or("Add --to <folder> --yes to make it.".into(), |t| format!("Add --yes to make it in {t}.")));
            Ok(())
        }
        ["backup", id] => {
            let to = to.ok_or(Fail::Usage("say where it goes, with --to <folder>, or for all backups with `settings set backups <folder>`".into()))?;
            let backup::Saved { file, made: m, left_out, warnings, .. } = backup::make(&hosts, &store, id, &wish, to, &cancel)?;
            let freed = if free { Some(backup::free(&hosts, &store, id, &left_out, &cancel).map_err(|e| format!("The backup is in {file}. Space was not freed: {e}"))?) } else { None };
            if json { println!("{}", json!({ "file": file, "files": m.files, "bytes": m.bytes, "freed_kb": freed, "left_out": left_out, "warnings": warnings })) }
            else { println!("Saved {} files in {file}, {}. Every file in it was read back and compared.", m.files, size(m.bytes / 1024)) }
            if !json {
                if !left_out.is_empty() { println!("Left out, because it can be made again: {}", left_out.join(", ")) }
                warnings.iter().for_each(|w| println!("{w}."));
            }
            if let Some(kb) = freed.filter(|_| !json) { println!("Removed what can be made again, {}. Install its packages before you start it.", size(kb)) }
            Ok(())
        }
        ["archive", id] if !yes => {
            let l = archive::look(&hosts, &store, id, to, &cancel)?;
            if json {
                println!("{}", json!(l));
                return Ok(());
            }
            if !l.blocks.is_empty() {
                println!("It cannot be archived now:");
                l.blocks.iter().for_each(|b| println!("  {b}."));
                return Ok(());
            }
            println!("Would save {} files, {} before they are packed, then delete {} with everything in it", l.files, size(l.bytes / 1024), l.folder);
            if !l.left_out.is_empty() { println!("Not saved, because it can be made again ({}): {}", size(l.left_kb), l.left_out.join(", ")) }
            if !l.only_here.is_empty() { println!("Only on this computer: {}", l.only_here.join("; ")) }
            if l.to_push > 0 { println!("Push first, then your code is safe on the remote too. Archiving also works without.") }
            if !l.env.is_empty() || !l.vars.is_empty() { println!("With variables, which are often passwords: {}. Keys keep working until you revoke them.", l.env.iter().chain(&l.vars).cloned().collect::<Vec<_>>().join(", ")) }
            if !l.outside.is_empty() { println!("What these links lead to is not saved; add --links to go on without: {}", l.outside.join(", ")) }
            match l.site.as_ref().map(|x| &x.found) {
                Some(Found::Online { url, page }) => println!("Its site is online at {url}. Take it down first ({page}), or add --keep-online {url} to have it watched."),
                Some(Found::Unknown { why }) => println!("UanOps cannot tell whether it is online: {why}. Add --offline, or --keep-online <address> to have it watched."),
                Some(Found::Offline) | None => {}
            }
            if let Some(b) = l.site.as_ref().and_then(|x| x.blind.as_ref()) { println!("If it stays online: {b}") }
            l.warnings.iter().for_each(|w| println!("{w}."));
            println!("{}", to.map_or("Add --to <folder> --yes to do it.".into(), |t| format!("Add --yes to do it, with the archive in {t}.")));
            Ok(())
        }
        ["archive", id] => {
            let to = to.ok_or(Fail::Usage("say where the archive goes, with --to <folder>, or for all backups with `settings set backups <folder>`".into()))?;
            let d = archive::run(&hosts, &store, id, &archive::Ask { zip: wish.zip, links, online: says }, to, &|s| if !json { eprintln!("{}", s.text()) }, &cancel)?;
            if json { println!("{}", json!({ "file": d.what.file, "bytes": d.what.bytes, "folder_left": d.left })) }
            else { println!("Archived {} in {}, {}", d.what.name, d.what.file, size(d.what.bytes / 1024)) }
            match d.left {
                Some(l) => Err(format!("{l}. `uanops projects archived finish {id}` tries again").into()),
                None => Ok(()),
            }
        }
        ["archived"] => {
            let all = archive::all(Some(&hosts), &store)?;
            if json {
                println!("{}", json!(all.iter().map(|(a, how)| { let mut v = json!(a); v["state"] = json!(how); v }).collect::<Vec<_>>()));
                return Ok(());
            }
            if all.is_empty() { println!("Nothing is archived") }
            for (a, how) in all {
                use archive::State::*;
                let says = match how {
                    Here => String::new(),
                    Gone => "  the file is not there any more".into(),
                    Changed => "  the file has another size than when it was made".into(),
                    Unknown(e) => format!("  could not be checked: {e}"),
                    Working => "  being worked on now".into(),
                    PutBack => format!("  cut off, nothing was deleted: `uanops projects archived put-back {}`", a.id),
                    Finish => format!("  cut off while the folder was deleted: `uanops projects archived finish {}`", a.id),
                };
                println!("{}  {} ago  {}  {}{says}", a.name, ago(a.at_ms).trim(), size(a.bytes / 1024), a.file);
                match &a.online {
                    None => println!("  nobody said whether it is online: `uanops projects archived offline {0}` or `online {0}`", a.id),
                    Some(Online::No { .. }) => {}
                    Some(Online::Yes(w)) => {
                        let when = w.checked_ms.map_or("not checked yet".into(), |t| format!("checked {} ago", ago(t).trim()));
                        println!("  online {}  {when}{}", w.url, w.problem.as_ref().map_or(String::new(), |e| format!(", and the last time failed: {e}")));
                        if let Some(b) = &w.blind { println!("  {b}") }
                        w.found.iter().for_each(|k| println!("  {} in {} {}: {}", k.severity.word(), k.package, k.version, k.title));
                    }
                }
            }
            Ok(())
        }
        ["archived", "check"] => {
            let n = online::check_due(&hosts, &store, 0, true, &cancel)?;
            println!("Looked up {n}. `uanops projects archived` shows what is known");
            Ok(())
        }
        ["archived", what @ ("offline" | "online"), id, ref rest @ ..] if rest.len() <= usize::from(what == "online") => {
            let all: Vec<_> = store.load_archives()?.into_iter().filter(|a| a.id == id && a.going.is_none()).collect();
            let a = all.iter().max_by_key(|a| a.at_ms).ok_or(format!("`{id}` is not archived"))?;
            online::answer(&hosts, &store, a.at_ms, &if what == "offline" { Answer::Offline } else { Answer::Keep(rest.first().map(|r| r.to_string()).unwrap_or_default()) })?;
            println!("{} is {what}", a.name);
            Ok(())
        }
        ["archived", what @ ("put-back" | "finish"), id] => {
            let a = store.load_archives()?.into_iter().find(|a| a.id == id && a.going.is_some()).ok_or(format!("archiving `{id}` was not cut off"))?;
            if what == "finish" { archive::finish(&hosts, &store, a.at_ms, &cancel)? } else { archive::put_back(&hosts, &store, a.at_ms)? }
            println!("{}", if what == "finish" { format!("Deleted what was left of {}. The archive is in {}", a.folder, a.file) } else { format!("{} is as it was", a.folder) });
            Ok(())
        }
        ["restore", file] => {
            let h = hosts.get(&host)?;
            let file = backup::place(h.as_ref(), &host, file)?;
            let a = backup::read(h.as_ref(), &file)?;
            let m = backup::check(h.as_ref(), &file, &cancel)?;
            if json {
                println!("{}", json!({ "name": a.project.name, "made_ms": a.made_ms, "files": m.files, "bytes": a.bytes, "env": a.env, "left_out": a.left_out }));
            } else {
                println!("A backup of {}, made {} ago: {} files, {}. All of them are as they were saved.", a.project.name, ago(a.made_ms), m.files, size(a.bytes / 1024));
                println!("Add a new folder to restore it there.");
            }
            Ok(())
        }
        ["restore", file, folder] => {
            let u = backup::unpack(&hosts, &store, &host, file, folder, &cancel)?;
            if !u.starts.is_empty() && !trust {
                backup::discard(&hosts, &u)?;
                eprintln!("It brings along what starts programs, or decides which are started:");
                u.starts.iter().for_each(|s| eprintln!("  {s}"));
                return Err("nothing was restored. If you trust all of these, add --trust".to_string().into());
            }
            let (id, port) = backup::list(&store, &u)?;
            if json {
                let mut v = backup::as_json(&u);
                (v["id"], v["port"]) = (json!(id), json!(port));
                println!("{v}");
                return Ok(());
            }
            println!("Restored {} as {id} ({}, port {port})", u.about.project.name, u.path());
            u.links.iter().for_each(|l| println!("Left out, a link that leads out of the project or that this system refused: {l}"));
            println!("Next: install its packages, then `uanops patches scan {id}`.");
            Ok(())
        }
        _ => Err(Fail::Usage(format!("unknown or incomplete `projects {}` command", args[0]))),
    }
}

pub fn projects(args: &[String]) -> Result<(), Fail> {
    if args.first().is_some_and(|a| ["backup", "restore", "archive", "archived"].contains(&a.as_str())) {
        return backup(args);
    }
    let (mut words, mut json, mut with_status, mut host, mut from, mut production, mut all, mut trust) = (Vec::new(), false, false, HostId::Local, None, false, false, false);
    let mut given = BTreeMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--name" | "--category" | "--port" => {
                given.insert(a.as_str(), it.next().ok_or(Fail::Usage(format!("{a} needs a value")))?.clone());
            }
            "--json" => json = true,
            "--status" => with_status = true,
            "--production" => production = true,
            "--add" => all = true,
            "--trust" => trust = true,
            "--host" => host = it.next().ok_or(Fail::Usage("--host needs a value".into()))?.parse().map_err(Fail::Usage)?,
            "--from" => match it.next().ok_or(Fail::Usage("--from needs a value".into()))?.parse().map_err(Fail::Usage)? {
                HostId::Wsl(d) => from = Some(d),
                HostId::Local => return Err(Fail::Usage("--from takes `wsl:<distro>`".into())),
            },
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            w => words.push(w),
        }
    }
    if production && words.first() != Some(&"start") {
        return Err(Fail::Usage("--production goes with `start`; `restart` keeps the mode".into()));
    }
    if all && words.first() != Some(&"find") {
        return Err(Fail::Usage("--add goes with `find`".into()));
    }
    let find_in = words.first() == Some(&"find") && all && given.keys().all(|k| *k == "--category");
    if trust && !matches!(words.first(), Some(&("add" | "import"))) && !(words.first() == Some(&"find") && all) {
        return Err(Fail::Usage("--trust goes with `add`, `import` and `find --add`".into()));
    }
    if !given.is_empty() && words.first() != Some(&"add") && !find_in {
        return Err(Fail::Usage("--name, --category and --port go with `add`".into()));
    }
    let store = JsonStore::new(data_dir()?);
    let hosts = Hosts::new(AGENT);
    let find = |r: &Registry, id: &str| r.get(id).cloned().ok_or(format!("no project `{id}`; `projects list` shows them all"));
    match words[..] {
        ["list"] => list(&store, &hosts, json, with_status),
        ["show", id] => {
            let r = store.load_registry()?;
            show(&hosts, &find(&r, id)?, json)
        }
        [verb @ ("start" | "stop" | "restart"), id] => {
            let p = find(&store.load_registry()?, id)?;
            let (what, done) = match verb {
                "start" if production => (Action::StartProduction, "Building and starting"),
                "start" => (Action::Start, "Started"),
                "stop" => (Action::Stop, "Stopped"),
                _ => (Action::Restart, "Restarted"),
            };
            control::act(&hosts, &store, &p, what).map_err(|e| format!("could not {verb} {}: {e}", p.name))?;
            if json { println!("{}", json!({ "id": p.id, "action": what })) } else { println!("{done} {} (port {})", p.name, p.port) }
            Ok(())
        }
        ["checks", id] => {
            let p = find(&store.load_registry()?, id)?;
            let c = patch::checks(hosts.get(&p.host)?.as_ref(), &p)?;
            if json {
                let all: Vec<_> = c.found.iter().map(|f| json!({ "name": f.name, "command": f.command, "own": f.own, "on": !f.off, "left_out": f.left_out })).collect();
                println!("{}", json!({ "checks": all, "left_out_of_installs": c.on_install, "allowed": p.checking.allowed }));
                return Ok(());
            }
            if c.found.is_empty() {
                println!("No checks found in {}", p.name);
            }
            for f in &c.found {
                println!("{:<12} {:<4} {}{}", f.name, if f.off { "off" } else { "on" }, if f.command.is_empty() { "(nothing in it that UanOps knows)" } else { &f.command }, if f.own { "  (your own)" } else { "" });
                for s in f.left_out.iter().filter(|_| !f.off) {
                    println!("{:<12} left out: {s}", "");
                }
            }
            for s in &c.on_install {
                println!("{:<12} left out: {s}", "Install");
            }
            for s in &p.checking.allowed {
                println!("{:<12} {s}", "Allowed");
            }
            Ok(())
        }
        ["set", id, what, value] => {
            let on = || match value {
                "on" => Ok(true),
                "off" => Ok(false),
                _ => Err(Fail::Usage(format!("`{what}` is `on` or `off`"))),
            };
            let setting = match what {
                "autostart" => Setting::Autostart(on()?),
                "restart-on-crash" => Setting::RestartOnCrash(on()?),
                "vercel" => Setting::Vercel(on()?),
                "install-scripts" => Setting::Builds(match value { "main" => None, _ => Some(builds::Rule::from_id(value).ok_or(Fail::Usage("`install-scripts` is `main`, `ask`, `manager` or `never`".into()))?) }),
                "prepare" => Setting::Prepare(Prepare::ALL.into_iter().find(|x| x.id() == value).ok_or(Fail::Usage("`prepare` is `off`, `security` or `routine`".into()))?),
                "safe-chain" => Setting::Gate(what.into(), on()?),
                "hold" | "release" => Setting::Hold(value.into(), what == "hold"),
                "check" => {
                    let (name, command) = value.split_once('=').map_or((value, None), |(n, c)| (n, Some(c.to_string())));
                    Setting::OwnCheck(name.into(), command)
                }
                "check-on" | "check-off" => Setting::Check(value.into(), what == "check-on"),
                "allow-step" | "leave-out-step" => Setting::Allow(value.into(), what == "allow-step"),
                "env" if value.contains('=') => Setting::env(value)?,
                "env" => Setting::Env(value.into(), None),
                _ => return Err(Fail::Usage(format!("`{what}` is not a setting"))),
            };
            Ok(control::set(&store, id, &setting)?)
        }
        ["add", folder] => {
            let r = store.load_registry()?;
            let f = add::look(&hosts, &r, &store.load_settings()?.ports, &host, folder)?;
            if !f.starts.is_empty() && !trust {
                return Err(format!("the Git settings in {} start programs as soon as UanOps looks at it:\n  {}\nIf you trust this folder, add it with --trust", f.path, f.starts.join("\n  ")).into());
            }
            if f.packages && !trust {
                return Err(format!("{} already has its packages, and UanOps runs tools from them. If you installed them, add it with --trust. If the folder came from someone else, delete its node_modules first", f.path).into());
            }
            let mut or = |key: &str, other: String| given.remove(key).unwrap_or(other);
            let new = add::New {
                name: or("--name", f.name), port: or("--port", f.port.to_string()),
                category: or("--category", r.categories.first().cloned().unwrap_or("Projects".into())),
                host: f.host, path: f.path, description: f.description, dev: f.dev, build: f.build,
            };
            let id = add::add(&store, &new)?;
            if json { println!("{}", json!({ "id": id, "host": new.host, "path": new.path, "port": new.port })) }
            else { println!("Added {} as {id} ({}, port {})", new.name, new.path, new.port) }
            Ok(())
        }
        ["find", folder] => {
            let r = store.load_registry()?;
            let (found, here, more) = match add::look_over(&hosts, &r, &store.load_settings()?.ports, &host, folder)? {
                add::Looked::One(f) if !f.has_package => (vec![], 0, false),
                add::Looked::One(f) => (vec![f], 0, false),
                add::Looked::Many(m) => {
                    for b in &m.broken {
                        eprintln!("{b}: package.json cannot be read");
                    }
                    (m.found, m.here, m.more)
                }
            };
            if json { println!("{}", json!({ "found": found, "already_added": here, "more": more })) }
            else if found.is_empty() { println!("No {}projects in {folder}", if here > 0 { "other " } else { "" }) }
            for f in found.iter().filter(|_| !json) {
                println!("{:<28} {:<5} {:<5} {}  {}", f.name, f.port, f.manager, f.path, if f.dev.is_empty() { "(no start command)" } else { &f.dev });
            }
            if more {
                eprintln!("There may be more: the folder is too large to search completely.");
            }
            if all {
                let category = given.remove("--category").or_else(|| r.categories.first().cloned()).unwrap_or("Projects".into());
                for f in found.iter().filter(|f| !f.starts.is_empty()) {
                    eprintln!("{}: left out, because its Git settings start programs; `projects add` says which", f.path);
                }
                let unsure = found.iter().filter(|f| f.packages && f.starts.is_empty() && !f.dev.is_empty()).count();
                if unsure > 0 && !trust {
                    eprintln!("Left out, because they already have their packages: {unsure}. If you installed those, add --trust");
                }
                let new: Vec<add::New> = found.into_iter().filter(|f| !f.dev.is_empty() && f.starts.is_empty() && (trust || !f.packages)).map(|f| f.into_new(&category)).collect();
                if !new.is_empty() {
                    let n = add::add_all(&store, &new)?.len();
                    if !json { println!("Added {n} of them.") }
                }
            }
            Ok(())
        }
        ["logs", id] => {
            let p = find(&store.load_registry()?, id)?;
            print!("{}", hosts.get(&p.host)?.log(&p.id, 64 << 10)?);
            Ok(())
        }
        ["browser", id] => {
            let p = find(&store.load_registry()?, id)?;
            let all = uanops_core::browser::read(hosts.get(&p.host)?.as_ref(), &p)?;
            if json {
                println!("{}", json!(all));
            } else if all.is_empty() {
                println!("Nothing.");
            }
            for b in all.iter().filter(|_| !json) {
                let level = match b.level { uanops_core::browser::Level::Error => "Error", _ => "Warning" };
                println!("{level}{}: {}", if b.count > 1 { format!(" ({} times)", b.count) } else { String::new() }, b.text);
            }
            Ok(())
        }
        ["import"] if from.is_some() => {
            let done = control::add_from_distro(&hosts, &store, &from.unwrap(), &if trust { control::Trust::All } else { control::Trust::Nobody })?;
            imported(&store, &done, json);
            Ok(())
        }
        ["import", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            let done = control::import_file(&hosts, &store, &text, &host, &if trust { control::Trust::All } else { control::Trust::Nobody })?;
            imported(&store, &done, json);
            Ok(())
        }
        _ => Err(Fail::Usage("unknown or incomplete `projects` command".into())),
    }
}

fn imported(store: &JsonStore, done: &Imported, json: bool) {
    if json {
        println!("{}", json!(done));
        return;
    }
    println!("Added {} projects, {} were already here.", done.added.len(), done.skipped.len());
    for w in &done.waiting {
        match &w.problem {
            Some(e) => eprintln!("{} is left out, because UanOps could not check its Git settings: {e}", w.name),
            None => eprintln!("{} is left out, because the Git settings in {} start programs as soon as UanOps looks at it:\n  {}", w.name, w.path, w.starts.join("\n  ")),
        }
    }
    if !done.waiting.is_empty() {
        eprintln!("If you trust these folders, run this again with --trust. What is here already stays as it is.");
    }
    if !done.not_carried_over.is_empty() {
        let names: Vec<_> = done.not_carried_over.iter().map(String::as_str).collect();
        println!("Not carried over yet: {}.", names.join(", "));
    }
    println!("Saved in {}", store.dir().display());
}

fn as_json(p: &Project, s: Option<&Result<Status, String>>) -> serde_json::Value {
    let mut v = json!(p);
    // Values may be secrets.
    v["env"] = json!(p.env.keys().collect::<Vec<_>>());
    match s {
        Some(Ok(s)) => v["status"] = json!(s),
        Some(Err(e)) => v["status_error"] = json!(e),
        None => {}
    }
    v
}

fn describe(s: &Result<Status, String>) -> (String, String) {
    match s {
        Err(e) => ("Unknown".into(), e.clone()),
        Ok(s) => {
            let git = s.git.as_ref().map_or("No git".into(), |g| {
                let mut t = g.branch.clone().unwrap_or("detached".into());
                for (n, what) in [(g.changed, "changed"), (g.ahead.unwrap_or(0), "to push"), (g.behind.unwrap_or(0), "to pull")] {
                    if n > 0 {
                        t += &format!(", {n} {what}");
                    }
                }
                t
            });
            let run = match &s.service {
                Some(v) if v.alive && s.port_open && v.production => "Production",
                Some(v) if v.alive && s.port_open => "Running",
                Some(v) if v.alive => "Port closed",
                _ if s.port_open => "Port in use",
                Some(v) if !v.stopped => "Crashed",
                _ => "Stopped",
            };
            (run.into(), git)
        }
    }
}

fn list(store: &JsonStore, hosts: &Hosts, json: bool, with_status: bool) -> Result<(), Fail> {
    let r = store.load_registry()?;
    let all = with_status.then(|| status::read_all(hosts, &r));
    if json {
        let rows: Vec<_> = r.projects.iter().enumerate().map(|(i, p)| as_json(p, all.as_ref().map(|a| &a[i]))).collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
        return Ok(());
    }
    if r.projects.is_empty() {
        println!("No projects yet. `uanops projects find <folder> --add` adds all in a folder, `projects add <folder>` a single one.");
        return Ok(());
    }
    let wide = |f: fn(&Project) -> &str| r.projects.iter().map(|p| f(p).chars().count()).max().unwrap_or(0);
    let (id, name) = (wide(|p| &p.id), wide(|p| &p.name));
    for c in &r.categories {
        let rows = r.projects.iter().enumerate().filter(|(_, p)| p.category == *c);
        let count = rows.clone().count();
        if count == 0 {
            continue;
        }
        println!("{c} ({count})");
        for (i, p) in rows {
            let tail = all.as_ref().map_or(String::new(), |a| { let (run, git) = describe(&a[i]); format!("  {run:<11}  {git}") });
            println!("  {:<id$}  {:<name$}  {:>5}{tail}", p.id, p.name, p.port);
        }
    }
    Ok(())
}

fn show(hosts: &Hosts, p: &Project, json: bool) -> Result<(), Fail> {
    let s = status::read_all(hosts, &Registry { categories: Vec::new(), projects: vec![p.clone()] }).remove(0);
    if json {
        println!("{}", serde_json::to_string_pretty(&as_json(p, Some(&s))).unwrap());
        return Ok(());
    }
    let (run, git) = describe(&s);
    println!("{} ({})\n  Category  {}\n  Host      {}\n  Folder    {}\n  Port      {} ({run})\n  Git       {git}", p.name, p.id, p.category, p.host, p.path, p.port);
    if !p.holds.is_empty() {
        println!("  On hold   {}", p.holds.iter().map(String::as_str).collect::<Vec<_>>().join(", "));
    }
    for (on, what) in [(p.autostart, "Starts with UanOps"), (p.restart_on_crash, "Restarts after a crash")] {
        if on {
            println!("  {what}");
        }
    }
    if !p.env.is_empty() {
        println!("  Variables {}", p.env.keys().map(String::as_str).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

fn show_patch(p: &patch::Patch) {
    let stage = match p.stage {
        patch::Stage::Begun => "Being applied",
        patch::Stage::Interrupted if p.stuck.is_some() => "Could not be put back, undo it",
        patch::Stage::Interrupted => "Interrupted, undo it",
        patch::Stage::Applied => "Applied, not committed",
        patch::Stage::Committed => "Committed",
        patch::Stage::Undone => "Undone",
        patch::Stage::Replaced => "Changed by hand since",
    };
    let (title, body) = patch::message(p);
    println!("{stage}: {title}\n\n{}", body.trim_end());
    p.checks.iter().filter(|c| c.broke()).for_each(|c| println!("\n{} printed:\n{}", c.name, c.output));
    p.checks.iter().filter_map(patch::Check::hint).for_each(|h| println!("\n{h}"));
    p.skipped.iter().for_each(|k| println!("\n{}", k.told()));
    p.notes.iter().chain(&p.pull_request).for_each(|n| println!("\n{n}"));
}

/// `patches apply|undo|commit|pr|history <id>`
/// Takes `--message <text>` and `--no-list` out of the arguments.
fn wording(args: &[String]) -> Result<(patch::Wording, Vec<String>), Fail> {
    let (mut words, mut rest, mut it) = (patch::Wording::default(), Vec::new(), args.iter());
    while let Some(a) = it.next() {
        match a.as_str() {
            "--message" => words.own = it.next().filter(|m| !m.trim().is_empty()).ok_or(Fail::Usage("--message needs a text".into()))?.clone(),
            "--no-list" => words.plain = true,
            _ => rest.push(a.clone()),
        }
    }
    Ok((words, rest))
}

fn commit_all(args: &[String]) -> Result<(), Fail> {
    let (words, args) = wording(args)?;
    let (flags, ids): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|a| a.starts_with('-'));
    if let Some(f) = flags.iter().find(|f| !["--push", "--yes"].contains(f)) {
        return Err(Fail::Usage(format!("unknown option {f}")));
    }
    let (push, yes) = (flags.contains(&"--push"), flags.contains(&"--yes"));
    let store = JsonStore::new(data_dir()?);
    let projects = store.load_registry()?.projects;
    if let Some(id) = ids.iter().find(|id| !projects.iter().any(|p| p.id == **id)) {
        return Err(format!("no project `{id}`; `projects list` shows them all").into());
    }
    let mut ready = Vec::new();
    for p in projects.iter().filter(|p| ids.is_empty() || ids.contains(&p.id.as_str())) {
        let Some(d) = patch::stored(&store, &p.id)?.into_iter().next().filter(|d| [patch::Stage::Applied, patch::Stage::Interrupted].contains(&d.stage)) else { continue };
        let names = d.changes.iter().map(|c| c.package.as_str()).collect::<Vec<_>>().join(", ");
        match d.doubt() {
            Some(why) => println!("{:<28} left out: {why}", p.name),
            // Named, someone knows.
            None => match d.caution() {
                Some(why) if ids.is_empty() => println!("{:<28} left out: {why}. Name it to commit it", p.name),
                why => { println!("{:<28} {names}{}", p.name, why.map_or(String::new(), |w| format!(" ({w})"))); ready.push((p, d.at_ms)) }
            },
        }
    }
    if ready.is_empty() {
        println!("Nothing to commit.");
        return Ok(());
    }
    if !yes {
        println!("Add --yes to commit{} these {}.", if push { " and push" } else { "" }, ready.len());
        return Ok(());
    }
    let hosts = Hosts::new(AGENT);
    let wrong: Vec<(String, String)> = ready.iter().filter_map(|(p, at)| Some((p.name.clone(), hosts.get(&p.host).and_then(|h| patch::commit_listed(h.as_ref(), &store, p, *at, &words, push)).err()?))).collect();
    println!("{}", patch::told_listed(ready.len(), &wrong, push));
    if wrong.is_empty() { Ok(()) } else { Err("not every project was committed".to_string().into()) }
}

fn patch_one(verb: &str, args: &[String]) -> Result<(), Fail> {
    let (said, args) = if ["commit", "pr"].contains(&verb) { wording(args)? } else { (patch::Wording::default(), args.to_vec()) };
    let json = args.iter().any(|a| a == "--json");
    let words: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    if let Some(f) = words.iter().find(|w| w.starts_with('-')) {
        return Err(Fail::Usage(format!("unknown option {f}")));
    }
    let Some((id, names)) = words.split_first() else { return Err(Fail::Usage(format!("expected `patches {verb} <id>`"))) };
    if verb != "apply" && !names.is_empty() {
        return Err(Fail::Usage(format!("`patches {verb}` takes one project")));
    }
    let store = JsonStore::new(data_dir()?);
    let p = store.load_registry()?.projects.into_iter().find(|p| p.id == **id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?;
    let show = |all: &[patch::Patch]| {
        if json { println!("{}", serde_json::to_string_pretty(all).unwrap()) } else { all.iter().for_each(|p| { show_patch(p); println!() }) }
    };
    if verb == "history" {
        show(&patch::stored(&store, &p.id)?);
        return Ok(());
    }
    let hosts = Hosts::new(AGENT);
    let host = hosts.get(&p.host)?;
    match verb {
        "undo" => {
            let kept = patch::undo(host.as_ref(), &store, &p)?;
            println!("{} is as it was before the update.", p.name);
            kept.iter().for_each(|k| println!("{k}"));
        }
        "reinstall" => {
            let r = patch::reinstall(host.as_ref(), &store, &p, &Cancel::default(), &|t| match t {
                patch::Said::Step(t) => eprintln!("{}: {t}", p.name),
                patch::Said::Result(t) => eprintln!("{}:   {t}", p.name),
            })?;
            if json { println!("{}", serde_json::to_string_pretty(&r).unwrap()) } else {
                println!("{} now has what its lockfile says. It was: {}.", p.name, uanops_core::stale::summary(&r.stale));
                r.checks.iter().filter_map(patch::Check::hint).for_each(|h| println!("{h}"));
                r.notes.iter().for_each(|n| println!("{n}"));
            }
            if r.checks.iter().any(|c| c.after == Some(false)) {
                return Err("a check fails with what the lockfile says".to_string().into());
            }
        }
        "commit" => { patch::commit(host.as_ref(), &store, &p, &said)?; println!("Committed in {}.", p.name) }
        "pr" => println!("{}", patch::pull_request(host.as_ref(), &store, &p, &said)?),
        _ => {
            let scan = packages::scan_saved(host.as_ref(), &store, &p, false, &Cancel::default())?;
            let mut all = packages::updates(&p, &scan);
            if let Some(n) = names.iter().find(|n| !all.iter().any(|u| u.package == ***n)) {
                return Err(format!("there is no update for {n}").into());
            }
            all.retain(|u| if names.is_empty() { patch::suggested(u) } else { names.iter().any(|n| **n == u.package) });
            if all.is_empty() {
                println!("No security fixes to apply. Name packages to update those.");
                return Ok(());
            }
            let done = patch::apply(host.as_ref(), &store, &p, &all, &Cancel::default(), &|t| match t {
                patch::Said::Step(t) => eprintln!("{}: {t}", p.name),
                patch::Said::Result(t) => eprintln!("{}:   {t}", p.name),
            })?;
            show(std::slice::from_ref(&done));
            if !done.good() {
                return Err("the update is in the folder, but not everything is right".to_string().into());
            }
        }
    }
    Ok(())
}

/// `patches scripts <id> ...`
fn scripts(args: &[String]) -> Result<(), Fail> {
    let (mut said, mut everywhere, mut json, mut ids, mut it) = (Vec::new(), false, false, Vec::new(), args.iter());
    while let Some(a) = it.next() {
        match a.as_str() {
            "--allow" | "--refuse" | "--forget" => {
                let name = it.next().ok_or(Fail::Usage(format!("{a} needs the name of a package")))?;
                said.push((name, match a.as_str() { "--allow" => Some(true), "--refuse" => Some(false), _ => None }));
            }
            "--all-projects" => everywhere = true,
            "--json" => json = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            id => ids.push(id),
        }
    }
    let [id] = ids[..] else { return Err(Fail::Usage("expected `patches scripts <id>`".into())) };
    let store = JsonStore::new(data_dir()?);
    let find = || Ok::<_, String>(store.load_registry()?.projects.into_iter().find(|p| p.id == id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?.builds);
    find()?;
    for (name, allow) in said {
        builds::answer(&store, id, name, allow, everywhere)?;
    }
    let (own, all) = (find()?, store.load_settings()?.rules.builds);
    if json {
        println!("{}", json!({ "project": own, "all_projects": all }));
        return Ok(());
    }
    if own.is_empty() && all.is_empty() {
        println!("No install script was asked about.");
    }
    for (list, whose) in [(&own, ""), (&all, ", in all projects")] {
        for (name, b) in list {
            let word = match b.allow { None => "Waits for your answer", Some(true) => "Allowed", Some(false) => "Refused" };
            println!("{name} {}\n  {word}{whose}\n  {}", b.version, b.runs);
        }
    }
    Ok(())
}

/// `patches lint <id> ...`
fn lint(args: &[String]) -> Result<(), Fail> {
    let (mut like, mut rule, mut again, mut yes, mut json, mut ids, mut it) = (None, None, false, false, false, Vec::new(), args.iter());
    while let Some(a) = it.next() {
        let mut value = |what: &str| it.next().cloned().ok_or(Fail::Usage(format!("{a} needs {what}")));
        match a.as_str() {
            "--like" => like = Some(value("a project")?),
            "--warn" => rule = Some((value("a rule, such as suspicious/noArrayIndexKey")?, false)),
            "--off" => rule = Some((value("a rule, such as suspicious/noArrayIndexKey")?, true)),
            "--again" => again = true,
            "--yes" => yes = true,
            "--json" => json = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            id => ids.push(id),
        }
    }
    let [id] = ids[..] else { return Err(Fail::Usage("expected `patches lint <id>`".into())) };
    let store = JsonStore::new(data_dir()?);
    let all = store.load_registry()?.projects;
    let find = |id: &str| all.iter().find(|p| p.id == id).ok_or(format!("no project `{id}`; `projects list` shows them all"));
    let p = find(id)?;
    let hosts = Hosts::new(AGENT);
    let host = hosts.get(&p.host)?;
    let rows = |l: &uanops_core::lint::Linted| {
        println!("{}", l.told());
        l.rules.iter().for_each(|r| println!("{:>5}  {:<8} {:<42} {}", r.count, format!("{:?}", r.level).to_lowercase(), r.name, r.says));
    };
    let waits = patch::history(host.as_ref(), &store, p)?.first().is_some_and(|l| l.stage == patch::Stage::Applied && l.linted.is_some());
    let plain = !again && rule.is_none() && !yes;
    if !waits && !yes {
        let found = patch::lint_now(host.as_ref(), &store, p, rule.as_ref().map(|r| (r.0.as_str(), r.1)), &Cancel::default())?;
        match found {
            Some(l) => {
                if json { println!("{}", serde_json::to_string_pretty(&l).unwrap()) } else { rows(&l) }
                return Ok(());
            }
            None if !plain => return Err("its lint script does not run Biome".to_string().into()),
            None => {}
        }
    }
    let done = if again || rule.is_some() {
        patch::lint_again(host.as_ref(), &store, p, rule.as_ref().map(|r| (r.0.as_str(), r.1)), &Cancel::default())?
    } else if yes {
        let style = like.map(|l| { let o = find(&l)?; hosts.get(&o.host)?.read_file(&format!("{}/{}", o.path, uanops_core::lint::CONFIG)).map_err(|e| format!("{}: {e}", o.name)) }).transpose()?;
        patch::lint(host.as_ref(), &store, p, style.as_deref(), &Cancel::default(), &|t| match t {
            patch::Said::Step(t) => eprintln!("{}: {t}", p.name),
            patch::Said::Result(t) => eprintln!("{}:   {t}", p.name),
        })?
    } else {
        let why = patch::checks(host.as_ref(), p)?.no_lint;
        let styles = uanops_core::lint::styles(&hosts, &all, id);
        if json {
            println!("{}", json!({ "cannotRun": why.as_ref().map(uanops_core::lint::NoLint::why), "settings": styles }));
        } else if let Some(why) = why {
            println!("{}\nAdd --yes to set up Biome. Nothing is committed.", why.why());
            styles.iter().for_each(|s| println!("Settings to take with --like: as in {}", s.projects.join(", ")));
        } else {
            println!("Nothing to set up: its lint script can run, is turned off or is not there, or its packages are not installed.");
        }
        return Ok(());
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&done).unwrap());
        return Ok(());
    }
    show_patch(&done);
    let l = done.linted.unwrap_or_default();
    println!();
    rows(&l);
    Ok(())
}
/// `patches needed <id> [--json]`
fn needed(args: &[String]) -> Result<(), Fail> {
    use uanops_core::needed::{Verdict, check};
    let json = args.iter().any(|a| a == "--json");
    let ids: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let [id] = ids[..] else { return Err(Fail::Usage("expected `patches needed <id>`".into())) };
    let store = JsonStore::new(data_dir()?);
    let p = store.load_registry()?.projects.into_iter().find(|p| p.id == *id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?;
    let hosts = Hosts::new(AGENT);
    let c = check(hosts.get(&p.host)?.as_ref(), &p, &Cancel::default(), &|n, all| eprintln!("{}: {n} of {all}", p.name))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&c).unwrap());
        return Ok(());
    }
    let told = |v: &Verdict| match v {
        Verdict::Needed(back) => back.iter().map(|b| format!("{} {} would come back: {} ({})", b.package, b.version, b.title, b.severity.word())).collect(),
        Verdict::Spare(moved) => moved.iter().map(|(n, a, b)| format!("{n}: {} to {} in a new lockfile", if a.is_empty() { "none" } else { a }, if b.is_empty() { "none" } else { b })).collect::<Vec<_>>(),
        Verdict::CannotTell(e) => vec![e.clone()],
    };
    let word = |v: &Verdict| match v { Verdict::Needed(_) => "Still needed", Verdict::Spare(_) => "Not for security", Verdict::CannotTell(_) => "Cannot tell" };
    for a in &c.answers {
        println!("{:<18} {} to {}", word(&a.verdict), a.key, a.to);
        told(&a.verdict).iter().take(8).for_each(|l| println!("  {l}"));
    }
    if let Some(v) = &c.together {
        println!("All that are not needed for security, left out together: {}", match v { Verdict::Spare(_) => "still no known vulnerability", Verdict::Needed(_) => "some come back, so not all of them can go", Verdict::CannotTell(_) => "cannot tell" });
        if !matches!(v, Verdict::Spare(_)) { told(v).iter().for_each(|l| println!("  {l}")) }
    }
    if !c.outdated.is_empty() {
        println!("A new lockfile alone would get rid of {}", c.outdated.iter().map(|b| format!("{} {}", b.package, b.version)).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", "));
    }
    println!("An override can be there for another reason, such as a version that does not work. Nothing was changed.");
    Ok(())
}

/// `patches overrides <id> [--rule <rule>] [--yes] [--json]`
fn overrides(args: &[String]) -> Result<(), Fail> {
    let (mut rule, mut yes, mut json, mut ids, mut it) = (None, false, false, Vec::new(), args.iter());
    while let Some(a) = it.next() {
        match a.as_str() {
            "--rule" => rule = Some(it.next().ok_or(Fail::Usage("--rule needs a rule, such as OA009".into()))?.as_str()),
            "--yes" => yes = true,
            "--json" => json = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            id => ids.push(id),
        }
    }
    let [id] = ids[..] else { return Err(Fail::Usage("expected `patches overrides <id>`".into())) };
    let store = JsonStore::new(data_dir()?);
    let p = store.load_registry()?.projects.into_iter().find(|p| p.id == id).ok_or(format!("no project `{id}`; `projects list` shows them all"))?;
    let tool = tools::SCANNERS.iter().find(|t| t.mends()).ok_or("no tool can fix overrides".to_string())?;
    let hosts = Hosts::new(AGENT);
    let host = hosts.get(&p.host)?;
    if !yes {
        if store.load_settings()?.off.contains(tool.about().id) {
            return Err(format!("{} is off in Settings", tool.about().name).into());
        }
        if !host.is_dir(&format!("{}/node_modules", p.path))? {
            println!("Its packages are not installed, which {} goes by. Install them first, or add --yes, which does that too.", tool.about().name);
            return Ok(());
        }
        let plan = tool.mend(host.as_ref(), &tools::equipped(&store, &p)?, rule, false, &Cancel::default())?.done;
        if json {
            println!("{}", serde_json::to_string_pretty(&plan).unwrap());
        } else if plan.is_empty() {
            println!("There is no override {} can fix by itself.", tool.about().name);
        } else {
            plan.iter().for_each(|m| println!("{:<8} {:<28} {}", m.rule, m.package, m.how));
            println!("Add --yes to do this, install, and run the checks.");
        }
        return Ok(());
    }
    let done = patch::mend(host.as_ref(), &store, &p, tool.about().id, rule, &Cancel::default(), &|t| match t {
        patch::Said::Step(t) => eprintln!("{}: {t}", p.name),
        patch::Said::Result(t) => eprintln!("{}:   {t}", p.name),
    })?;
    if json { println!("{}", serde_json::to_string_pretty(&done).unwrap()) } else { show_patch(&done) }
    if done.good() { Ok(()) } else { Err("the overrides are fixed in the folder, but a check fails since then".to_string().into()) }
}

/// What was changed in a project, newest first; with `every`, also what a tool only looked at.
fn changes(store: &JsonStore, id: &str, every: bool) -> Result<(), String> {
    let all: Vec<_> = uanops_core::record::history(store, id)?.into_iter().filter(|e| e.change || every).collect();
    all.iter().for_each(|e| println!("{:>5}  {:<22} {:<28} {}", ago(e.at_ms), e.what, e.package, e.detail));
    if all.is_empty() {
        println!("Nothing was changed yet.");
    }
    Ok(())
}

pub fn patches(args: &[String]) -> Result<(), Fail> {
    if args.first().is_some_and(|a| a == "lint") {
        return lint(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "scripts") {
        return scripts(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "needed") {
        return needed(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "overrides") {
        return overrides(&args[1..]);
    }
    if let Some(verb @ ("apply" | "undo" | "commit" | "pr" | "history" | "reinstall")) = args.first().map(String::as_str) {
        return patch_one(verb, &args[1..]);
    }
    if args.first().is_some_and(|a| a == "commit-all") {
        return commit_all(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "changes") {
        let (id, as_json) = match args[1..].iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [id] => (id, false),
            [id, "--json"] | ["--json", id] => (id, true),
            _ => return Err(Fail::Usage("expected `patches changes <id> [--json]`".into())),
        };
        let store = JsonStore::new(data_dir()?);
        if store.load_registry()?.get(id).is_none() {
            return Err(format!("no project `{id}`; `projects list` shows them all").into());
        }
        if as_json {
            println!("{}", json!(uanops_core::record::lines(&store, id)?));
        } else {
            changes(&store, id, false)?;
        }
        return Ok(());
    }
    let (mut words, mut json, mut force) = (Vec::new(), false, false);
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "--force" => force = true,
            f if f.starts_with('-') => return Err(Fail::Usage(format!("unknown option {f}"))),
            w => words.push(w),
        }
    }
    let Some((verb @ ("scan" | "list"), ids)) = words.split_first().map(|(v, i)| (*v, i)) else {
        return Err(Fail::Usage("expected `patches scan|list|apply|scripts|overrides|lint|undo|commit|commit-all|pr|history|changes|reinstall`".into()));
    };
    let store = JsonStore::new(data_dir()?);
    let mut projects = store.load_registry()?.projects;
    if let Some(id) = ids.iter().find(|id| !projects.iter().any(|p| p.id == **id)) {
        return Err(format!("no project `{id}`; `projects list` shows them all").into());
    }
    projects.retain(|p| ids.is_empty() || ids.contains(&p.id.as_str()));
    let failed = Mutex::new(BTreeMap::new());
    if verb == "scan" {
        let hosts = Hosts::new(AGENT);
        packages::scan_all(&hosts, &store, &projects, force, &Cancel::default(), &|_| {}, &|p, r| {
            let note = match r {
                Ok(s) if s.problems.is_empty() => format!("{} updates, {} vulnerable packages", s.outdated.len(), s.vulnerable().len()),
                Ok(s) => format!("incomplete: {}", s.problems.join("; ")),
                Err(e) => {
                    failed.lock().unwrap().insert(p.id.clone(), e.clone());
                    format!("failed: {e}")
                }
            };
            eprintln!("{}: {note}", p.name);
        });
    }
    let failed = failed.into_inner().unwrap();
    // A project whose scan just failed must not pass off its last one as today's.
    let scans: Vec<(&Project, Scan)> = projects.iter().filter(|p| !failed.contains_key(&p.id)).filter_map(|p| Some((p, store.load_scan(&p.id)?))).collect();
    let groups = packages::group(scans.iter().flat_map(|(p, s)| packages::updates(p, s)));
    let past: BTreeMap<&str, Vec<patch::Patch>> = scans.iter().map(|(p, _)| (p.id.as_str(), store.load_patches(&p.id).unwrap_or_default())).collect();
    let young = |u: &packages::Update| {
        let (p, s) = scans.iter().find(|(p, _)| p.id == u.project)?;
        patch::too_new(&past[p.id.as_str()], s, p, u).map(|k| format!("{}. {}", k.what(), k.when()))
            .or_else(|| patch::meanwhile(s, p, u).map(|k| format!("goes to {} now, because {}", k.took.as_deref().unwrap_or_default(), k.what())))
    };
    if json {
        // Thousands of entries; `packages find` is for those.
        let by_id: BTreeMap<&str, Scan> = scans.iter().map(|(p, s)| (p.id.as_str(), Scan { deps: Vec::new(), ..s.clone() })).collect();
        println!("{}", serde_json::to_string_pretty(&json!({ "packages": groups, "scans": by_id, "failed": failed })).unwrap());
    } else {
        for g in &groups {
            let why = g.severity.map_or("", |s| s.word());
            println!("{why:<9} {:<44} {:<18} {:>3} {}", g.package, g.aim(), g.updates.len(), if g.updates.len() == 1 { "project" } else { "projects" });
            // Projects held back by the same thing are told once.
            let mut why: BTreeMap<String, Vec<&str>> = BTreeMap::new();
            for u in &g.updates {
                for w in u.held_why().into_iter().chain(young(u)) {
                    why.entry(w).or_default().push(&u.project);
                }
            }
            for (w, ids) in why {
                println!("          {}: {w}", ids.join(", "));
            }
        }
        println!("{} packages in {} scanned projects.", groups.len(), scans.len());
    }
    if failed.is_empty() { Ok(()) } else { Err(format!("{} projects could not be scanned", failed.len()).into()) }
}
