//! The install scripts of packages. Every install runs with scripts off; what is new then waits here for a person's answer.
//! An undo puts versions back, but not what such a script did to the machine.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::events::{Area, How, note};
use crate::host::Host;
use crate::host::files::{self, Files};
use crate::store::Store;

/// What a person said about the install script of a package, or None while that is still asked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// The commands, as they were when it was asked. With other commands it is asked again.
    pub runs: String,
    /// The version it was last asked about.
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<bool>,
}
pub type Builds = BTreeMap<String, Build>;

/// What becomes of install scripts that nobody gave an answer about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    #[default]
    Ask,
    /// They run where the package manager would run them.
    Manager,
    /// None runs: not what was allowed or approved, and not the project's own.
    Never,
}
impl Rule {
    pub const ALL: [Rule; 3] = [Rule::Ask, Rule::Manager, Rule::Never];
    pub fn id(self) -> &'static str {
        match self { Rule::Ask => "ask", Rule::Manager => "manager", Rule::Never => "never" }
    }
    pub fn name(self) -> &'static str {
        match self { Rule::Ask => "Ask me", Rule::Manager => "Same as my package manager", Rule::Never => "Never run" }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == id)
    }
}

/// An installed package that has install scripts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Built {
    /// Below the project, with forward slashes.
    pub folder: String,
    /// As it is published, which an alias can differ from.
    pub name: String,
    pub version: String,
    pub runs: String,
}
impl Built {
    /// The name it is installed under, which is what npm goes by.
    pub fn alias(&self) -> &str {
        // One of Yarn's layouts keeps every package in a folder called `package`.
        self.folder.rsplit_once("node_modules/").map(|x| x.1).filter(|n| !n.starts_with('.')).unwrap_or(&self.name)
    }
    /// What answers go by. A package writes its own name, so one that is installed under another name could pose as one that was allowed.
    pub fn key(&self) -> String {
        if self.alias() == self.name { self.name.clone() } else { format!("{} ({})", self.alias(), self.name) }
    }
}

/// How the message begins that stops an install for an answer.
pub const ASKS: &str = "Install scripts wait for your answer";

/// All installed packages that have install scripts, also those of a workspace's own packages.
pub(crate) fn installed(host: &dyn Host, path: &str) -> Result<Vec<Built>, String> {
    let mut out: Vec<Built> = files::ask(host, &Files::Builds { path: path.into() })?;
    for dir in files::ask::<Vec<String>>(host, &Files::Members { path: path.into() })? {
        let more: Vec<Built> = files::ask(host, &Files::Builds { path: format!("{path}/{dir}") })?;
        out.extend(more.into_iter().map(|b| Built { folder: format!("{dir}/{}", b.folder), ..b }));
    }
    Ok(out)
}

/// What came out for the packages that are new since `before`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sorted {
    pub run: Vec<Built>,
    pub refused: Vec<Built>,
    pub asks: Vec<Built>,
}
/// `had` are others that were here at some time. `sure` says of which the package manager's own settings name it. A version that was here before ran its script then.
pub(crate) fn sort(now: Vec<Built>, before: &[Built], had: &[Built], own: &Builds, all: &Builds, sure: &dyn Fn(&Built) -> bool) -> Sorted {
    let here: BTreeSet<&Built> = before.iter().collect();
    let ran: BTreeSet<(String, &str, &str)> = before.iter().chain(had).map(|b| (b.key(), b.version.as_str(), b.runs.as_str())).collect();
    let mut out = Sorted::default();
    for b in now.into_iter().filter(|b| !here.contains(b)) {
        let key = b.key();
        let said = [own, all].into_iter().find_map(|l| l.get(&key).filter(|x| x.runs == b.runs).and_then(|x| x.allow));
        match said {
            Some(true) => out.run.push(b),
            Some(false) => out.refused.push(b),
            None if sure(&b) || ran.contains(&(key, &b.version, &b.runs)) => out.run.push(b),
            None => out.asks.push(b),
        }
    }
    out
}

/// What was said about packages: for this project, and for all of them.
pub(crate) fn said(store: &dyn Store, id: &str) -> Result<(Builds, Builds), String> {
    let own = store.load_registry()?.projects.into_iter().find(|p| p.id == id).map(|p| p.builds).unwrap_or_default();
    Ok((own, store.load_settings()?.rules.builds))
}

/// Remembers what is asked, in place of what was asked before.
pub(crate) fn ask(store: &dyn Store, id: &str, asks: &[Built]) -> Result<(), String> {
    let old = said(store, id)?.0;
    if asks.is_empty() && old.values().all(|b| b.allow.is_some()) {
        return Ok(());
    }
    store.change_registry(&mut |r| {
        if let Some(p) = r.projects.iter_mut().find(|p| p.id == id) {
            p.builds.retain(|_, b| b.allow.is_some());
            for b in asks {
                p.builds.insert(b.key(), Build { runs: b.runs.clone(), version: b.version.clone(), allow: None });
            }
        }
        Ok(())
    })
}

