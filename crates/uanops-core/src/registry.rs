//! The list of projects UanOps manages, and the one-time import from the old `hexops.config.json`.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

/// Where a project's files and tools live: this machine, or a WSL distro reached through an agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum HostId {
    #[default]
    Local,
    Wsl(String),
}

impl fmt::Display for HostId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Local => f.write_str("local"),
            Self::Wsl(d) => write!(f, "wsl:{d}"),
        }
    }
}
impl FromStr for HostId {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.split_once(':') {
            None if s == "local" => Ok(Self::Local),
            Some(("wsl", d)) if !d.is_empty() => Ok(Self::Wsl(d.into())),
            _ => Err(format!("`{s}` is not a host; use `local` or `wsl:<distro>`")),
        }
    }
}
impl TryFrom<String> for HostId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}
impl From<HostId> for String {
    fn from(h: HostId) -> String {
        h.to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHub {
    pub owner: String,
    pub repo: String,
}

/// What a person changed about the checks of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checking {
    /// Not run, by name.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub off: BTreeSet<String>,
    /// Commands by name: new checks, or instead of the ones found.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub own: BTreeMap<String, String>,
    /// Steps that UanOps does not know and may run all the same, exactly as it names them.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub allowed: BTreeSet<String>,
}
impl Checking {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prepare {
    #[default]
    Off,
    /// What fixes a vulnerability without a new major version.
    Security,
    /// That, and every other update that is not a new major version.
    Routine,
}
impl Prepare {
    pub const ALL: [Prepare; 3] = [Prepare::Off, Prepare::Security, Prepare::Routine];
    pub fn id(self) -> &'static str {
        match self { Self::Off => "off", Self::Security => "security", Self::Routine => "routine" }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Off => "Off", Self::Security => "Security fixes", Self::Routine => "All but new majors" }
    }
    fn is_off(&self) -> bool {
        *self == Self::Off
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub host: HostId,
    /// In the host's own form: a Linux path for a WSL project.
    pub path: String,
    pub port: u16,
    pub category: String,
    #[serde(default)]
    pub scripts: BTreeMap<String, String>,
    /// Packages left out of updates.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub holds: BTreeSet<String>,
    /// What its installs go through, by tool id.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub gates: BTreeSet<String>,
    /// The install scripts of packages that were asked about, with the answer.
    #[serde(default, skip_serializing_if = "crate::builds::Builds::is_empty")]
    pub builds: crate::builds::Builds,
    /// What becomes of the others. None goes by the setting for all projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_rule: Option<crate::builds::Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHub>,
    /// Started when UanOps opens.
    #[serde(default)]
    pub autostart: bool,
    /// Started again when it ends by itself, while UanOps is open.
    #[serde(default)]
    pub restart_on_crash: bool,
    /// Pulled before its dev server starts.
    #[serde(default)]
    pub pull_on_start: bool,
    /// The person said so. Then nobody is told that its folder is not linked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_on_vercel: bool,
    /// Asked for while it runs, to see whether it works and not just whether it is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_url: Option<String>,
    /// Updates UanOps makes by itself, left uncommitted.
    #[serde(default, skip_serializing_if = "Prepare::is_off")]
    pub prepare: Prepare,
    /// How its updates are checked, where that is not what UanOps finds by itself.
    #[serde(default, skip_serializing_if = "Checking::is_plain")]
    pub checking: Checking,
    /// Findings about its overrides that are false, as the person says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub false_alarms: Vec<crate::alarms::Mark>,
    /// Added to its server's environment, over `.env` files. Values may be secrets: show names only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// How tools work on it, from Settings. Only there while one runs, see [`crate::tools::equipped`].
    #[serde(skip)]
    pub rules: crate::tools::Rules,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    /// In display order.
    pub categories: Vec<String>,
    pub projects: Vec<Project>,
}

impl Registry {
    pub fn get(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    /// Sends the installs of these projects through tools too.
    pub fn gate(&mut self, ids: &[String], gates: &BTreeSet<String>) {
        for p in self.projects.iter_mut().filter(|p| ids.contains(&p.id)) {
            p.gates.extend(gates.iter().cloned());
        }
    }

    pub(crate) fn push(&mut self, p: Project) {
        if !self.categories.contains(&p.category) {
            self.categories.push(p.category.clone());
        }
        self.projects.push(p);
    }

    /// Copies in the projects registered with the UanOps inside `distro`. Ones already here stay as they are.
    pub fn add_from_distro(&mut self, distro: &str, theirs: Registry) -> Imported {
        let mut report = Imported::default();
        for c in theirs.categories {
            if !self.categories.contains(&c) {
                self.categories.push(c);
            }
        }
        for mut p in theirs.projects {
            if self.get(&p.id).is_some() {
                report.skipped.push(p.id);
                continue;
            }
            if p.host == HostId::Local {
                p.host = HostId::Wsl(distro.into());
            }
            report.added.push(p.id.clone());
            self.push(p);
        }
        report
    }
}

/// What an import did, for the person who ran it.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Imported {
    pub added: Vec<String>,
    /// Already registered; left exactly as they were.
    pub skipped: Vec<String>,
    /// Settings in the old file that have no home here yet. Names only: values may be secrets.
    pub not_carried_over: BTreeSet<String>,
    /// Not added, because looking at them could run something nobody has agreed to.
    pub waiting: Vec<Waiting>,
}

/// A project that an import leaves out until the person agrees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub id: String,
    pub name: String,
    pub path: String,
    /// The Git settings of its folder that start programs.
    pub starts: Vec<String>,
    /// Why UanOps could not look for those.
    pub problem: Option<String>,
}

