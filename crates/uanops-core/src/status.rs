//! What a project is doing right now. Read-only: nothing here changes a project.
use crate::host::{Cancel, Host, Run, Service, ServiceState};
use crate::hosts::Hosts;
use crate::registry::{HostId, Project, Registry};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Git {
    /// None when HEAD is detached.
    pub branch: Option<String>,
    /// Changed, staged, conflicted and untracked entries.
    pub changed: u32,
    /// Commits to push and pull; None when the branch has no upstream.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    /// Something is listening on the project's port. It may not be the project itself.
    pub port_open: bool,
    /// None when the folder is not a git repository.
    pub git: Option<Git>,
    /// The server UanOps started for it, running or ended.
    pub service: Option<ServiceState>,
}

/// Err when the project cannot be looked at: its folder is gone or its host is unreachable.
pub fn read(host: &dyn Host, p: &Project) -> Result<Status, String> {
    if !host.is_dir(&p.path)? {
        return Err(format!("{} is not a folder", p.path));
    }
    Ok(Status { port_open: host.port_open(p.port)?, git: git(host, &p.path)?, service: None })
}

/// Every project's status, in registry order. Each host is connected once, so one that is down fails once.
pub fn read_all(hosts: &Hosts, r: &Registry) -> Vec<Result<Status, String>> {
    let mut ids: Vec<&HostId> = r.projects.iter().map(|p| &p.host).collect();
    ids.sort();
    ids.dedup();
    type Reached = Result<(Arc<dyn Host>, Vec<ServiceState>), String>;
    let reached = parallel(&ids, ids.len(), |id| -> Reached {
        let host = hosts.get(id)?;
        let services = host.services()?;
        Ok((host, services))
    });
    let reached: BTreeMap<&HostId, Reached> = ids.into_iter().zip(reached).collect();
    parallel(&r.projects, 5, |p| {
        let (host, services) = reached[&p.host].as_ref().map_err(Clone::clone)?;
        let mut s = read(host.as_ref(), p)?;
        // An id reused for another folder must not show the old one's server.
        s.service = services.iter().find(|s| s.id == p.id && s.cwd == p.path).cloned();
        Ok(s)
    })
}

fn script<'a>(p: &'a Project, name: &str) -> Option<&'a String> {
    p.scripts.get(name).filter(|c| !c.trim().is_empty())
}

fn service(p: &Project, build: Option<String>, command: String) -> Service {
    let production = build.is_some();
    let mut env = p.env.clone();
    env.extend([("NODE_ENV", if production { "production" } else { "development" }), ("FORCE_COLOR", "1")].map(|(k, v)| (k.into(), v.into())));
    Service { id: p.id.clone(), command, build, production, cwd: p.path.clone(), port: p.port, env }
}

/// The project's dev server as the host should run it.
pub fn dev_server(p: &Project) -> Result<Service, String> {
    Ok(service(p, None, script(p, "dev").ok_or("it has no `dev` script")?.clone()))
}

/// Builds, then serves the build. Most projects register only `dev` and `build`; `start` then comes from package.json.
pub fn production_server(host: &dyn Host, p: &Project) -> Result<Service, String> {
    let build = script(p, "build").ok_or("it has no `build` script")?;
    let start = match script(p, "start") {
        Some(s) => s.clone(),
        None => {
            let text = host.read_file(&format!("{}/package.json", p.path))?;
            let pkg: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("package.json: {e}"))?;
            pkg["scripts"]["start"].as_str().ok_or("it has no `start` script")?;
            let tool = build.split_whitespace().next().filter(|t| ["npm", "pnpm", "yarn", "bun"].contains(t)).unwrap_or("npm");
            format!("{tool} run start")
        }
    };
    Ok(service(p, Some(build.clone()), start))
}

/// How long a dev server gets to end by itself, as in the old HexOps.
pub const GRACE: Duration = Duration::from_secs(4);

