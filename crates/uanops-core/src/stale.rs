//! Installed packages that are not the ones the lockfile names, as after a pull without an install.
//! Audits read the lockfile, so they do not see these.
use crate::host::Host;
use crate::managers;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// In node_modules while UanOps installs. Left behind, it says that the install was stopped halfway.
pub(crate) const MARK: &str = ".uanops-installing";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stale {
    pub package: String,
    /// None when the lockfile no longer has it.
    pub locked: Option<String>,
    /// None when it is missing.
    pub installed: Option<String>,
}

/// Whether the project asks for packages and none is installed, as after a fresh clone. Also looks in the folders above, as
/// Node.js does. What cannot be read is no reason to say so.
pub fn bare(host: &dyn Host, path: &str) -> bool {
    let Some(pkg) = host.read_file(&format!("{path}/package.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return false };
    if !["dependencies", "devDependencies"].iter().any(|k| pkg[k].as_object().is_some_and(|o| !o.is_empty())) {
        return false;
    }
    let mut at = path.trim_end_matches(['/', '\\']);
    loop {
        // Yarn can keep them in one file instead.
        if host.is_dir(&format!("{at}/node_modules")).unwrap_or(true) || host.read_file(&format!("{at}/.pnp.cjs")).is_ok() {
            return false;
        }
        match at.rfind(['/', '\\']) {
            Some(n) if n > 0 => at = &at[..n],
            _ => return true,
        }
    }
}

/// Compares the lockfile with the record the package manager keeps of what it installed.
pub fn stale(host: &dyn Host, path: &str, manager: &str) -> Result<Vec<Stale>, String> {
    if ["yarn", "bun"].contains(&manager) {
        return managers::stale(host, path, manager, &lockfile(host, path, manager)?);
    }
    let (lock, record) = if manager == "pnpm" { ("pnpm-lock.yaml", "node_modules/.pnpm/lock.yaml") } else { ("package-lock.json", "node_modules/.package-lock.json") };
    let lock = host.read_file(&format!("{path}/{lock}"))?;
    let half = host.read_file(&format!("{path}/node_modules/{MARK}")).is_ok();
    let record = match host.read_file(&format!("{path}/{record}")) {
        _ if half => String::new(),
        Ok(r) => r,
        Err(_) if !host.is_dir(&format!("{path}/node_modules"))? => String::new(),
        Err(_) => return Err(format!("cannot tell whether the installed packages match the lockfile: {manager} left no record")),
    };
    if manager == "pnpm" { pnpm(&lock, &record) } else { npm(&lock, &record) }
}

/// Name and version of everything the lockfile names, under the name it is published with.
pub fn locked(host: &dyn Host, path: &str, manager: &str) -> Result<Vec<(String, String)>, String> {
    locked_in(&lockfile(host, path, manager)?, manager)
}
pub(crate) fn lockfile(host: &dyn Host, path: &str, manager: &str) -> Result<String, String> {
    match manager {
        "yarn" | "bun" => managers::lockfile(host, path, manager),
        _ => host.read_file(&format!("{path}/{}", if manager == "pnpm" { "pnpm-lock.yaml" } else { "package-lock.json" })),
    }
}
pub(crate) fn locked_in(lock: &str, manager: &str) -> Result<Vec<(String, String)>, String> {
    let mut all: Vec<(String, String)> = if manager == "pnpm" {
        listed(lock).into_keys().filter_map(|k| k.rsplit_once('@').map(|(n, v)| (n.into(), v.into()))).collect()
    } else if ["yarn", "bun"].contains(&manager) {
        managers::entries(lock)?.into_iter().map(|e| (e.name, e.version)).collect()
    } else {
        let lock: Value = serde_json::from_str(lock).map_err(|e| format!("package-lock.json: {e}"))?;
        // Without node_modules it is the project itself, or one of its workspaces.
        lock["packages"].as_object().ok_or("package-lock.json is in an old format")?.iter().filter(|(k, v)| k.contains("node_modules/") && v["link"] != true)
            .filter_map(|(k, v)| Some((v["name"].as_str().or(k.rsplit_once("node_modules/").map(|x| x.1))?.to_string(), v["version"].as_str()?.to_string()))).collect()
    };
    all.sort();
    all.dedup();
    Ok(all)
}

/// For each package of a pnpm project, by its folder: the version of everything it asks for itself.
pub(crate) fn importers(lock: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    // Under `importers` and the folder, or at the top in older files.
    let base = if lock.lines().any(|l| l == "importers:") { 4 } else { 0 };
    let (mut importers, mut group, mut dir, mut name) = (base == 0, false, String::new(), String::new());
    for line in lock.lines().filter(|l| !l.trim().is_empty()) {
        let (depth, word) = (line.len() - line.trim_start().len(), line.trim());
        if base == 4 && depth == 0 {
            importers = word == "importers:";
        } else if base == 4 && depth == 2 {
            let d = word.trim_end_matches(':').trim_matches('\'');
            dir = if d == "." { String::new() } else { d.into() };
        }
        if depth <= base {
            group = importers && depth == base && ["dependencies:", "devDependencies:", "optionalDependencies:"].contains(&word);
        } else if group && depth == base + 2 {
            name = word.trim_end_matches(':').trim_matches('\'').to_string();
        } else if group && depth == base + 4
            && let Some(v) = word.strip_prefix("version: ")
        {
            let v = v.trim_matches('\'').split('(').next().unwrap_or(v);
            // An alias names the real package first.
            let v = v.rsplit_once('@').map_or(v, |x| x.1);
            if v.starts_with(|c: char| c.is_ascii_digit()) {
                out.entry(dir.clone()).or_default().insert(std::mem::take(&mut name), v.to_string());
            }
        }
    }
    out
}

fn npm(lock: &str, record: &str) -> Result<Vec<Stale>, String> {
    let read = |t: &str| -> Result<Value, String> { if t.is_empty() { Ok(Value::Null) } else { serde_json::from_str(t).map_err(|e| format!("package-lock.json: {e}")) } };
    let (lock, record) = (read(lock)?, read(record)?);
    let locked = lock["packages"].as_object().ok_or("package-lock.json is in an old format")?;
    let none = serde_json::Map::new();
    let there = record["packages"].as_object().unwrap_or(&none);
    let real = |k: &str, v: &Value| k.contains("node_modules/") && v["link"] != true;
    let name = |k: &str| k.rsplit_once("node_modules/").map_or(k, |x| x.1).to_string();
    let version = |v: &Value| v["version"].as_str().map(String::from);
    let mut out = Vec::new();
    for (k, v) in locked.iter().filter(|(k, v)| real(k, v)) {
        match there.get(k) {
            Some(t) if t["version"] == v["version"] => {}
            // npm leaves these out when they do not fit the machine or nothing needs them.
            None if ["optional", "devOptional", "peer"].iter().any(|f| v[*f] == true) => {}
            t => out.push(Stale { package: name(k), locked: version(v), installed: t.and_then(version) }),
        }
    }
    out.extend(there.iter().filter(|(k, v)| real(k, v) && !locked.contains_key(*k)).map(|(k, v)| Stale { package: name(k), locked: None, installed: version(v) }));
    out.sort_by(|a, b| a.package.cmp(&b.package));
    Ok(out)
}

/// `name@version` of every package, and whether it has to be installed on every machine.
fn listed(yaml: &str) -> BTreeMap<String, bool> {
    let (mut section, mut key) = ("", String::new());
    let (mut all, mut picky, mut needed) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let snapshots = yaml.lines().any(|l| l == "snapshots:");
    // Whether a package is optional is said where its dependencies are.
    let says = if snapshots { "snapshots" } else { "packages" };
    let mut optional = true;
    for line in yaml.lines().chain(["end:"]) {
        let depth = line.len() - line.trim_start().len();
        if line.trim().is_empty() {
            continue;
        }
        if depth <= 2 {
            if section == says && !optional {
                needed.insert(std::mem::take(&mut key));
            }
            optional = true;
        }
        if depth == 0 {
            section = line.trim_end().trim_end_matches(':');
        } else if depth == 2 && ["packages", "snapshots"].contains(&section) {
            let k = line.trim().trim_end_matches("{}").trim_end().trim_end_matches(':').trim_matches('\'').trim_start_matches('/');
            key = k.split('(').next().unwrap_or(k).to_string();
            optional = false;
            if section == "packages" {
                all.insert(key.clone());
            }
        } else if depth == 4 {
            let word = line.trim();
            optional |= word == "optional: true";
            if section == "packages" && ["os:", "cpu:", "libc:"].iter().any(|w| word.starts_with(w)) {
                picky.insert(key.clone());
            }
        }
    }
    all.into_iter().map(|k| { let must = needed.contains(&k) && !picky.contains(&k); (k, must) }).collect()
}

fn pnpm(lock: &str, record: &str) -> Result<Vec<Stale>, String> {
    if lock.lines().any(|l| l.starts_with("lockfileVersion: 5")) {
        return Err("pnpm-lock.yaml is in an old format".into());
    }
    Ok(pair(&listed(lock), &listed(record).into_keys().collect()))
}

/// What differs between `name@version` of what is locked, with whether every machine needs it, and of what is there.
pub(crate) fn pair(locked: &BTreeMap<String, bool>, there: &BTreeSet<String>) -> Vec<Stale> {
    let split = |k: &str| k.rsplit_once('@').map_or((k.to_string(), String::new()), |(n, v)| (n.to_string(), v.to_string()));
    let mut extra: Vec<(String, String)> = there.iter().filter(|k| !locked.contains_key(*k)).map(|k| split(k)).collect();
    let mut out = Vec::new();
    for (k, must) in locked.iter().filter(|(k, _)| !there.contains(*k)) {
        let (package, version) = split(k);
        let old = extra.iter().position(|e| e.0 == package).map(|i| extra.remove(i).1);
        if *must || old.is_some() {
            out.push(Stale { package, locked: Some(version), installed: old });
        }
    }
    out.extend(extra.into_iter().map(|(package, v)| Stale { package, locked: None, installed: Some(v) }));
    out.sort_by(|a, b| a.package.cmp(&b.package));
    out
}

/// "85 other versions, 2 missing".
pub fn summary(all: &[Stale]) -> String {
    let n = |f: &dyn Fn(&Stale) -> bool| all.iter().filter(|s| f(s)).count();
    let other = n(&|s| s.locked.is_some() && s.installed.is_some());
    [(other, if other == 1 { "other version" } else { "other versions" }), (n(&|s| s.installed.is_none()), "missing"), (n(&|s| s.locked.is_none()), "left over")]
        .iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n} {w}")).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(all: Vec<Stale>) -> Vec<String> {
        all.into_iter().map(|s| format!("{} {} {}", s.package, s.locked.unwrap_or("-".into()), s.installed.unwrap_or("-".into()))).collect()
    }

    #[test]
    fn npm_packages_that_differ() {
        let lock = r#"{"packages":{"":{"version":"1.0.0"},"apps/web":{"version":"2.0.0"},"node_modules/web":{"link":true},"node_modules/same":{"version":"1.0.0"},"node_modules/old":{"version":"2.0.0"},
            "node_modules/same/node_modules/@x/deep":{"version":"3.0.0"},"node_modules/mac":{"version":"1.0.0","optional":true},"node_modules/peer":{"version":"1.0.0","peer":true}}}"#;
        let record = r#"{"packages":{"node_modules/same":{"version":"1.0.0"},"node_modules/old":{"version":"1.9.0"},"node_modules/gone":{"version":"0.1.0"}}}"#;
        let found = npm(lock, record).unwrap();
        assert_eq!(summary(&found), "1 other version, 1 missing, 1 left over");
        assert_eq!(told(found), ["@x/deep 3.0.0 -", "gone - 0.1.0", "old 2.0.0 1.9.0"]);
        assert_eq!(told(npm(lock, "").unwrap()), ["@x/deep 3.0.0 -", "old 2.0.0 -", "same 1.0.0 -"], "nothing is installed");
        assert!(npm(r#"{"lockfileVersion":1,"dependencies":{}}"#, "").is_err());
    }

    #[test]
    fn pnpm_packages_that_differ() {
        let lock = "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies: {}\n\npackages:\n\n  '@x/a@2.0.0':\n    resolution: {integrity: x}\n\n  same@1.0.0:\n    resolution: {integrity: x}\n\n  mac@1.0.0:\n    resolution: {integrity: x}\n    os: [darwin]\n\n  wasm@1.0.0:\n    resolution: {integrity: x}\n\n  new@1.0.0:\n    resolution: {integrity: x}\n\nsnapshots:\n\n  '@x/a@2.0.0(same@1.0.0)':\n    dependencies:\n      same: 1.0.0\n\n  same@1.0.0: {}\n\n  mac@1.0.0:\n    optional: true\n\n  wasm@1.0.0:\n    dependencies:\n      same: 1.0.0\n    optional: true\n\n  new@1.0.0: {}\n";
        let record = "lockfileVersion: '9.0'\n\npackages:\n\n  '@x/a@1.0.0':\n    resolution: {integrity: x}\n\n  same@1.0.0:\n    resolution: {integrity: x}\n\nsnapshots:\n\n  '@x/a@1.0.0': {}\n\n  same@1.0.0: {}\n";
        assert_eq!(told(pnpm(lock, record).unwrap()), ["@x/a 2.0.0 1.0.0", "new 1.0.0 -"]);
        assert_eq!(pnpm(lock, lock).unwrap(), []);
        // The format before: the key starts with a slash, and everything is said in `packages`.
        let six = "lockfileVersion: '6.0'\n\npackages:\n\n  /b@1.0.0(same@1.0.0):\n    resolution: {integrity: x}\n    dev: false\n\n  /wasm@1.0.0:\n    resolution: {integrity: x}\n    optional: true\n";
        assert_eq!(told(pnpm(six, "").unwrap()), ["b 1.0.0 -"]);
    }

    #[test]
    fn what_a_lockfile_names() {
        let npm = r#"{"packages":{"":{"name":"safe-chain-test","version":"1.0.0"},"apps/web":{"name":"web","version":"2.0.0"},"node_modules/web":{"link":true},
            "node_modules/a":{"version":"2.0.0"},"node_modules/b/node_modules/a":{"version":"1.0.0"},"node_modules/alias":{"name":"real","version":"3.0.0"}}}"#;
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(locked_in(npm, "npm").unwrap(), [pair("a", "1.0.0"), pair("a", "2.0.0"), pair("real", "3.0.0")], "not the project itself: its name may be that of some malware");
        let pnpm = "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies:\n      '@x/a':\n        specifier: ^2.0.0\n        version: 2.0.1(b@1.0.0)\n      alias:\n        specifier: npm:real@3\n        version: '@y/real@3.1.0'\n      near:\n        specifier: workspace:*\n        version: link:../near\n    devDependencies:\n      b:\n        specifier: 1.0.0\n        version: 1.0.0\n\n  apps/web:\n    dependencies:\n      b:\n        specifier: 0.9.0\n        version: 0.9.0\n\npackages:\n\n  b@1.0.0:\n    resolution: {integrity: x}\n";
        assert_eq!(importers(pnpm)[""].clone().into_iter().collect::<Vec<_>>(), [pair("@x/a", "2.0.1"), pair("alias", "3.1.0"), pair("b", "1.0.0")]);
        assert_eq!(importers(pnpm)["apps/web"]["b"], "0.9.0");
        let six = "lockfileVersion: '6.0'\n\ndependencies:\n  b:\n    specifier: ^1.0.0\n    version: 1.0.4(c@2.0.0)\n\npackages:\n\n  /b@1.0.4:\n    dev: false\n";
        assert_eq!(importers(six)[""].clone().into_iter().collect::<Vec<_>>(), [pair("b", "1.0.4")]);
    }

    #[test]
    fn a_fresh_clone_has_no_packages() {
        let tmp = crate::store::TempDir::new();
        let host = crate::host::LocalHost::at(&tmp.0);
        let app = tmp.0.join("work/app");
        std::fs::create_dir_all(&app).unwrap();
        let is = || bare(&host, app.to_str().unwrap());
        assert!(!is(), "no package.json, nothing to say");
        std::fs::write(app.join("package.json"), r#"{"scripts":{"dev":"node x.js"},"dependencies":{}}"#).unwrap();
        assert!(!is(), "it asks for nothing");
        std::fs::write(app.join("package.json"), r#"{"devDependencies":{"gull":"1.0.0"}}"#).unwrap();
        assert!(is());
        std::fs::write(app.join(".pnp.cjs"), "").unwrap();
        assert!(!is(), "Yarn keeps them elsewhere");
        std::fs::remove_file(app.join(".pnp.cjs")).unwrap();
        std::fs::create_dir(tmp.0.join("work/node_modules")).unwrap();
        assert!(!is(), "a workspace has them in the folder above");
    }
}