pub(crate) fn told(all: &[Built]) -> String {
    let mut lines: Vec<String> = all.iter().map(|b| format!("{} {}: {}", b.key(), b.version, b.runs)).collect();
    lines.sort();
    lines.dedup();
    lines.join("\n")
}
pub(crate) fn names(all: &[Built]) -> String {
    all.iter().map(Built::key).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")
}

/// Allows or refuses the script of a package in a project, or with `everywhere` in all projects. None forgets the answer.
pub fn answer(store: &dyn Store, id: &str, name: &str, allow: Option<bool>, everywhere: bool) -> Result<(), String> {
    let (own, all) = said(store, id)?;
    let known = own.get(name).or(all.get(name)).cloned().ok_or(format!("nothing was asked about an install script of `{name}` in this project"))?;
    let new = allow.map(|a| Build { allow: Some(a), ..known });
    if everywhere {
        store.change_settings(&mut |s| {
            match &new { Some(b) => s.rules.builds.insert(name.into(), b.clone()), None => s.rules.builds.remove(name) };
            Ok(())
        })?;
    }
    store.change_registry(&mut |r| {
        for p in r.projects.iter_mut() {
            // Everywhere, an answer of a project's own would go before the new one.
            let same = p.builds.get(name).is_some_and(|b| new.as_ref().is_none_or(|n| n.runs == b.runs));
            if everywhere && same {
                p.builds.remove(name);
            } else if !everywhere && p.id == id {
                match &new { Some(b) => p.builds.insert(name.into(), b.clone()), None => p.builds.remove(name) };
            }
        }
        Ok(())
    })?;
    let what = match allow { Some(true) => "Allowed", Some(false) => "Refused", None => "Forgot the answer about" };
    note(store, Area::Security, Some(id), How::Done, &format!("{what} the install script of {name}{}", if everywhere { " in all projects" } else { "" }), &new.map(|b| b.runs).unwrap_or_default());
    Ok(())
}

/// The rule for a project: its own, or the one for all.
pub fn rule(p: &crate::registry::Project, all: Rule) -> Rule {
    p.build_rule.unwrap_or(all)
}

/// What still waits for an answer in a project, with its name. `all` is the rule for all projects.
pub fn waiting(p: &crate::registry::Project, all: Rule) -> Vec<(&str, &Build)> {
    if rule(p, all) != Rule::Ask {
        return Vec::new();
    }
    p.builds.iter().filter(|b| b.1.allow.is_none()).map(|(n, b)| (n.as_str(), b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(folder: &str, name: &str, version: &str, runs: &str) -> Built {
        Built { folder: folder.into(), name: name.into(), version: version.into(), runs: runs.into() }
    }
    fn list(all: &[(&str, &str, Option<bool>)]) -> Builds {
        all.iter().map(|(n, r, a)| (n.to_string(), Build { runs: r.to_string(), version: "1".into(), allow: *a })).collect()
    }

    #[test]
    fn only_what_is_new_and_unanswered_is_asked() {
        let old = built("node_modules/a", "a", "1", "x");
        let go = |now: Built, own: &Builds, all: &Builds| {
            let s = sort(vec![old.clone(), now], std::slice::from_ref(&old), &[], own, all, &|b| b.name == "sure");
            (s.run.len(), s.refused.len(), s.asks.len())
        };
        let none = Builds::new();
        assert_eq!(go(old.clone(), &none, &none), (0, 0, 0), "it is still there");
        assert_eq!(go(built("node_modules/b/node_modules/a", "a", "1", "x"), &none, &none), (1, 0, 0), "the same version, elsewhere");
        assert_eq!(go(built("node_modules/a", "a", "2", "x"), &none, &none), (0, 0, 1), "a new version");
        assert_eq!(go(built("node_modules/sure", "sure", "2", "x"), &none, &none), (1, 0, 0));
        let new = || built("node_modules/a", "a", "2", "x");
        assert_eq!(go(new(), &list(&[("a", "x", Some(true))]), &none), (1, 0, 0));
        assert_eq!(go(new(), &list(&[("a", "y", Some(true))]), &none), (0, 0, 1), "it runs something else now");
        assert_eq!(go(new(), &none, &list(&[("a", "x", Some(false))])), (0, 1, 0));
        assert_eq!(go(new(), &list(&[("a", "x", Some(true))]), &list(&[("a", "x", Some(false))])), (1, 0, 0), "the project's own answer goes first");
        assert_eq!(go(new(), &list(&[("a", "x", None)]), &list(&[("a", "x", Some(true))])), (1, 0, 0));
        // Another package under a name that is allowed.
        assert_eq!(go(built("node_modules/a", "evil", "1", "x"), &list(&[("a", "x", Some(true))]), &none), (0, 0, 1));
        assert_eq!(go(built("node_modules/evil", "a", "1", "x"), &list(&[("a", "x", Some(true))]), &none), (0, 0, 1), "it only calls itself that");
        assert_eq!(built("node_modules/evil", "a", "1", "x").key(), "evil (a)");
        assert_eq!(built("node_modules/.store/a-npm-1/package", "a", "1", "x").key(), "a");
        assert_eq!(built("node_modules/@x/a", "evil", "1", "x").alias(), "@x/a");
    }
}