#[derive(Deserialize)]
struct OldConfig {
    projects: Vec<OldProject>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(flatten)]
    rest: BTreeMap<String, serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct OldProject {
    id: String,
    name: String,
    path: String,
    port: u16,
    category: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    scripts: BTreeMap<String, String>,
    #[serde(default)]
    holds: BTreeSet<String>,
    github: Option<GitHub>,
    #[serde(default)]
    autostart: bool,
    #[serde(default)]
    plugins: BTreeMap<String, OldPlugin>,
    #[serde(flatten)]
    rest: BTreeMap<String, serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
struct OldPlugin {
    #[serde(default)]
    enabled: bool,
}

/// Adds the old file's projects to `into`. Nothing is changed unless the whole file is good.
pub fn import(old: &str, host: &HostId, into: &mut Registry) -> Result<Imported, String> {
    let old: OldConfig = serde_json::from_str(old).map_err(|e| format!("not a HexOps config: {e}"))?;
    let mut next = into.clone();
    let mut report = Imported::default();
    let mut seen = BTreeSet::new();
    report.not_carried_over.extend(old.rest.into_keys().filter(|k| !k.starts_with('$')));
    for c in old.categories {
        if !next.categories.contains(&c) {
            next.categories.push(c);
        }
    }
    for p in old.projects {
        if p.id.trim().is_empty() {
            return Err(format!("the project named `{}` has no id", p.name));
        }
        if !seen.insert(p.id.clone()) {
            return Err(format!("two projects share the id `{}`", p.id));
        }
        if next.get(&p.id).is_some() {
            report.skipped.push(p.id);
            continue;
        }
        report.not_carried_over.extend(p.rest.into_keys().map(|k| format!("project {k}")));
        report.added.push(p.id.clone());
        next.push(Project {
            id: p.id, name: p.name, description: p.description, host: host.clone(), path: p.path, port: p.port,
            category: p.category, scripts: p.scripts, rules: Default::default(), builds: Default::default(), build_rule: None, holds: p.holds, gates: p.plugins.into_iter().filter(|(_, g)| g.enabled).map(|(id, _)| id).collect(), github: p.github, autostart: p.autostart, restart_on_crash: false, pull_on_start: false, not_on_vercel: false, health_url: None, prepare: Default::default(), checking: Default::default(), false_alarms: Vec::new(), env: BTreeMap::new(),
        });
    }
    *into = next;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = r#"{
        "settings": { "integrations": { "vercel": { "token": "SECRET" } } },
        "categories": ["Product", "Client"],
        "projects": [
            { "id": "tidepool", "name": "Tidepool", "path": "/p/tidepool", "port": 3001, "category": "Product",
              "scripts": { "dev": "pnpm dev", "build": "pnpm build" }, "holds": ["eslint"], "plugins": { "safe-chain": { "enabled": true }, "other": { "enabled": false } }, "autostart": true,
              "github": { "owner": "o", "repo": "r" }, "propagation": {} },
            { "id": "birdlog", "name": "Birdlog", "path": "/p/birdlog", "port": 3032, "category": "Personal", "scripts": {} }
        ]
    }"#;

    #[test]
    fn imports_projects_and_reports_what_was_left_behind() {
        let mut r = Registry::default();
        let host = HostId::Wsl("Ubuntu".into());
        let report = import(OLD, &host, &mut r).unwrap();
        assert_eq!(report.added, ["tidepool", "birdlog"]);
        assert_eq!(report.not_carried_over.iter().map(String::as_str).collect::<Vec<_>>(), ["project propagation", "settings"]);
        assert_eq!(r.categories, ["Product", "Client", "Personal"]);
        let p = r.get("tidepool").unwrap();
        assert_eq!((p.port, &p.host, p.autostart), (3001, &host, true));
        assert_eq!(p.gates, ["safe-chain".to_string()].into());
        assert!(p.holds.contains("eslint") && p.github.is_some());
        let saved = serde_json::to_string(&r).unwrap() + &serde_json::to_string(&report).unwrap();
        assert!(!saved.contains("SECRET"));
    }

    #[test]
    fn importing_again_changes_nothing() {
        let mut r = Registry::default();
        import(OLD, &HostId::Local, &mut r).unwrap();
        r.projects[0].name = "Renamed".into();
        let before = r.clone();
        let report = import(OLD, &HostId::Local, &mut r).unwrap();
        assert_eq!((report.added.len(), report.skipped.len()), (0, 2));
        assert_eq!(r, before);
    }

    #[test]
    fn a_bad_file_leaves_the_registry_alone() {
        let mut r = Registry::default();
        let twice = r#"{"projects":[{"id":"a","name":"A","path":"/a","port":1,"category":"X"},{"id":"a","name":"B","path":"/b","port":2,"category":"X"}]}"#;
        assert!(import(twice, &HostId::Local, &mut r).unwrap_err().contains("`a`"));
        assert!(import("{}", &HostId::Local, &mut r).is_err());
        assert_eq!(r, Registry::default());
    }

    #[test]
    fn projects_from_a_distro_get_its_host() {
        let (mut theirs, mut ours) = (Registry::default(), Registry::default());
        import(OLD, &HostId::Local, &mut theirs).unwrap();
        ours.push(Project { name: "Mine".into(), ..theirs.projects[0].clone() });
        let report = ours.add_from_distro("Ubuntu", theirs);
        assert_eq!((report.added.as_slice(), report.skipped.as_slice()), (&["birdlog".to_string()][..], &["tidepool".to_string()][..]));
        assert_eq!(ours.projects[0].name, "Mine");
        assert_eq!(ours.projects[1].host, HostId::Wsl("Ubuntu".into()));
        assert_eq!(ours.categories, ["Product", "Client", "Personal"]);
    }

    #[test]
    fn host_ids_round_trip() {
        for s in ["local", "wsl:Ubuntu-24.04"] {
            assert_eq!(s.parse::<HostId>().unwrap().to_string(), s);
        }
        for s in ["", "wsl", "wsl:", "ssh:box"] {
            assert!(s.parse::<HostId>().is_err(), "{s}");
        }
    }
}
