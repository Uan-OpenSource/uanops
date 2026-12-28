//! One project up close: what its page shows, and what can be done there besides starting and stopping it.
//! Everything runs on the project's own host, through the commands installed there.
use crate::events::{Area, How, note, told};
use crate::store::Store;
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Output, Run};
use crate::leaks::{self, Leak};
use crate::registry::Project;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Details {
    pub version: String,
    pub description: String,
    pub node: String,
    pub manager: String,
    /// From package.json.
    pub scripts: Vec<(String, String)>,
    /// Size of `.next/cache`; None when there is none.
    pub cache_kb: Option<u64>,
    /// Next.js leaves `.next/dev/lock` behind when it is killed, and then refuses to start.
    pub dev_lock: bool,
    /// Of the running server and everything it started.
    pub cpu: Option<f32>,
    pub health: Option<Health>,
    /// Its name on Vercel, when the folder is linked to a project there.
    pub vercel: Option<String>,
    /// None when the folder is not a git repository.
    pub git: Option<Repo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Health {
    pub ok: bool,
    /// The HTTP status and time taken, or why there was no answer.
    pub says: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Repo {
    /// Where git's own paths start; the project may be a folder inside it.
    pub root: String,
    pub branch: String,
    pub upstream: Option<String>,
    pub has_remote: bool,
    pub files: Vec<Change>,
    pub commits: Vec<Commit>,
    pub branches: Vec<String>,
    /// On the remote without a local branch, such as `origin/fix`.
    pub remote_branches: Vec<String>,
    pub stashes: Vec<Stash>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub what: &'static str,
    pub path: String,
}
impl Repo {
    /// A path of git's as the project in this folder calls it. None for what lies outside of it.
    pub fn inside<'a>(&self, folder: &str, path: &'a str) -> Option<&'a str> {
        let tidy = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_string();
        let (root, folder) = (tidy(&self.root), tidy(folder));
        // Windows does not care about capitals, and git may write them otherwise.
        let same = |a: &str, b: &str| if root.contains(':') { a.eq_ignore_ascii_case(b) } else { a == b };
        let below = folder.get(root.len()..).filter(|_| same(&folder[..root.len()], &root))?;
        match below.strip_prefix('/') {
            None => below.is_empty().then_some(path),
            Some(below) => path.strip_prefix(below)?.strip_prefix('/'),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Commit {
    pub hash: String,
    pub title: String,
    pub author: String,
    pub at: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stash {
    pub hash: String,
    pub title: String,
    pub at: u64,
}

const SHORT: Duration = Duration::from_secs(15);

fn run(host: &dyn Host, cwd: &str, argv: &[&str], timeout: Duration) -> Result<Output, String> {
    // Nobody is there to answer a password question.
    let mut run = Run::new(argv.iter().copied()).cwd(cwd).timeout(timeout).env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C.UTF-8");
    // Listed paths are names, not patterns. Only then: `git stash -u` uses a pattern itself and would leave the files behind.
    if argv.contains(&"--") {
        run = run.env("GIT_LITERAL_PATHSPECS", "1");
    }
    host.run(&run, &Cancel::default())
}

/// The output of a command that worked, or what it said went wrong.
pub(crate) fn must(host: &dyn Host, cwd: &str, argv: &[&str], timeout: Duration) -> Result<String, String> {
    let out = run(host, cwd, argv, timeout)?;
    if out.ok() {
        return Ok(out.stdout);
    }
    if out.end == End::TimedOut {
        return Err(format!("no answer in {} s", timeout.as_secs()));
    }
    let said = if out.stderr.trim().is_empty() { &out.stdout } else { &out.stderr };
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:")).take(6).collect();
    Err(if lines.is_empty() { "it failed without a message".into() } else { lines.join("\n") })
}

/// `pid` is the running server UanOps started.
pub fn details(host: &dyn Host, p: &Project, pid: Option<u32>) -> Result<Details, String> {
    let mut d = Details::default();
    if let Ok(v) = must(host, &p.path, &["node", "--version"], SHORT) {
        d.node = v.trim().trim_start_matches('v').into();
    }
    d.cache_kb = files::ask(host, &Files::Size { path: format!("{}/.next/cache", p.path) }).unwrap_or_default();
    d.dev_lock = files::ask::<Option<u64>>(host, &Files::Size { path: format!("{}/.next/dev/lock", p.path) }).unwrap_or_default().is_some();
    if let Some(s) = pid.and_then(|pid| host.services().ok()?.into_iter().find(|s| s.pid == pid && s.alive)) {
        d.cpu = Some(s.cpu_ms as f32 * 100.0 / s.uptime_ms.max(1) as f32);
    }
    if let Some(pkg) = host.read_file(&format!("{}/package.json", p.path)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        d.version = pkg["version"].as_str().unwrap_or_default().into();
        d.description = pkg["description"].as_str().unwrap_or_default().into();
        d.manager = crate::add::manager(host, &p.path, &pkg);
        d.scripts = pkg["scripts"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    }
    if let Some(url) = p.health_url.as_ref().filter(|_| pid.is_some()) {
        d.health = Some(health(host, &p.path, url));
    }
    d.vercel = crate::vercel::linked(host, &p.path);
    d.git = repo(host, &p.path)?;
    Ok(d)
}

fn health(host: &dyn Host, cwd: &str, url: &str) -> Health {
    match run(host, cwd, &["curl", "-sS", "-o", if host.windows() { "NUL" } else { "/dev/null" }, "-m", "5", "-w", "%{http_code} %{time_total}", "--", url], SHORT) {
        Ok(out) if out.ok() => {
            let (code, time) = out.stdout.trim().split_once(' ').unwrap_or_default();
            Health { ok: code.starts_with('2') || code.starts_with('3'), says: format!("{code} in {:.0} ms", time.parse::<f64>().unwrap_or(0.0) * 1000.0) }
        }
        Ok(_) => Health { ok: false, says: "No answer".into() },
        Err(e) => Health { ok: false, says: e },
    }
}

/// A commit without a branch is lost at the next switch. During a rebase none is checked out either.
pub(crate) fn on_branch(host: &dyn Host, p: &Project) -> Result<(), String> {
    must(host, &p.path, &["git", "symbolic-ref", "-q", "HEAD"], SHORT).map(drop).map_err(|_| "no branch is checked out, as in the middle of a rebase: finish that or switch to a branch first".into())
}

fn repo(host: &dyn Host, path: &str) -> Result<Option<Repo>, String> {
    let root = match run(host, path, &["git", "rev-parse", "--show-toplevel"], SHORT) {
        Ok(out) if out.ok() => out.stdout.trim_end_matches(['\n', '\r']).to_string(),
        Ok(out) if out.end == End::TimedOut => return Err("git gave no answer".into()),
        // Not a repository, or no git there at all.
        _ => return Ok(None),
    };
    let ask = |argv: &[&str]| must(host, &root, argv, SHORT);
    let status = ask(&["git", "--no-optional-locks", "status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"])?;
    let refs = |place: &str| ask(&["git", "for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", place])
        .map(|t| t.lines().map(String::from).collect::<Vec<_>>()).unwrap_or_default();
    let branches = refs("refs/heads");
    // `origin/HEAD` shortens to `origin`.
    let remote_branches = refs("refs/remotes").into_iter()
        .filter(|r| r.split_once('/').is_some_and(|(_, b)| b != "HEAD" && !branches.iter().any(|l| l == b))).collect();
    Ok(Some(Repo {
        files: changes(&status),
        // Fails in a repository without commits.
        commits: ask(&["git", "log", "-20", "--format=%h%x1f%an%x1f%ct%x1f%s"]).unwrap_or_default().lines().filter_map(|l| {
            let mut w = l.splitn(4, '\u{1f}');
            Some(Commit { hash: w.next()?.into(), author: w.next()?.into(), at: w.next()?.parse().ok()?, title: w.next()?.into() })
        }).collect(),
        stashes: ask(&["git", "stash", "list", "--format=%H%x1f%ct%x1f%gs"]).unwrap_or_default().lines().filter_map(|l| {
            let mut w = l.splitn(3, '\u{1f}');
            Some(Stash { hash: w.next()?.into(), at: w.next()?.parse().ok()?, title: w.next()?.into() })
        }).collect(),
        branch: ask(&["git", "branch", "--show-current"])?.trim().into(),
        upstream: ask(&["git", "rev-parse", "--abbrev-ref", "@{upstream}"]).ok().map(|t| t.trim().into()),
        has_remote: ask(&["git", "remote"]).is_ok_and(|t| !t.trim().is_empty()),
        branches, remote_branches, root,
    }))
}

fn changes(status: &str) -> Vec<Change> {
    status.split('\0').filter(|e| e.len() > 3 && e.is_char_boundary(3)).map(|e| {
        let what = match &e[..2] {
            "??" => "New",
            "DD" | "AA" => "Conflict",
            s if s.contains('U') => "Conflict",
            s if s.contains('D') => "Deleted",
            s if s.contains('A') => "New",
            _ => "Changed",
        };
        Change { what, path: e[3..].into() }
    }).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Exactly these files, as they were shown to the person.
    Commit { message: String, files: Vec<String> },
    /// Looks at the remote; changes no files.
    Fetch,
    Pull,
    Push,
    Switch(String),
    Create(String),
    Stash,
    /// Named by hash: `stash@{0}` may be another one by the time the button is pressed.
    StashPop(String),
    StashDrop(String),
    ClearCache,
    DeleteDevLock,
}

/// What became of a push that did not fail.
#[derive(Debug, PartialEq, Eq)]
pub enum Pushed {
    Done,
    /// Gitleaks found these in the commits, so nothing was pushed.
    Held(Vec<Leak>),
}
/// Pushes, once Gitleaks has looked if it is turned on. `seen` are the finds, by [`Leak::id`], that the person was shown and
/// lets through; any other still holds the push, and all do when Settings says so.
pub fn push(host: &dyn Host, store: &dyn Store, p: &Project, seen: &[String]) -> Result<Pushed, String> {
    let done = leaks::before_push(host, store, p).and_then(|found| {
        let block = store.load_settings()?.rules.block;
        if found.iter().any(|l| block || !seen.contains(&l.id)) {
            return Ok((Pushed::Held(found.clone()), found));
        }
        perform(host, p, &Task::Push).map(|()| (Pushed::Done, found))
    });
    match done {
        Ok((Pushed::Held(l), _)) => {
            note(store, Area::Security, Some(&p.id), How::Warn, "Held a push back", &leaks::says(&l));
            Ok(Pushed::Held(l))
        }
        Ok((Pushed::Done, found)) => {
            let passed = if found.is_empty() { String::new() } else { format!("Although Gitleaks found {}", leaks::count(found.len())) };
            note(store, Area::Git, Some(&p.id), How::Done, "Pushed", &passed);
            Ok(Pushed::Done)
        }
        Err(e) => told(store, Area::Git, Some(&p.id), "", "Could not push", Err(e)),
    }
}

/// [`perform`], noted in the activity.
pub fn task(host: &dyn Host, store: &dyn Store, p: &Project, task: &Task) -> Result<(), String> {
    if *task == Task::Push {
        return match push(host, store, p, &[])? { Pushed::Done => Ok(()), Pushed::Held(l) => Err(leaks::says(&l)) };
    }
    let (area, done, failed) = match task {
        Task::Commit { files, .. } => (Area::Git, format!("Committed {} file{}", files.len(), if files.len() == 1 { "" } else { "s" }), "Could not commit"),
        Task::Fetch => (Area::Git, String::new(), "Could not check the remote"),
        Task::Pull => (Area::Git, "Pulled".into(), "Could not pull"),
        Task::Push => (Area::Git, "Pushed".into(), "Could not push"),
        Task::Switch(b) => (Area::Git, format!("Switched to {b}"), "Could not switch branch"),
        Task::Create(b) => (Area::Git, format!("Created the branch {b}"), "Could not create a branch"),
        Task::Stash => (Area::Git, "Stashed the changes".into(), "Could not stash"),
        Task::StashPop(_) => (Area::Git, "Put a stash back".into(), "Could not put a stash back"),
        Task::StashDrop(_) => (Area::Git, "Deleted a stash".into(), "Could not delete a stash"),
        Task::ClearCache => (Area::Projects, "Cleared the Next.js cache".into(), "Could not clear the cache"),
        Task::DeleteDevLock => (Area::Projects, "Deleted the dev lock file".into(), "Could not delete the dev lock file"),
    };
    let r = perform(host, p, task);
    match (&r, task) {
        // Looking changes nothing.
        (Ok(()), Task::Fetch) => {}
        (Ok(()), Task::Commit { message, .. }) => note(store, area, Some(&p.id), How::Done, &done, message.trim()),
        _ => return told(store, area, Some(&p.id), &done, failed, r),
    }
    r
}

/// What a commit of these files says when nobody says it better: their names if they are few, or else where they are.
pub fn default_message(files: &[Change]) -> String {
    let all = |what: &str| files.iter().all(|f| f.what == what);
    let verb = if all("New") { "Add" } else if all("Deleted") { "Delete" } else { "Update" };
    let list = |words: &[&str]| match words { [] => String::new(), [one] => one.to_string(), [most @ .., last] => format!("{} and {last}", most.join(", ")) };
    let paths: Vec<Vec<&str>> = files.iter().map(|f| f.path.trim_end_matches('/').split('/').collect()).collect();
    let names: std::collections::BTreeSet<&str> = paths.iter().map(|p| p[p.len() - 1]).collect();
    let few = list(&paths.iter().map(|p| p[p.len() - 1]).collect::<Vec<_>>());
    if paths.len() == 1 || paths.len() < 4 && names.len() == paths.len() && few.len() <= 60 {
        return format!("{verb} {few}");
    }
    let mut shared = paths.first().map_or(Vec::new(), |f| f[..f.len() - 1].to_vec());
    for p in &paths {
        shared.truncate(shared.iter().zip(&p[..p.len() - 1]).take_while(|(a, b)| a == b).count());
    }
    let place = if !shared.is_empty() { shared.join("/") } else {
        let mut folders = std::collections::BTreeMap::<&str, usize>::new();
        paths.iter().filter(|p| p.len() > 1).for_each(|p| *folders.entry(p[0]).or_default() += 1);
        let mut folders: Vec<(&str, usize)> = folders.into_iter().collect();
        folders.sort_by_key(|f| std::cmp::Reverse(f.1));
        let mut said: Vec<&str> = folders.iter().take(3).map(|f| f.0).collect();
        if !said.is_empty() && (folders.len() > 3 || paths.iter().any(|p| p.len() == 1)) {
            said.push("elsewhere");
        }
        list(&said)
    };
    format!("{verb} {} files{}", files.len(), if place.is_empty() { place } else { format!(" in {place}") })
}

/// Runs to the end. A push goes through [`push`] instead, unless [`leaks::clear`] was asked. Nothing here forces: git refuses what would lose work, and that is passed on.
pub fn perform(host: &dyn Host, p: &Project, task: &Task) -> Result<(), String> {
    const NET: Duration = Duration::from_secs(120);
    const HOOKS: Duration = Duration::from_secs(300);
    const MOST: usize = 20_000;
    let git = |argv: &[&str], t: Duration| must(host, &p.path, &[&["git"], argv].concat(), t);
    match task {
        Task::Commit { message, files } => {
            if message.trim().is_empty() {
                return Err("describe the change first".into());
            }
            let now = repo(host, &p.path)?.ok_or("this folder is not a git repository")?;
            if now.files.iter().any(|f| f.what == "Conflict") {
                return Err("there are conflicts to resolve first".into());
            }
            on_branch(host, p)?;
            let files: Vec<&str> = files.iter().map(String::as_str).filter(|f| now.files.iter().any(|n| n.path == *f)).collect();
            if files.is_empty() {
                return Err("nothing is changed any more".into());
            }
            // Windows takes a command of some 32,000 characters at most, so many names go into a file.
            let list = if files.iter().map(|f| f.len() + 3).sum::<usize>() < MOST { None } else {
                Some(must(host, &now.root, &["git", "rev-parse", "--path-format=absolute", "--git-path", "uanops-files"], SHORT)?.trim().to_string())
            };
            let from = list.as_ref().map(|l| format!("--pathspec-from-file={l}"));
            let with = |argv: &[&str], names: &[&str]| -> Vec<String> {
                let names = if list.is_some() { &[] } else { names };
                argv.iter().copied().chain(from.as_deref()).chain(from.as_ref().map(|_| "--pathspec-file-nul")).chain(["--"]).chain(names.iter().copied()).map(String::from).collect()
            };
            let write = |names: &[&str]| list.as_ref().map_or(Ok(()), |l| files::write(host, l.clone(), names.join("\0")));
            let go = |argv: &[&str], names: &[&str], t| write(names).and_then(|()| must(host, &now.root, &with(argv, names).iter().map(String::as_str).collect::<Vec<_>>(), t));
            // The commit finds the others by itself, and `add` does not know one that is removed already.
            let new: Vec<&str> = files.iter().copied().filter(|f| now.files.iter().any(|n| n.path == *f && n.what == "New")).collect();
            let added = if new.is_empty() { Ok(String::new()) } else { go(&["git", "add", "-A"], &new, SHORT) };
            let done = added.and_then(|_| go(&["git", "commit", "-m", message.trim()], &files, HOOKS));
            if let Some(l) = list {
                let _ = files::remove(host, l);
            }
            done?;
        }
        Task::Fetch => drop(git(&["fetch", "--prune"], NET)?),
        // Never a surprise merge commit.
        Task::Pull => drop(git(&["pull", "--ff-only"], NET)?),
        Task::Push => {
            if git(&["rev-parse", "--abbrev-ref", "@{upstream}"], SHORT).is_ok() { git(&["push"], NET)? } else { git(&["push", "-u", "origin", "HEAD"], NET)? };
        }
        Task::Switch(b) => {
            named(b)?;
            // `origin/fix` becomes a local `fix` that follows it.
            let remote = git(&["show-ref", "--verify", "--quiet", &format!("refs/remotes/{b}")], SHORT).is_ok();
            if remote { git(&["switch", "--track", b], HOOKS)? } else { git(&["switch", b], HOOKS)? };
        }
        Task::Create(b) => {
            named(b)?;
            git(&["switch", "-c", b], HOOKS)?;
        }
        Task::Stash => drop(git(&["stash", "push", "--include-untracked"], SHORT)?),
        Task::StashPop(hash) => drop(git(&["stash", "pop", &stash(&git, hash)?], SHORT)?),
        Task::StashDrop(hash) => drop(git(&["stash", "drop", &stash(&git, hash)?], SHORT)?),
        Task::ClearCache => files::remove_in(host, &p.path, ".next/cache")?,
        Task::DeleteDevLock => files::remove_in(host, &p.path, ".next/dev/lock")?,
    }
    Ok(())
}

fn named(branch: &str) -> Result<(), String> {
    let fine = !branch.is_empty() && !branch.starts_with('-') && branch.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c));
    if fine { Ok(()) } else { Err("a branch name has letters, digits, and . _ - / only".into()) }
}

fn stash(git: &impl Fn(&[&str], Duration) -> Result<String, String>, hash: &str) -> Result<String, String> {
    let list = git(&["stash", "list", "--format=%H"], SHORT)?;
    list.lines().position(|h| h == hash).map(|i| format!("stash@{{{i}}}")).ok_or("that stash is no longer there".into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A clone with one commit, and its bare remote beside it.
    fn setup(name: &str) -> (Dir, Project) {
        let dir = std::env::temp_dir().join(format!("uanops-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        sh(&dir, "git init -q --bare -b main remote.git && git clone -q remote.git app 2>/dev/null && cd app && git config user.name T && git config user.email t@example.com \
            && git config commit.gpgsign false && git switch -q -c main 2>/dev/null; echo one > a.txt; echo '{\"version\":\"1.2.3\",\"scripts\":{\"dev\":\"x\"}}' > package.json; git add -A && git commit -qm 'First one' && git push -q -u origin main");
        let p = serde_json::from_value(serde_json::json!({ "id": "app", "name": "App", "path": dir.join("app"), "port": 3000, "category": "X" })).unwrap();
        (Dir(dir), p)
    }
    fn sh(dir: &std::path::Path, script: &str) {
        let out = std::process::Command::new("sh").args(["-c", script]).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn says_what_a_commit_does() {
        let said = |all: &[(&'static str, &str)]| default_message(&all.iter().map(|(what, path)| Change { what, path: path.to_string() }).collect::<Vec<_>>());
        assert_eq!(said(&[("Changed", "src/app/page.tsx")]), "Update page.tsx");
        assert_eq!(said(&[("New", "docs/")]), "Add docs");
        assert_eq!(said(&[("Deleted", "a.txt"), ("Deleted", "b.txt")]), "Delete a.txt and b.txt");
        assert_eq!(said(&[("New", "src/app/a/x.ts"), ("Changed", "src/app/b.ts"), ("New", "src/app/a/y.ts")]), "Update x.ts, b.ts and y.ts");
        assert_eq!(said(&[("New", "src/a.ts"), ("New", "srcs/a.ts")]), "Add 2 files in src and srcs");
        assert_eq!(said(&["app/a/1", "app/a/2", "app/b/3", "app/4"].map(|p| ("Changed", p))), "Update 4 files in app");
        assert_eq!(said(&["app/1", "ui/2", "ui/3", "ui/4", "lib/5", "lib/6", "a.txt"].map(|p| ("Changed", p))), "Update 7 files in ui, lib, app and elsewhere");
        assert_eq!(said(&["app/1", "ui/2", "lib/3", "ui/4", "x/5"].map(|p| ("Changed", p))), "Update 5 files in ui, app, lib and elsewhere");
        assert_eq!(said(&["a", "b", "c", "d"].map(|p| ("Changed", p))), "Update 4 files");
    }

    #[test]
    fn knows_a_file_by_its_name_in_the_project() {
        let at = |root: &str| Repo { root: root.into(), branch: String::new(), upstream: None, has_remote: false, files: vec![], commits: vec![], branches: vec![], remote_branches: vec![], stashes: vec![] };
        assert_eq!(at("/a/b").inside("/a/b/", "package.json"), Some("package.json"));
        assert_eq!(at("/a").inside("/a/b", "b/package.json"), Some("package.json"));
        assert_eq!((at("/a").inside("/a/b", "bc/package.json"), at("/a").inside("/ab", "x"), at("/a/b").inside("/a", "x")), (None, None, None));
        assert_eq!(at("C:/Work").inside("c:\\work\\app", "app/x"), Some("x"));
    }

    #[test]
    fn shows_commits_and_pushes_only_what_was_listed() {
        let ((dir, p), h) = (setup("commit"), LocalHost::new());
        let app = dir.0.join("app");
        sh(&app, "echo two >> a.txt; echo new > 'b *.txt'; mkdir -p .next/cache .next/dev; echo x > .next/cache/f; touch .next/dev/lock; echo .next > .gitignore");
        let d = details(&h, &p, None).unwrap();
        assert_eq!((d.version.as_str(), d.dev_lock, d.cache_kb.is_some()), ("1.2.3", true, true));
        let g = d.git.unwrap();
        assert_eq!((g.branch.as_str(), g.upstream.as_deref(), g.commits[0].title.as_str()), ("main", Some("origin/main"), "First one"));
        let files: Vec<String> = g.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(files, ["a.txt", ".gitignore", "b *.txt"]);
        // Changed after the list was shown: stays out.
        sh(&app, "echo later > c.txt");
        assert!(perform(&h, &p, &Task::Commit { message: " ".into(), files: files.clone() }).is_err());
        perform(&h, &p, &Task::Commit { message: "Say \"two\" & $HOME".into(), files: files.clone() }).unwrap();
        let g = details(&h, &p, None).unwrap().git.unwrap();
        assert_eq!((g.commits[0].title.as_str(), g.files.len(), g.files[0].path.as_str()), ("Say \"two\" & $HOME", 1, "c.txt"));
        assert!(perform(&h, &p, &Task::Commit { message: "Again".into(), files }).unwrap_err().contains("nothing"));
        perform(&h, &p, &Task::Push).unwrap();
        sh(&dir.0, "git -C remote.git log -1 --format=%s | grep -q two");
        perform(&h, &p, &Task::ClearCache).unwrap();
        perform(&h, &p, &Task::DeleteDevLock).unwrap();
        let d = details(&h, &p, None).unwrap();
        assert_eq!((d.cache_kb, d.dev_lock), (None, false));
    }

    #[test]
    fn commits_more_files_than_fit_on_a_command_line() {
        let ((dir, p), h) = (setup("many"), LocalHost::new());
        let app = dir.0.join("app");
        sh(&app, "for i in $(seq 300); do echo x > \"a file with quite a long name, number $i, to fill [the] line é.txt\"; done; git rm -q --cached a.txt; mv a.txt '*.txt'");
        let files: Vec<String> = details(&h, &p, None).unwrap().git.unwrap().files.into_iter().map(|f| f.path).filter(|f| f != "*.txt").collect();
        perform(&h, &p, &Task::Commit { message: "Many".into(), files }).unwrap();
        sh(&app, "[ \"$(git show --name-only --format= HEAD | wc -l)\" = 301 ]; [ \"$(git status --porcelain)\" = '?? *.txt' ]; ! ls .git/uanops-files");
    }

    #[test]
    fn commits_only_on_a_branch() {
        let ((dir, p), h) = (setup("detached"), LocalHost::new());
        let app = dir.0.join("app");
        sh(&app, "git checkout -q --detach && echo x > new.txt");
        let commit = || perform(&h, &p, &Task::Commit { message: "New".into(), files: vec!["new.txt".into()] });
        assert!(commit().unwrap_err().contains("no branch is checked out"));
        sh(&app, "[ \"$(git status --porcelain)\" = '?? new.txt' ]");
        // The way out that the page offers.
        perform(&h, &p, &Task::Create("fix/one".into())).unwrap();
        commit().unwrap();
    }

    #[test]
    fn branches_and_stashes() {
        let ((dir, p), h) = (setup("branch"), LocalHost::new());
        let app = dir.0.join("app");
        perform(&h, &p, &Task::Create("fix/one".into())).unwrap();
        for bad in ["", "-f", "a b", "a;b"] {
            assert!(perform(&h, &p, &Task::Switch(bad.into())).is_err(), "{bad}");
        }
        // A new branch has no upstream yet.
        perform(&h, &p, &Task::Push).unwrap();
        perform(&h, &p, &Task::Switch("main".into())).unwrap();
        sh(&app, "git branch -q -D fix/one");
        assert_eq!(details(&h, &p, None).unwrap().git.unwrap().remote_branches, ["origin/fix/one"]);
        perform(&h, &p, &Task::Switch("origin/fix/one".into())).unwrap();
        let g = details(&h, &p, None).unwrap().git.unwrap();
        assert_eq!((g.branch.as_str(), g.upstream.as_deref(), g.remote_branches.len()), ("fix/one", Some("origin/fix/one"), 0));
        for text in ["first", "second"] {
            sh(&app, &format!("echo {text} > {text}.txt"));
            perform(&h, &p, &Task::Stash).unwrap();
        }
        let g = details(&h, &p, None).unwrap().git.unwrap();
        assert_eq!((g.stashes.len(), g.files.len()), (2, 0));
        // The older one, whatever its number is by now.
        perform(&h, &p, &Task::StashPop(g.stashes[1].hash.clone())).unwrap();
        assert!(app.join("first.txt").exists() && !app.join("second.txt").exists());
        perform(&h, &p, &Task::StashDrop(g.stashes[0].hash.clone())).unwrap();
        assert!(perform(&h, &p, &Task::StashDrop(g.stashes[0].hash.clone())).unwrap_err().contains("no longer"));
    }

    #[test]
    fn pull_only_moves_forward() {
        let ((dir, p), h) = (setup("pull"), LocalHost::new());
        sh(&dir.0, "git clone -q remote.git other && cd other && git config user.name T && git config user.email t@example.com && git config commit.gpgsign false && echo x > x.txt && git add -A && git commit -qm Theirs && git push -q");
        perform(&h, &p, &Task::Fetch).unwrap();
        perform(&h, &p, &Task::Pull).unwrap();
        assert_eq!(details(&h, &p, None).unwrap().git.unwrap().commits[0].title, "Theirs");
        sh(&dir.0, "cd other && echo y > y.txt && git add -A && git commit -qm More && git push -q; cd ../app && echo z > z.txt && git add -A && git commit -qm Mine");
        assert!(perform(&h, &p, &Task::Pull).is_err());
        assert_eq!(details(&h, &p, None).unwrap().git.unwrap().commits[0].title, "Mine");
    }

    #[test]
    fn a_folder_without_git() {
        let dir = Dir(std::env::temp_dir().join(format!("uanops-project-none-{}", std::process::id())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "n", "name": "N", "path": dir.0, "port": 3000, "category": "X" })).unwrap();
        assert_eq!(details(&LocalHost::new(), &p, None).unwrap().git, None);
    }
}
