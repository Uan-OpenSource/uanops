//! Which overrides are still needed: each is left out on a copy, and what the package manager would then take is looked up.
//! Nothing is installed, and nothing in the project changes.
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Output, Run};
use crate::packages::{self, Severity};
use crate::registry::Project;
use crate::{online, refused, stale, status, workspaces};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// A version that would come back, and what is known about it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Back {
    pub package: String,
    pub version: String,
    pub severity: Severity,
    pub title: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Without it these come back.
    Needed(Vec<Back>),
    /// No known vulnerability comes back. The versions that would change, from and to: it can be there for another reason.
    Spare(Vec<(String, String, String)>),
    CannotTell(String),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub key: String,
    pub to: String,
    pub verdict: Verdict,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub at_ms: u64,
    /// Of the files it went by, to know when it is out of date.
    pub fingerprint: String,
    pub answers: Vec<Answer>,
    /// All spare ones left out at once. They can depend on each other, so this is the one that counts for removing them all.
    pub together: Option<Verdict>,
    /// Vulnerable versions that are there now with every override in place, and gone in a new lockfile.
    #[serde(default)]
    pub outdated: Vec<Back>,
}
impl Checked {
    pub fn spare(&self) -> impl Iterator<Item = &Answer> {
        self.answers.iter().filter(|a| matches!(a.verdict, Verdict::Spare(_)))
    }
}

pub(crate) type Versions = BTreeMap<String, BTreeSet<String>>;

