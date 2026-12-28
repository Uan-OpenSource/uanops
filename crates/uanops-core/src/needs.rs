//! What UanOps and the projects need from a machine, and whether it is there. Only looks; nothing is installed.
use crate::holders::accepts;
use crate::host::files::{self, Files};
use crate::host::{Cancel, Host, Run};
use crate::hosts::Hosts;
use crate::registry::{HostId, Project};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Program {
    pub name: &'static str,
    /// None when it is not installed. Empty when it is, but does not say its version.
    pub version: Option<String>,
    pub site: &'static str,
    pub what_for: &'static str,
    /// The projects that use it, for a package manager.
    pub used_by: Vec<String>,
    /// Projects that ask for a newer one than is there, with what they ask for.
    pub too_old_for: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Machine {
    pub host: HostId,
    pub programs: Vec<Program>,
    /// Why it could not be asked.
    pub problem: Option<String>,
}
impl Machine {
    pub fn missing(&self) -> impl Iterator<Item = &Program> {
        self.programs.iter().filter(|p| p.version.is_none())
    }
}

/// Command, name, where to get it, what it is for.
type Known = (&'static str, &'static str, &'static str, &'static str);
const NODE: Known = ("node", "Node.js", "https://nodejs.org", "Starts, scans and updates projects.");
const NPM: Known = ("npm", "npm", "https://docs.npmjs.com/downloading-and-installing-node-js-and-npm", "Looks up updates and vulnerabilities.");
const GIT: Known = ("git", "Git", "https://git-scm.com", "Shows what changed, and lets you undo an update.");
const CURL: Known = ("curl", "curl", "https://curl.se/download.html", "Looks up packages and versions.");
const MANAGERS: [Known; 3] = [
    ("pnpm", "pnpm", "https://pnpm.io/installation", "Installs packages and runs scripts."),
    ("yarn", "Yarn", "https://yarnpkg.com/getting-started/install", "Installs packages and runs scripts."),
    ("bun", "Bun", "https://bun.sh/docs/installation", "Installs packages and runs scripts."),
];

fn ask(h: &dyn Host, (bin, name, site, what_for): Known) -> Result<Program, String> {
    let version = files::which(h, bin)?.map(|_| {
        let mut run = Run::new([bin, "--version"]).timeout(Duration::from_secs(20));
        // Corepack's stand-ins would download the program first, only to say its version.
        run.env.insert("COREPACK_ENABLE_NETWORK".into(), "0".into());
        let said = h.run(&run, &Cancel::default()).ok().filter(|o| o.ok()).map_or(String::new(), |o| o.stdout);
        said.split_whitespace().map(|w| w.trim_start_matches('v')).find(|w| w.starts_with(|c: char| c.is_ascii_digit())).unwrap_or_default().to_string()
    });
    Ok(Program { name, version, site, what_for, ..Program::default() })
}

/// What a machine needs before there are projects on it.
pub fn basics(h: &dyn Host) -> Result<Vec<Program>, String> {
    let mut out = vec![ask(h, NODE)?];
    // They come together, except in some Linux distros. Without Node.js there is one thing to get, not two.
    if out[0].version.is_some() {
        out.push(ask(h, NPM)?);
    }
    out.push(ask(h, GIT)?);
    // Windows has it.
    if !h.windows() || files::which(h, "curl")?.is_none() {
        out.push(ask(h, CURL)?);
    }
    Ok(out)
}

/// The Node.js a project asks for, when the one that is there is older. A project that asks for an older one is left alone:
/// most of them run all the same.
fn wants_newer(pkg: &Value, node: &str) -> Option<String> {
    let range = pkg["engines"]["node"].as_str()?.trim();
    if range.is_empty() || accepts(range, node) != Some(false) {
        return None;
    }
    let major: u64 = node.split('.').next()?.parse().ok()?;
    (major..major + 40).any(|m| accepts(range, &format!("{m}.999.999")) == Some(true)).then(|| range.to_string())
}

/// What is needed on one machine for these projects, which are all on it.
fn on(h: &dyn Host, projects: &[&Project]) -> Result<Vec<Program>, String> {
    let mut out = basics(h)?;
    let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in projects {
        // One without a package.json, or whose folder is gone, needs nothing that is known here.
        let Some(pkg) = h.read_file(&format!("{}/package.json", p.path)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        used.entry(crate::add::manager(h, &p.path, &pkg)).or_default().push(p.name.clone());
        let node = &mut out[0];
        if let Some(range) = node.version.as_deref().and_then(|v| wants_newer(&pkg, v)) {
            node.too_old_for.push((p.name.clone(), range));
        }
    }
    for known in MANAGERS {
        if let Some(who) = used.remove(known.0) {
            out.push(Program { used_by: who, ..ask(h, known)? });
        }
    }
    Ok(out)
}

/// Every machine with projects, or this one when there are none yet. `again` also finds what was installed since UanOps opened.
pub fn look(hosts: &Hosts, projects: &[Project], again: bool) -> Vec<Machine> {
    let mut at: BTreeMap<HostId, Vec<&Project>> = BTreeMap::new();
    for p in projects {
        at.entry(p.host.clone()).or_default().push(p);
    }
    if at.is_empty() {
        at.insert(HostId::Local, Vec::new());
    }
    let one = |id: &HostId, all: &[&Project]| -> Result<Vec<Program>, String> {
        let h = hosts.get(id)?;
        if again {
            h.files(&Files::Again)?;
        }
        on(&*h, all)
    };
    at.into_iter().map(|(host, all)| {
        let (programs, problem) = one(&host, &all).map_or_else(|e| (Vec::new(), Some(e)), |p| (p, None));
        Machine { host, programs, problem }
    }).collect()
}

/// Whether this computer has one of them, by its command. The installer asks this too.
pub fn has(bin: &str) -> Result<bool, String> {
    let known = [NODE, NPM, GIT, CURL].iter().chain(&MANAGERS).any(|k| k.0 == bin);
    if !known {
        return Err(format!("{bin} is not one of the programs UanOps looks for"));
    }
    Ok(files::which(&crate::host::LocalHost::new(), bin)?.is_some())
}

/// What is missing for a project that is about to be added, in whole sentences.
pub(crate) fn lacks(h: &dyn Host, manager: &str, pkg: &Value) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let node = ask(h, NODE)?;
    let gone = |k: Known| format!("{} is not installed there, and this project needs it. You can get it from {}.", k.1, k.2);
    match &node.version {
        None => out.push(gone(NODE)),
        Some(v) => out.extend(wants_newer(pkg, v).map(|range| format!("This project asks for Node.js {range}, and {v} is installed."))),
    }
    if let Some(known) = MANAGERS.iter().chain([&NPM]).find(|k| k.0 == manager)
        && !(manager == "npm" && node.version.is_none())
        && files::which(h, manager)?.is_none()
    {
        out.push(gone(*known));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_an_older_node_is_too_old() {
        let wants = |range: &str, node: &str| wants_newer(&json!({ "engines": { "node": range } }), node);
        assert_eq!(wants(">=22.12", "20.1.0").as_deref(), Some(">=22.12"));
        assert_eq!(wants(">=22.12", "22.5.0").as_deref(), Some(">=22.12"));
        assert_eq!(wants("^20 || ^22", "18.0.0").as_deref(), Some("^20 || ^22"));
        for (range, node) in [(">=22.12", "24.0.0"), ("18.x", "24.0.0"), ("lts/*", "18.0.0"), ("", "18.0.0"), ("*", "18.0.0")] {
            assert_eq!(wants(range, node), None, "{range} with {node}");
        }
        assert_eq!(wants_newer(&json!({}), "18.0.0"), None);
    }

    #[test]
    fn names_the_projects_behind_a_package_manager() {
        let tmp = crate::store::TempDir::new();
        let put = |name: &str, text: &str| {
            std::fs::create_dir_all(tmp.0.join(name)).unwrap();
            std::fs::write(tmp.0.join(name).join("package.json"), text).unwrap();
            serde_json::from_value::<Project>(json!({ "id": name, "name": name, "path": tmp.0.join(name), "port": 3000, "category": "x" })).unwrap()
        };
        let all = [put("limpet", r#"{"packageManager":"bun@1.3.0"}"#), put("whelk", r#"{"packageManager":"bun@1.3.0","engines":{"node":">=999"}}"#), put("cockle", "{}")];
        let h = crate::host::LocalHost::at(tmp.0.join("data"));
        let got = on(&h, &all.iter().collect::<Vec<_>>()).unwrap();
        let bun = got.iter().find(|p| p.name == "Bun").unwrap();
        assert_eq!(bun.used_by, ["limpet", "whelk"]);
        assert!(!got.iter().any(|p| p.name == "pnpm" || p.name == "Yarn"), "nobody uses those");
        if got[0].version.is_some() {
            assert!(got[0].too_old_for.is_empty(), "no such version within reach");
        }
        let none = look(&Hosts::new(None), &[], true);
        assert_eq!((none.len(), &none[0].host), (1, &HostId::Local));
        assert!(none[0].programs.iter().any(|p| p.name == "Git"));
    }
}