fn git(host: &dyn Host, path: &str) -> Result<Option<Git>, String> {
    // Without this flag `git status` may rewrite the index and collide with the user's own git command.
    let run = Run::new(["git", "--no-optional-locks", "status", "--porcelain=v2", "--branch"])
        .cwd(path)
        .env("LC_ALL", "C")
        .timeout(Duration::from_secs(10));
    let out = match host.run(&run, &Cancel::default()) {
        // Git is not installed there, as on many Windows machines; the rest of the status still holds.
        Err(e) if e.starts_with("could not start git") => return Ok(None),
        r => r?,
    };
    if out.ok() {
        return Ok(Some(parse(&out.stdout)));
    }
    if out.stderr.contains("not a git repository") {
        return Ok(None);
    }
    Err(format!("git status failed: {}", out.stderr.lines().next().unwrap_or("no answer in 10 s")))
}

fn parse(text: &str) -> Git {
    let mut g = Git::default();
    for line in text.lines() {
        if let Some(b) = line.strip_prefix("# branch.head ") {
            g.branch = (b != "(detached)").then(|| b.into());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut n = ab.split(' ').map(|x| x.trim_start_matches(['+', '-']).parse().ok());
            (g.ahead, g.behind) = (n.next().flatten(), n.next().flatten());
        } else if !line.starts_with('#') && !line.is_empty() {
            g.changed += 1;
        }
    }
    g
}

/// Runs `f` over `items`, `limit` at a time, keeping their order.
pub fn parallel<T: Sync, R: Send>(items: &[T], limit: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, R)>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..limit.min(items.len()) {
            s.spawn(|| {
                while let Some((i, item)) = { let i = next.fetch_add(1, Ordering::Relaxed); items.get(i).map(|x| (i, x)) } {
                    let r = f(item);
                    done.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_counts_and_changes() {
        let g = parse("# branch.oid abc\n# branch.head feat/x\n# branch.upstream origin/feat/x\n# branch.ab +2 -1\n1 .M N... 100644 100644 100644 a b src/a.ts\n2 R. N... 100644 100644 100644 a b R100 new\told\nu UU N... 1 2 3 4 a b c conflict\n? # odd name\n");
        assert_eq!(g, Git { branch: Some("feat/x".into()), changed: 4, ahead: Some(2), behind: Some(1) });
        let g = parse("# branch.oid abc\n# branch.head (detached)\n");
        assert_eq!(g, Git::default());
    }

    #[test]
    fn parallel_keeps_order_and_respects_the_limit() {
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let out = parallel(&(0..20).collect::<Vec<u32>>(), 5, |n| {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
            now.fetch_sub(1, Ordering::SeqCst);
            n * 2
        });
        assert_eq!(out, (0..20).map(|n| n * 2).collect::<Vec<_>>());
        assert!((2..=5).contains(&most.into_inner()));
        assert!(parallel(&[] as &[u32], 5, |n| *n).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn reads_a_real_repository() {
        use crate::host::LocalHost;
        use crate::registry::{HostId, Registry, import};
        let tmp = crate::store::TempDir::new();
        let path = tmp.0.to_str().unwrap();
        let mut r = Registry::default();
        let old = serde_json::json!({ "projects": [{ "id": "a", "name": "A", "path": path, "port": 9, "category": "X" }] });
        import(&old.to_string(), &HostId::Local, &mut r).unwrap();
        let (host, mut p) = (LocalHost::new(), r.projects.remove(0));
        assert_eq!(read(&host, &p).unwrap().git, None);
        let init = Run::new(["git", "init", "-q", "-b", "trunk"]).cwd(path);
        assert!(host.run(&init, &Cancel::default()).unwrap().ok());
        std::fs::write(tmp.0.join("new file"), "x").unwrap();
        let git = read(&host, &p).unwrap().git.unwrap();
        assert_eq!((git.branch.as_deref(), git.changed, git.ahead), (Some("trunk"), 1, None));
        p.path += "/gone";
        assert!(read(&host, &p).is_err());
    }
}