/// Everything of a project that decides which versions are taken.
pub(crate) struct Copy {
    manager: &'static str,
    lock: String,
    pkg: Value,
    yaml: Option<String>,
    rest: Vec<(String, String)>,
}
impl Copy {
    pub(crate) fn of(host: &dyn Host, p: &Project, manager: &'static str) -> Result<Copy, String> {
        let read = |f: &str| host.read_file(&format!("{}/{f}", p.path));
        let pkg: Value = serde_json::from_str(&read("package.json")?).map_err(|e| format!("package.json: {e}"))?;
        let mut rest: Vec<(String, String)> = [".npmrc", ".pnpmfile.cjs"].iter().filter_map(|f| Some((f.to_string(), read(f).ok()?))).collect();
        for m in workspaces::of(host, &p.path)?.iter().filter(|m| !m.dir.is_empty()) {
            let f = format!("{}/package.json", m.dir);
            rest.push((f.clone(), read(&f)?));
        }
        let yaml = read("pnpm-workspace.yaml").ok().filter(|_| manager == "pnpm");
        // Without its patches pnpm refuses to begin.
        for f in pkg["pnpm"]["patchedDependencies"].as_object().into_iter().flatten().filter_map(|(_, v)| v.as_str()) {
            rest.push((f.into(), read(f)?));
        }
        Ok(Copy { manager, lock: stale::lockfile(host, &p.path, manager)?, pkg, yaml, rest })
    }
    fn section<'a>(pkg: &'a mut Value, manager: &str) -> Option<&'a mut serde_json::Map<String, Value>> {
        if manager == "pnpm" { pkg.pointer_mut("/pnpm/overrides")?.as_object_mut() } else { pkg.get_mut("overrides")?.as_object_mut() }
    }
    /// Each with what it forces. One that holds below another package only is one too, with all that is in it.
    fn overrides(&self) -> Vec<(String, String)> {
        let mut pkg = self.pkg.clone();
        let mut out: Vec<(String, String)> = Self::section(&mut pkg, self.manager).into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), String::from))).collect();
        out.extend(self.yaml.as_deref().map(packages::yaml_overrides).unwrap_or_default());
        out
    }
    fn without(&self, keys: &[&str]) -> (Value, Option<String>) {
        let mut pkg = self.pkg.clone();
        if let Some(s) = Self::section(&mut pkg, self.manager) {
            s.retain(|k, _| !keys.contains(&k.as_str()));
            let none = s.is_empty();
            match &mut pkg {
                Value::Object(top) if none && self.manager == "npm" => drop(top.shift_remove("overrides")),
                _ if none => if let Some(o) = pkg.pointer_mut("/pnpm").and_then(Value::as_object_mut) { o.shift_remove("overrides"); },
                _ => {}
            }
        }
        let mut within = false;
        let yaml = self.yaml.as_ref().map(|y| y.lines().filter(|l| {
            if !l.starts_with([' ', '\t', '#']) && !l.trim().is_empty() {
                within = l.trim_end() == "overrides:";
            }
            !(within && l.trim().rsplit_once(": ").is_some_and(|(k, _)| keys.contains(&k.trim().trim_matches(['"', '\'']))))
        }).map(|l| format!("{l}\n")).collect::<String>());
        // A heading with nothing below it is not a list for pnpm.
        let yaml = yaml.map(|y| if packages::yaml_overrides(&y).is_empty() { y.lines().filter(|l| l.trim_end() != "overrides:").map(|l| format!("{l}\n")).collect() } else { y });
        (pkg, yaml)
    }
    /// Puts it all in a folder, without these overrides, and with the lockfile when that is to be kept.
    pub(crate) fn lay(&self, host: &dyn Host, folder: &str, keys: &[&str], keep: bool) -> Result<(), String> {
        let put = |f: &str, t: &str| files::write(host, format!("{folder}/{f}"), t);
        if keys.is_empty() {
            put("package.json", &self.pkg.to_string())?;
            if let Some(y) = &self.yaml { put("pnpm-workspace.yaml", y)? }
        } else {
            let (pkg, yaml) = self.without(keys);
            put("package.json", &pkg.to_string())?;
            if let Some(y) = yaml { put("pnpm-workspace.yaml", &y)? }
        }
        self.rest.iter().try_for_each(|(f, t)| put(f, t))?;
        if keep { put(if self.manager == "pnpm" { "pnpm-lock.yaml" } else { "package-lock.json" }, &self.lock)? }
        Ok(())
    }
    /// The versions that are taken without these overrides, keeping what the lockfile has where it still fits, or anew.
    fn resolve(&self, host: &dyn Host, p: &Project, keys: &[&str], keep: bool, cancel: &Cancel) -> Result<Versions, String> {
        let folder: String = files::ask(host, &Files::Temp)?;
        let r = (|| {
            self.lay(host, &folder, keys, keep)?;
            let out = settle(host, p, self.manager, &folder, command(self.manager).iter().map(|a| a.to_string()).collect(), cancel)?;
            failed(host, p, self.manager, &out).map_or(Ok(()), Err)?;
            Ok(versions(stale::locked(host, &folder, self.manager)?))
        })();
        let _ = files::remove(host, &folder);
        r
    }
}
/// Works out the lockfile, and nothing else.
pub(crate) fn command(manager: &str) -> &'static [&'static str] {
    if manager == "pnpm" { &["pnpm", "install", "--lockfile-only", "--no-frozen-lockfile", "--ignore-scripts"] } else { &["npm", "install", "--package-lock-only", "--ignore-scripts", "--no-audit", "--no-fund"] }
}
pub(crate) fn versions(all: Vec<(String, String)>) -> Versions {
    let mut out = Versions::new();
    for (n, v) in all {
        out.entry(n).or_default().insert(v);
    }
    out
}
/// Runs it in a copy. Err when it was stopped; whether it worked is for [`failed`].
pub(crate) fn settle(host: &dyn Host, p: &Project, manager: &str, folder: &str, argv: Vec<String>, cancel: &Cancel) -> Result<Output, String> {
    let mut run = Run::new(argv).cwd(folder).timeout(Duration::from_secs(180));
    run.env = p.env.clone();
    let out = host.run(&run.env("NODE_ENV", "development").env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0").env("CI", "true"), cancel)?;
    match out.end {
        End::Cancelled => Err("cancelled".into()),
        End::TimedOut => Err(format!("{manager} gave no answer in 180 s")),
        End::Exited => Ok(out),
    }
}
pub(crate) fn failed(host: &dyn Host, p: &Project, manager: &str, out: &Output) -> Option<String> {
    let said = format!("{}\n{}", out.stdout, out.stderr);
    if out.ok() && !said.contains("ERR_PNPM_") {
        return None;
    }
    let bad: Vec<&str> = said.lines().map(str::trim).filter(|l| l.contains("ERR") || l.starts_with("npm error")).take(4).collect();
    Some(refused::explain(host, p, if bad.is_empty() { format!("{manager} could not work out the versions") } else { bad.join("\n") }))
}

/// Takes these overrides out of the project's own files. Err when one of them is not there any more.
pub(crate) fn remove(host: &dyn Host, p: &Project, manager: &'static str, keys: &[String]) -> Result<(), String> {
    let copy = Copy::of(host, p, manager)?;
    let there = copy.overrides();
    if let Some(k) = keys.iter().find(|k| !there.iter().any(|(t, _)| t == *k)) {
        return Err(format!("the override of {k} is not there any more"));
    }
    let (pkg, yaml) = copy.without(&keys.iter().map(String::as_str).collect::<Vec<_>>());
    if pkg != copy.pkg {
        let file = format!("{}/package.json", p.path);
        let text = host.read_file(&file)?;
        files::write(host, file, crate::lint::pretty(&text, &pkg)?)?;
    }
    if let Some(y) = yaml.filter(|y| Some(y) != copy.yaml.as_ref()) {
        files::write(host, format!("{}/pnpm-workspace.yaml", p.path), y)?;
    }
    Ok(())
}

/// What is in `now` and not in `was`.
pub(crate) fn added(was: &Versions, now: &Versions) -> Versions {
    now.iter().filter_map(|(n, v)| {
        let more: BTreeSet<String> = v.iter().filter(|x| was.get(n).is_none_or(|w| !w.contains(*x))).cloned().collect();
        (!more.is_empty()).then(|| (n.clone(), more))
    }).collect()
}
pub(crate) fn moved(was: &Versions, now: &Versions) -> Vec<(String, String, String)> {
    let list = |v: Option<&BTreeSet<String>>| v.map(|v| v.iter().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
    was.keys().chain(now.keys()).collect::<BTreeSet<_>>().into_iter().filter(|n| was.get(*n) != now.get(*n)).map(|n| (n.clone(), list(was.get(n)), list(now.get(n)))).collect()
}
/// What is known about these versions.
pub(crate) fn known(host: &dyn Host, p: &Project, versions: &Versions, cancel: &Cancel) -> Result<Vec<Back>, String> {
    let mut out: Vec<Back> = online::known(host, &p.env, versions, cancel)?.into_iter().map(|k| Back { package: k.package, version: k.version, severity: k.severity, title: k.title }).collect();
    out.dedup();
    Ok(out)
}

/// Tries every override. `tell` hears how many of how many are done.
pub fn check(host: &dyn Host, p: &Project, cancel: &Cancel, tell: &(dyn Fn(usize, usize) + Sync)) -> Result<Checked, String> {
    let (fingerprint, manager) = packages::look(host, &p.path)?;
    let manager = manager.ok_or("it has no lockfile yet")?;
    if !["npm", "pnpm"].contains(&manager) {
        return Err(format!("this works with npm and pnpm, not yet with {manager}"));
    }
    let copy = Copy::of(host, p, manager)?;
    let mut all = copy.overrides();
    // One that is in both files is left out of both.
    let mut seen = BTreeSet::new();
    all.retain(|x| seen.insert(x.0.clone()));
    if all.is_empty() {
        return Err("it has no overrides".into());
    }
    refused::before(host, p, stale::locked(host, &p.path, manager)?.into_iter().map(|x| x.0))?;
    let total = all.len() + 2;
    tell(0, total);
    // The same two ways with every override in place: only what is different without one is because of it.
    let mut was = status::parallel(&[true, false], 2, |keep| copy.resolve(host, p, &[], *keep, cancel)).into_iter();
    let (kept, fresh) = (was.next().unwrap()?, was.next().unwrap()?);
    tell(1, total);
    let judge = |keys: &[&str]| -> Result<Verdict, String> {
        let (a, b) = (copy.resolve(host, p, keys, true, cancel)?, copy.resolve(host, p, keys, false, cancel)?);
        let mut more = added(&kept, &a);
        for (n, v) in added(&fresh, &b) {
            more.entry(n).or_default().extend(v);
        }
        let back = if more.is_empty() { Vec::new() } else { known(host, p, &more, cancel)? };
        Ok(if back.is_empty() { Verdict::Spare(moved(&fresh, &b)) } else { Verdict::Needed(back) })
    };
    let done = std::sync::atomic::AtomicUsize::new(1);
    let answers: Vec<Answer> = status::parallel(&all, 3, |(key, to)| {
        let verdict = judge(&[key]).unwrap_or_else(Verdict::CannotTell);
        tell(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, total);
        Answer { key: key.clone(), to: to.clone(), verdict }
    });
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let mut out = Checked { at_ms: packages::now_ms(), fingerprint, answers, together: None, outdated: Vec::new() };
    let spare: Vec<&str> = out.spare().map(|a| a.key.as_str()).collect();
    if spare.len() > 1 {
        let together = judge(&spare).unwrap_or_else(Verdict::CannotTell);
        out.together = Some(together);
    }
    // Only a hint: when it cannot be looked up, nothing is said about it.
    let gone = added(&fresh, &kept);
    if !gone.is_empty() && known(host, p, &added(&kept, &fresh), cancel).is_ok_and(|b| b.is_empty()) {
        out.outdated = known(host, p, &gone, cancel).unwrap_or_default();
    }
    tell(total, total);
    if packages::look(host, &p.path)?.0 != out.fingerprint {
        return Err("package.json or the lockfile changed meanwhile, so the answers are not about what is there now".into());
    }
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;
    use crate::store::TempDir;
    use serde_json::json;

    /// Takes the newest version that is allowed: what the override says, or else 1.0.0 for "old" and 3.0.0 for the others.
    const NPM: &str = r#"#!/bin/sh
echo "$PWD" >> "$LOG"
one() { v=$(sed -n "s/.*\"overrides\":{[^}]*\"$1\":\"\([0-9.]*\)\".*/\1/p" package.json); echo "\"node_modules/$1\":{\"version\":\"${v:-$2}\"}"; }
echo "{\"packages\":{$(one old 1.0.0),$(one fine 3.0.0),$(one odd 2.0.0)}}" > package-lock.json
"#;
    const CURL: &str = "#!/bin/sh\nfor a; do case \"$a\" in '{'*) echo \"$a\" >> \"$LOG.asked\";; esac; done\necho '{\"old\":[{\"title\":\"Bad\",\"severity\":\"high\",\"vulnerable_versions\":\"<2.0.0\"}]}'\n";

    #[test]
    fn tells_which_overrides_keep_something_out() {
        let tmp = TempDir::new();
        let (app, bin, log) = (tmp.0.join("app"), tmp.0.join("bin"), tmp.0.join("log"));
        for d in [&app, &bin] { std::fs::create_dir_all(d).unwrap(); }
        for (f, t) in [("npm", NPM), ("curl", CURL)] {
            std::fs::write(bin.join(f), t).unwrap();
            assert!(std::process::Command::new("chmod").arg("+x").arg(bin.join(f)).status().unwrap().success());
        }
        let pkg = json!({ "name": "app", "overrides": { "old": "2.0.0", "fine": "3.0.0", "odd": "2.5.0" } }).to_string();
        std::fs::write(app.join("package.json"), &pkg).unwrap();
        let lock = r#"{"packages":{"node_modules/old":{"version":"2.0.0"},"node_modules/fine":{"version":"3.0.0"},"node_modules/odd":{"version":"2.5.0"}}}"#;
        std::fs::write(app.join("package-lock.json"), lock).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": app, "port": 1, "category": "X", "env": { "PATH": path, "LOG": log } })).unwrap();
        let host = LocalHost::at(&tmp.0);
        let c = check(&host, &p, &Cancel::default(), &|_, _| {}).unwrap();
        let of = |k: &str| c.answers.iter().find(|a| a.key == k).unwrap().verdict.clone();
        assert_eq!(of("old"), Verdict::Needed(vec![Back { package: "old".into(), version: "1.0.0".into(), severity: Severity::High, title: "Bad".into() }]));
        assert_eq!(of("fine"), Verdict::Spare(vec![]));
        assert_eq!(of("odd"), Verdict::Spare(vec![("odd".into(), "2.5.0".into(), "2.0.0".into())]), "no vulnerability, but another version");
        assert_eq!(c.together, Some(Verdict::Spare(vec![("odd".into(), "2.5.0".into(), "2.0.0".into())])));
        assert_eq!((std::fs::read_to_string(app.join("package.json")).unwrap(), std::fs::read_to_string(app.join("package-lock.json")).unwrap()), (pkg, lock.to_string()));
        let ran = std::fs::read_to_string(&log).unwrap();
        assert!(ran.lines().count() == 2 + 3 * 2 + 2 && ran.lines().all(|l| l != app.to_str().unwrap() && !std::path::Path::new(l).exists()), "on copies, which are gone: {ran}");
        assert!(!std::fs::read_to_string(tmp.0.join("log.asked")).unwrap().contains("fine"), "only what is new is asked about");

        // Something that fails is no all-clear.
        std::fs::write(bin.join("curl"), "#!/bin/sh\nexit 7\n").unwrap();
        let c = check(&host, &p, &Cancel::default(), &|_, _| {}).unwrap();
        assert!(matches!(&c.answers.iter().find(|a| a.key == "old").unwrap().verdict, Verdict::CannotTell(e) if e.contains("npm advisories")), "{c:?}");
        std::fs::write(bin.join("npm"), "#!/bin/sh\necho 'npm error code E500'; exit 1\n").unwrap();
        assert!(check(&host, &p, &Cancel::default(), &|_, _| {}).unwrap_err().contains("E500"));
    }

    #[test]
    fn leaves_out_only_what_it_is_told_to() {
        let yaml = "packages:\n  - 'x'\noverrides:\n  'a@<2': ^2.0.0\n  b: 1.0.0\ncatalog:\n  b: 1.0.0\n";
        let c = Copy { manager: "pnpm", lock: String::new(), pkg: json!({ "dependencies": { "b": "1" }, "pnpm": { "overrides": { "b": "1.0.0", "c>b": "2.0.0" } } }), yaml: Some(yaml.into()), rest: vec![] };
        assert_eq!(c.overrides().iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["b", "c>b", "a@<2", "b"]);
        let (pkg, y) = c.without(&["b"]);
        assert_eq!(pkg, json!({ "dependencies": { "b": "1" }, "pnpm": { "overrides": { "c>b": "2.0.0" } } }));
        assert_eq!(y.unwrap(), "packages:\n  - 'x'\noverrides:\n  'a@<2': ^2.0.0\ncatalog:\n  b: 1.0.0\n");
        let (pkg, y) = c.without(&["b", "c>b", "a@<2"]);
        assert_eq!((pkg, y.unwrap()), (json!({ "dependencies": { "b": "1" }, "pnpm": {} }), "packages:\n  - 'x'\ncatalog:\n  b: 1.0.0\n".to_string()));
    }
}
