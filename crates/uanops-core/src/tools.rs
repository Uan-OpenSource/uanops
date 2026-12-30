//! Security tools beyond the package manager's own audit. A tool only reports: UanOps merges, stores and shows.
//! A tool that did not run is always told apart from one that found nothing.
use crate::alarms::{self, Evidence};
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Run};
use crate::leaks::{self, GITLEAKS};
use crate::packages::{Advisory, Finding, Fix, Severity, Size, size};
use crate::registry::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

pub struct About {
    pub id: &'static str,
    pub name: &'static str,
    /// What it looks at, in a few words.
    pub does: &'static str,
    /// What it sends where.
    pub network: &'static str,
    /// The npm package and the version UanOps was tested with, which is the one it installs.
    pub package: &'static str,
    pub version: &'static str,
    /// Its package-lock.json, with a checksum of all it consists of. Safe Chain brings the list of what it needs itself, in
    /// what its own checksum is of.
    pub lock: &'static str,
    /// Its command.
    pub bin: &'static str,
}

pub trait Scanner: Sync {
    fn about(&self) -> &'static About;
    fn scan(&self, host: &dyn Host, p: &Project, cancel: &Cancel) -> Result<Report, Miss>;
    /// Whether it can also fix overrides, and keeps a record of what it does.
    fn mends(&self) -> bool {
        false
    }
    /// What it can fix by itself, of one rule or of all. With `write` it changes package.json; it installs nothing.
    fn mend(&self, _: &dyn Host, _: &Project, _rule: Option<&str>, _write: bool, _: &Cancel) -> Result<Mended, String> {
        Err(format!("{} cannot fix anything", self.about().name))
    }
}

#[derive(Debug, Default)]
pub struct Mended {
    pub done: Vec<Mend>,
    /// Its own record of it.
    pub record: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mend {
    pub rule: String,
    pub package: String,
    /// Such as "override removed".
    pub how: String,
    pub removed: bool,
    /// Nothing in package.json changes: the package manager has to follow what is there.
    pub again: bool,
}

/// How the tools do their work, chosen in Settings for all projects. As it comes, each does what its makers intended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// CVE Lite asks its database on the project's machine instead of osv.dev.
    pub offline: bool,
    /// Where CVE Lite asks instead of osv.dev. Empty for osv.dev.
    pub osv: String,
    /// How old a version has to be for Safe Chain. None leaves it to Safe Chain's own settings.
    pub age_hours: Option<u64>,
    /// Packages whose versions need no age.
    pub free: BTreeSet<String>,
    /// Registries other than npm's that Safe Chain watches too.
    pub registries: BTreeSet<String>,
    /// Gitleaks also looks inside text that is encoded, such as Base64.
    pub encoded: bool,
    /// Gitleaks also reports lines that are marked `gitleaks:allow`.
    pub strict: bool,
    /// What Gitleaks found can not be let through.
    pub block: bool,
    /// What becomes of install scripts nobody gave an answer about, unless a project has a rule of its own.
    pub build_rule: crate::builds::Rule,
    /// Answers about the install scripts of packages that hold for all projects.
    #[serde(skip_serializing_if = "crate::builds::Builds::is_empty")]
    pub builds: crate::builds::Builds,
}
/// The project with the choices from Settings, for everything that runs a tool on it.
pub fn equipped(store: &dyn crate::store::Store, p: &Project) -> Result<Project, String> {
    Ok(Project { rules: store.load_settings()?.rules, ..p.clone() })
}

pub static SCANNERS: &[&dyn Scanner] = &[&CveLite];

/// Stands between an install and what it downloads. One that is turned on and cannot do its work stops the install.
pub trait Gate: Sync {
    fn about(&self) -> &'static About;
    /// The same install, watched by it.
    fn wrap(&self, host: &dyn Host, argv: &[String]) -> Result<Vec<String>, String>;
    /// What its choices in Settings are for it, as variables of the install.
    fn choices(&self, rules: &Rules) -> Vec<(String, String)>;
    /// How old a version has to be before it lets it through.
    fn hours(&self, rules: &Rules) -> u64;
    /// Why it stopped an install, from what that printed.
    fn stopped(&self, printed: &str, rules: &Rules) -> Option<String>;
    /// Which of these packages (name, version, release date) it would refuse for being too new, and until when.
    /// Only to leave them out beforehand: the install is still watched.
    fn young(&self, host: &dyn Host, rules: &Rules, packages: &[(String, String, String)], cancel: &Cancel) -> Result<Vec<(String, String, u64)>, String>;
    /// Err when one of these packages must not be installed, or when it cannot tell.
    fn vet(&self, host: &dyn Host, packages: &[(String, String)], cancel: &Cancel) -> Result<(), String>;
}

pub static GATES: &[&dyn Gate] = &[&SafeChain];

/// Every tool there is, scanners first.
pub fn all() -> impl Iterator<Item = &'static About> {
    SCANNERS.iter().map(|t| t.about()).chain(GATES.iter().map(|g| g.about())).chain([&GITLEAKS])
}
pub fn about(id: &str) -> Option<&'static About> {
    all().find(|t| t.id == id)
}
pub fn is_gate(id: &str) -> bool {
    GATES.iter().any(|g| g.about().id == id)
}

/// Part of why nothing was installed, for telling it from other reasons.
pub const GATE_MISSING: &str = "is turned on for this project but not installed";

/// The gate a project's installs go through. Err when it has one that cannot be used: it is never passed by.
pub fn gate(host: &dyn Host, p: &Project) -> Result<Option<&'static dyn Gate>, String> {
    let Some(id) = p.gates.first() else { return Ok(None) };
    let g = GATES.iter().copied().find(|g| g.about().id == id).ok_or(format!("its installs go through `{id}`, which this UanOps does not know. Nothing was installed."))?;
    if installed(host, g.about())? { Ok(Some(g)) } else {
        Err(format!("{0} {GATE_MISSING}. Install {0} on the Security screen, or turn it off in the project's settings. Nothing was installed.", g.about().name))
    }
}

pub fn scanner(id: &str) -> Option<&'static dyn Scanner> {
    SCANNERS.iter().copied().find(|s| s.about().id == id)
}

#[derive(Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub overrides: Vec<Hygiene>,
    /// What it could not look at.
    pub gaps: Vec<String>,
    /// What it recorded, a JSON object on each line.
    pub record: String,
    /// When the database it went by was updated. None when it asked online.
    pub base: Option<u64>,
}

/// Why there is no report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    NotInstalled,
    /// There is nothing in the project for it to look at.
    Nothing,
    Failed(String),
}

/// How a tool fared in one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fared {
    Ran,
    Nothing,
    NotInstalled,
    /// The reason is among the scan's problems.
    Failed,
    /// Turned off in Settings.
    Off,
}

/// Something about an override, or a package used without being asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hygiene {
    pub rule: String,
    pub severity: Severity,
    pub package: String,
    /// The same for every package the rule is about.
    pub message: String,
    pub details: String,
    pub url: Option<String>,
    /// What the tool would do about it by itself, such as "override removed".
    pub mend: Option<String>,
    /// The lockfile is right, so installing what it says is all it takes.
    #[serde(default)]
    pub reinstall: bool,
    /// About an override: what speaks for and against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Evidence>,
}

/// UanOps's own folder for a tool, on the host the tool runs on.
fn folder(host: &dyn Host, about: &About) -> Result<String, String> {
    Ok(format!("{}/tools/{}", files::ask::<String>(host, &Files::Data)?, about.id))
}
/// The copy UanOps installed. Of a gate no other counts: its version has to be known.
fn own(host: &dyn Host, about: &About, bin: &str) -> Result<Option<String>, String> {
    files::which(host, format!("{}/node_modules/.bin/{bin}", folder(host, about)?))
}
/// A copy UanOps installed goes before one of the person's own.
fn found(host: &dyn Host, about: &About) -> Result<Option<String>, String> {
    own(host, about, about.bin)?.map_or_else(|| files::which(host, about.bin), |b| Ok(Some(b)))
}

pub fn installed(host: &dyn Host, about: &About) -> Result<bool, String> {
    if about.id == GITLEAKS.id {
        return Ok(leaks::version(host)?.is_some());
    }
    Ok(if is_gate(about.id) { own(host, about, about.bin)? } else { found(host, about)? }.is_some())
}

/// Which version of its own copy of a tool UanOps has there. None for a copy of the person's own, which is theirs to update.
pub fn version(host: &dyn Host, about: &About) -> Result<Option<String>, String> {
    if about.id == GITLEAKS.id {
        return leaks::version(host);
    }
    if own(host, about, about.bin)?.is_none() {
        return Ok(None);
    }
    let v: Value = serde_json::from_str(&host.read_file(&format!("{}/node_modules/{}/package.json", folder(host, about)?, about.package))?).map_err(|e| e.to_string())?;
    Ok(v["version"].as_str().map(String::from))
}
/// Most bad versions are found and taken back within days, so UanOps offers none before it is this old.
pub const OLD_MS: u64 = 48 * 3_600_000;
/// What there is above the version that is installed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Newer {
    /// To update to: the one this UanOps was tried with, or a newer one that is old enough.
    pub to: Option<String>,
    /// One that is newer still, but not old enough yet.
    pub soon: Option<Soon>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Soon {
    pub version: String,
    pub out_ms: u64,
}
impl Soon {
    /// When it is offered like any other.
    pub fn from_ms(&self) -> u64 {
        self.out_ms + OLD_MS
    }
}
/// Out of these versions with the time they came out.
pub(crate) fn sift<'a>(all: impl Iterator<Item = (&'a str, u64)>, tried: &str, now: &str, at_ms: u64) -> Newer {
    let above = |v: &str, than: &str| crate::packages::compare(v, than).is_gt();
    let (old, young): (Vec<_>, Vec<_>) = all.partition(|x| x.1 + OLD_MS <= at_ms);
    let to = old.iter().map(|x| x.0).chain([tried]).max_by(|a, b| crate::packages::compare(a, b)).filter(|v| above(v, now)).map(String::from);
    let than = to.as_deref().unwrap_or(now);
    let soon = young.into_iter().filter(|x| above(x.0, than)).max_by(|a, b| crate::packages::compare(a.0, b.0)).map(|(v, out_ms)| Soon { version: v.into(), out_ms });
    Newer { to, soon }
}
/// What is newer than `now`.
pub fn newer(host: &dyn Host, about: &About, now: &str, cancel: &Cancel) -> Result<Newer, String> {
    if about.id == GITLEAKS.id {
        return leaks::newer(host, now, cancel);
    }
    let url = format!("{}/{}", crate::packages::registry(), about.package.replace('/', "%2f"));
    let out = host.run(&Run::new(["curl", "-sS", "--fail", "--max-time", "20", &url]).timeout(Duration::from_secs(25)), cancel)?;
    if !out.ok() {
        return Err(format!("the npm registry could not be asked about {}: {}", about.name, out.stderr.lines().next().unwrap_or("no answer").trim()));
    }
    let v = serde_json::from_str(&out.stdout).map_err(|_| format!("the npm registry's answer about {} could not be read", about.name))?;
    Ok(pick(&v, about, now, crate::packages::now_ms()))
}
fn pick(v: &Value, about: &About, now: &str, at_ms: u64) -> Newer {
    let known = v["versions"].as_object().into_iter().flatten().filter(|(n, x)| !n.contains('-') && x["deprecated"].as_str().is_none_or(str::is_empty));
    sift(known.filter_map(|(n, _)| Some((n.as_str(), v["time"][n.as_str()].as_str().and_then(crate::notices::ms)?))), about.version, now, at_ms)
}
/// Err when Safe Chain is there and one of the packages in this lockfile is known malware, or when it cannot tell.
fn cleared(host: &dyn Host, lock: &Value, cancel: &Cancel) -> Result<(), String> {
    let Some(g) = GATES.iter().find_map(|g| installed(host, g.about()).map(|there| there.then_some(g)).transpose()) else { return Ok(()) };
    let all: Vec<(String, String)> = lock["packages"].as_object().into_iter().flatten().filter_map(|(k, x)| {
        let name = x["name"].as_str().or(k.rsplit_once("node_modules/").map(|n| n.1))?;
        Some((name.to_string(), x["version"].as_str()?.to_string()))
    }).collect();
    g?.vet(host, &all, cancel)
}

/// Replaces UanOps's own copy with this version, which has to show that it works. If not, the old one comes back.
pub fn update(host: &dyn Host, about: &About, to: &str, cancel: &Cancel) -> Result<(), String> {
    if about.id == GITLEAKS.id {
        return leaks::install(host, to, cancel);
    }
    let d = folder(host, about)?;
    let old = ["package.json", "package-lock.json"].map(|f| (f, host.read_file(&format!("{d}/{f}"))));
    let new = || {
        if to == about.version {
            cleared(host, &serde_json::from_str(about.lock).map_err(|e| e.to_string())?, cancel)?;
            install(host, about, cancel)?
        } else { untried(host, about, &d, to, cancel)? }
        works(host, about, to, cancel)
    };
    new().or_else(|e| {
        for (f, text) in &old {
            files::write(host, format!("{d}/{f}"), text.clone().map_err(|_| e.clone())?)?;
        }
        // Not stopped by what stopped the update.
        clean(host, about, &d, &Cancel::default()).map_err(|again| format!("{e}. The old version could not be put back: {again}"))?;
        Err(format!("{}. The old version is back.", e.trim_end_matches('.')))
    })
}
/// A version that came out after this UanOps. None of it runs before npm has confirmed who published it.
fn untried(host: &dyn Host, about: &About, d: &str, to: &str, cancel: &Cancel) -> Result<(), String> {
    if to.is_empty() || !to.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(format!("{to} is not a version"));
    }
    let npm = |args: &[&str], what: &str| {
        let argv = ["npm"].into_iter().chain(args.iter().copied()).chain(["--prefix", d]);
        let out = host.run(&Run::new(argv).cwd(d).timeout(Duration::from_secs(300)), cancel)?;
        if out.ok() { Ok(()) } else if out.end == End::Cancelled { Err("cancelled".to_string()) } else {
            Err(format!("{what}: {}", out.stderr.lines().chain(out.stdout.lines()).map(str::trim).find(|l| !l.is_empty()).unwrap_or("no reason given")))
        }
    };
    files::write(host, format!("{d}/package.json"), json!({ "name": "uanops-tool", "dependencies": { about.package: to } }).to_string())?;
    let _ = files::remove_in(host, d, "package-lock.json");
    npm(&["install", "--package-lock-only", "--ignore-scripts", "--no-audit", "--no-fund"], &format!("{} {to} could not be looked up", about.name))?;
    let mut lock: Value = serde_json::from_str(&host.read_file(&format!("{d}/package-lock.json"))?).map_err(|e| e.to_string())?;
    // Before a single file of it is here.
    cleared(host, &lock, cancel)?;
    // One that brings the list of what it needs itself is checked by its own checksum, as in the lockfile UanOps comes with.
    let own = format!("node_modules/{}", about.package);
    if lock["packages"][&own]["hasShrinkwrap"] == true {
        lock["packages"].as_object_mut().unwrap().retain(|k, _| k.is_empty() || *k == own);
        files::write(host, format!("{d}/package-lock.json"), lock.to_string())?;
    }
    let from = format!("{}/", crate::packages::registry());
    let sound = |x: &Value| x["integrity"].as_str().is_some_and(|i| i.starts_with("sha512-")) && x["resolved"].as_str().is_some_and(|r| r.starts_with(&from));
    if !lock["packages"].as_object().is_some_and(|a| a.len() > 1 && a.iter().all(|(k, x)| k.is_empty() || x["inBundle"] == true || sound(x))) {
        return Err(format!("{} {to} asks for something without a checksum, or from outside the npm registry", about.name));
    }
    clean(host, about, d, cancel)?;
    npm(&["audit", "signatures"], &format!("npm could not confirm who published {} {to}", about.name))
}
/// Whether it does what UanOps asks of it.
fn works(host: &dyn Host, about: &About, to: &str, cancel: &Cancel) -> Result<(), String> {
    if let Some(g) = GATES.iter().find(|g| g.about().id == about.id) {
        // UanOps uses its insides, which can change with any version.
        g.wrap(host, &["npm".into()])?;
        g.young(host, &Rules::default(), &[], cancel)?;
        return g.vet(host, &[], cancel);
    }
    let bin = own(host, about, about.bin)?.ok_or(format!("{} {to} has no command", about.name))?;
    let out = host.run(&Run::new([bin.as_str(), "--version"]).timeout(Duration::from_secs(30)), cancel)?;
    if out.ok() && out.stdout.contains(to) { Ok(()) } else { Err(format!("{} {to} does not start", about.name)) }
}

/// Into UanOps's own folder on that host, where it cannot meet a project's packages. Install scripts are not run.
pub fn install(host: &dyn Host, about: &About, cancel: &Cancel) -> Result<(), String> {
    if about.id == GITLEAKS.id {
        return leaks::install(host, about.version, cancel);
    }
    let d = folder(host, about)?;
    files::ask::<()>(host, &Files::CreateFolder { path: d.clone() })?;
    files::write(host, format!("{d}/package.json"), json!({ "name": "uanops-tool", "dependencies": { about.package: about.version } }).to_string())?;
    files::write(host, format!("{d}/package-lock.json"), about.lock)?;
    clean(host, about, &d, cancel)
}
/// Exactly what the lockfile in its folder says.
fn clean(host: &dyn Host, about: &About, d: &str, cancel: &Cancel) -> Result<(), String> {
    let run = Run::new(["npm", "ci", "--prefix", d, "--ignore-scripts", "--no-audit", "--no-fund"]).cwd(d).timeout(Duration::from_secs(300));
    let out = host.run(&run, cancel)?;
    let why = || out.stderr.lines().rfind(|l| !l.trim().is_empty() && !l.contains("complete log")).unwrap_or("no reason given").trim().to_string();
    match out.end {
        End::Exited if out.ok() => Ok(()),
        End::Exited => Err(format!("{} could not be installed: {}", about.name, why())),
        End::TimedOut => Err(format!("installing {} took too long", about.name)),
        End::Cancelled => Err("cancelled".into()),
    }
}

/// Aikido Safe Chain: https://github.com/AikidoSec/safe-chain
/// It refuses downloads of known malware, and versions younger than 48 hours. It does not see what comes from
/// a cache, so UanOps also looks up the whole lockfile in its list.
struct SafeChain;
static SAFE_CHAIN: About = About {
    id: "safe-chain",
    name: "Safe Chain",
    does: "Stops malware in installs",
    network: "Downloads Aikido's malware list",
    package: "@aikidosec/safe-chain",
    version: "1.5.32",
    lock: include_str!("tools/safe-chain.lock.json"),
    bin: "safe-chain",
};

impl Gate for SafeChain {
    fn about(&self) -> &'static About {
        &SAFE_CHAIN
    }
    fn wrap(&self, host: &dyn Host, argv: &[String]) -> Result<Vec<String>, String> {
        let bin = own(host, &SAFE_CHAIN, &format!("aikido-{}", argv[0]))?.ok_or(format!("Safe Chain cannot watch {}. Nothing was installed.", argv[0]))?;
        Ok([bin].into_iter().chain(argv[1..].iter().cloned()).collect())
    }
    fn choices(&self, rules: &Rules) -> Vec<(String, String)> {
        let list = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join(",");
        [("AGE_HOURS", rules.age_hours.map(|h| h.to_string())), ("AGE_EXCLUSIONS", (!rules.free.is_empty()).then(|| list(&rules.free)))].into_iter().map(|(k, v)| (format!("SAFE_CHAIN_MINIMUM_PACKAGE_{k}"), v))
            .chain([("SAFE_CHAIN_NPM_CUSTOM_REGISTRIES".to_string(), (!rules.registries.is_empty()).then(|| list(&rules.registries)))])
            .filter_map(|(k, v)| Some((k, v?))).collect()
    }
    fn hours(&self, rules: &Rules) -> u64 {
        rules.age_hours.unwrap_or(48)
    }
    fn stopped(&self, printed: &str, rules: &Rules) -> Option<String> {
        let hours = self.hours(rules);
        let mut young = false;
        let (mut bad, mut new) = (BTreeSet::new(), BTreeSet::new());
        let mut list = 0;
        for l in printed.lines().map(str::trim) {
            if l.contains("malicious package downloads") || l.contains("Malicious changes detected") { list = 1 }
            else if l.contains("direct package download request") { list = 2 }
            else if let Some(name) = l.strip_prefix("- ").and_then(|l| l.split_whitespace().next()).filter(|n| n.contains('@')) {
                match list { 1 => { bad.insert(name); } 2 => { new.insert(name); } _ => {} }
            } else if !l.is_empty() { list = 0 }
            // As npm passes on the refusal of a single file.
            if let Some((name, _)) = l.split_once("minimum package age (").and_then(|x| x.1.split_once(')')) { new.insert(name); }
            young |= l.contains("suppressed during package metadata");
        }
        let names = |s: BTreeSet<&str>| s.into_iter().collect::<Vec<_>>().join(", ");
        if !bad.is_empty() { Some(format!("Safe Chain stopped the install because of malware: {}", names(bad))) }
        else if !new.is_empty() { Some(format!("Safe Chain holds back versions younger than {hours} hours: {}. Try again later.", names(new))) }
        else if printed.contains("Failed to check for malicious packages") { Some("Safe Chain could not get its malware list, so it let nothing through.".into()) }
        else if young { Some(format!("Safe Chain holds back versions younger than {hours} hours, which may be why. Try again later.")) }
        else { None }
    }
    fn young(&self, host: &dyn Host, rules: &Rules, packages: &[(String, String, String)], cancel: &Cancel) -> Result<Vec<(String, String, u64)>, String> {
        // Its own judgement, with the person's settings and the urgent fixes it lets through.
        const ASK: &str = r#"const [path, ...all] = process.argv.slice(1);
const src = (await import("node:url")).pathToFileURL(path).href;
const { openMinimumPackageAgeChecker } = await import(src + "/registryProxy/interceptors/minimumPackageAgeChecker.js");
const { getMinimumPackageAgeHours } = await import(src + "/config/settings.js");
const c = await openMinimumPackageAgeChecker();
for (const a of all) {
  const [p, date] = a.split(" "), i = p.lastIndexOf("@"), n = p.slice(0, i), v = p.slice(i + 1);
  if (!c.isPackageExempt(n) && (c.isTooNewByReleaseDate(n, v, date) || c.isTooNewByFeed(n, v))) console.log(`young ${p} ${Date.parse(date) + getMinimumPackageAgeHours() * 3600000}`);
}
console.log("done");"#;
        let src = format!("{}/node_modules/@aikidosec/safe-chain/src", folder(host, &SAFE_CHAIN)?);
        let asked = packages.iter().map(|(n, v, at)| format!("{n}@{v} {at}")).collect();
        let (said, _) = node(host, ASK, &src, asked, &self.choices(rules), cancel)?.map_err(|_| "Safe Chain could not say which versions are too new")?;
        Ok(said.lines().filter_map(|l| {
            let (package, until) = l.strip_prefix("young ")?.split_once(' ')?;
            let (name, version) = package.rsplit_once('@')?;
            Some((name.into(), version.into(), until.parse::<f64>().ok()? as u64))
        }).collect())
    }
    fn vet(&self, host: &dyn Host, packages: &[(String, String)], cancel: &Cancel) -> Result<(), String> {
        const LOOK_UP: &str = r#"const { openMalwareDatabase } = await import((await import("node:url")).pathToFileURL(process.argv[1]).href);
const list = await openMalwareDatabase();
for (const p of process.argv.slice(2)) { const i = p.lastIndexOf("@"); if (list.isMalware(p.slice(0, i), p.slice(i + 1))) console.log("malware " + p); }
console.log("done");"#;
        let list = format!("{}/node_modules/@aikidosec/safe-chain/src/scanning/malwareDatabase.js", folder(host, &SAFE_CHAIN)?);
        let asked = packages.iter().map(|(n, v)| format!("{n}@{v}")).collect();
        let answer = node(host, LOOK_UP, &list, asked, &[], cancel)?;
        let bad: Vec<&str> = answer.as_ref().map_or("", |a| &a.0).lines().filter_map(|l| l.strip_prefix("malware ")).collect();
        if !bad.is_empty() {
            return Err(format!("Safe Chain blocked this: the lockfile names known malware: {}. None of its code was run.", bad.join(", ")));
        }
        // It has to say that it looked at everything.
        answer.map(drop).map_err(|e| format!("Safe Chain could not check the packages, so nothing was installed: {}", e.lines().find(|l| l.contains("rror")).unwrap_or("no reason given").trim()))
    }
}

/// Has Node run a script that is given `first`, then the list, and ends by printing "done". Ok(Err) holds what it
/// printed instead.
#[allow(clippy::type_complexity)]
fn node(host: &dyn Host, script: &str, first: &str, list: Vec<String>, env: &[(String, String)], cancel: &Cancel) -> Result<Result<(String, String), String>, String> {
    // Windows takes no command longer than 32,767 characters.
    let most = if host.windows() { 24_000 } else { usize::MAX };
    let mut parts = vec![(0, Vec::new())];
    for x in list {
        let last = parts.last_mut().unwrap();
        if last.0 + x.len() + 3 > most { parts.push((x.len() + 3, vec![x])) } else { last.0 += x.len() + 3; last.1.push(x) }
    }
    let mut said = (String::new(), String::new());
    for (_, part) in parts {
        let argv = ["node", "--input-type=module", "-e", script, first].into_iter().map(String::from).chain(part);
        let run = env.iter().fold(Run::new(argv).timeout(Duration::from_secs(90)), |r, (k, v)| r.env(k, v));
        let out = host.run(&run, cancel)?;
        if out.end == End::Cancelled {
            return Err("cancelled".into());
        }
        let done = out.ok() && out.stdout.lines().last() == Some("done");
        said.0 += &out.stdout;
        said.1 += &out.stderr;
        // Something found counts even when it could not go on.
        if !done && !out.stdout.lines().any(|l| l.starts_with("malware ")) {
            return Ok(Err(said.1));
        }
    }
    Ok(Ok(said))
}

/// OWASP CVE Lite CLI: https://github.com/OWASP/cve-lite-cli
struct CveLite;
static CVE_LITE: About = About {
    id: "cve-lite",
    name: "CVE Lite",
    does: "Vulnerabilities, overrides",
    network: "Sends package names to osv.dev and npm",
    package: "cve-lite-cli",
    version: "1.51.1",
    lock: include_str!("tools/cve-lite.lock.json"),
    bin: "cve-lite",
};

impl Scanner for CveLite {
    fn about(&self) -> &'static About {
        &CVE_LITE
    }

    fn scan(&self, host: &dyn Host, p: &Project, cancel: &Cancel) -> Result<Report, Miss> {
        let first = self.once(host, p, cancel);
        if !lost_connection(&first) || cancel.is_set() {
            return first;
        }
        // Asked for many projects at once, osv.dev now and then drops one.
        std::thread::sleep(Duration::from_secs(2));
        self.once(host, p, cancel)
    }

    fn mends(&self) -> bool {
        true
    }
    fn mend(&self, host: &dyn Host, p: &Project, rule: Option<&str>, write: bool, cancel: &Cancel) -> Result<Mended, String> {
        if rule.is_some_and(|r| r.is_empty() || !r.chars().all(|c| c.is_ascii_alphanumeric())) {
            return Err("a rule is written like OA009".into());
        }
        let bin = found(host, &CVE_LITE)?.ok_or("CVE Lite is not installed where this project is")?;
        let (seen, _) = self.overrides(host, p, &bin, &[], cancel)?;
        let mut all = mended(&seen["findings"], "");
        // What the person called a false alarm is left alone.
        let false_alarm = |o: &Remedy| p.false_alarms.iter().any(|m| m.rule == o.rule && m.package == o.package && m.key == last(&o.at));
        let remedies = |v: &Value| remedies(host, p, v).into_iter().filter(|o| !false_alarm(o)).collect::<Vec<_>>();
        let ours = remedies(&seen["findings"]);
        // An override in a section that is not read is also one that is not applied: moving it settles both.
        let rule = if rule.is_some_and(|r| ours.iter().any(|o| o.rule == r && o.what == What::Move)) { Some(MOVE) } else { rule };
        let own = rule.is_none_or(|r| all.iter().any(|m| m.rule == r));
        all.retain(|m| rule.is_none_or(|r| m.rule == r));
        let mut record = String::new();
        let mut ours = ours;
        if write && own && !all.is_empty() {
            all.clear();
            // An override that was moved to where it is read can need another fix there.
            for _ in 0..3 {
                let (v, said) = self.overrides(host, p, &bin, &["--fix"].into_iter().chain(rule.iter().flat_map(|r| ["--rule", *r])).collect::<Vec<_>>(), cancel)?;
                record += &said;
                all.extend(mended(&v["fixReport"]["appliedPatches"], "patches"));
                let left = self.overrides(host, p, &bin, &[], cancel)?.0;
                // What it says, but leaves to people. After its own edits, because those can move or remove an override.
                ours = remedies(&left["findings"]);
                if !mended(&left["findings"], "").iter().any(|m| rule.is_none_or(|r| m.rule == r)) {
                    break;
                }
            }
        }
        // The install after a move is what makes it apply.
        let gone: Vec<String> = all.iter().filter(|m| m.removed).map(|m| m.package.clone()).collect();
        let moved: Vec<String> = all.iter().filter(|m| m.rule == MOVE).map(|m| m.package.clone()).collect();
        let mut edits = Vec::new();
        for o in ours.into_iter().filter(|o| rule.is_none_or(|r| o.rule == r) && !gone.contains(&o.package)) {
            let again = match &o.what {
                What::Limit(at, to) => { edits.push((at.clone(), to.clone())); false }
                What::Apply if moved.contains(&o.package) => continue,
                What::Apply => true,
                What::Move | What::Reinstall | What::Unused => continue,
            };
            all.push(Mend { how: o.what.told(), rule: o.rule, package: o.package, removed: false, again });
        }
        if write && !edits.is_empty() {
            let file = format!("{}/package.json", p.path);
            let text = host.read_file(&file)?;
            let mut v: Value = serde_json::from_str(&text).map_err(|e| format!("package.json: {e}"))?;
            for (at, to) in edits {
                *v.pointer_mut(&at).ok_or(format!("package.json has no {at} any more"))? = to.into();
            }
            files::write(host, file, crate::lint::pretty(&text, &v)?)?;
        }
        Ok(Mended { done: all, record })
    }
}
/// The rule about overrides in a section that the package manager does not read.
const MOVE: &str = "OA003";

/// What UanOps can do about a finding that CVE Lite only describes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// The override at this place gets this range.
    Limit(String, String),
    /// Has the package manager follow the override, which the lockfile does not.
    Apply,
    /// The lockfile is right, and what is installed is not.
    Reinstall,
    /// An old copy that nothing uses, which pnpm keeps for a week.
    Unused,
    /// The fix of [`MOVE`] is the fix for this too.
    Move,
}
impl What {
    fn told(&self) -> String {
        match self {
            What::Limit(_, to) => format!("override limited to {to}"),
            What::Apply => "installed again, so that the override applies".into(),
            What::Reinstall | What::Unused => "reinstall the packages".into(),
            What::Move => "override moved to where it is read".into(),
        }
    }
}
struct Remedy {
    /// Its place in package.json: a package can have more than one override.
    at: String,
    rule: String,
    package: String,
    what: What,
}
fn remedies(host: &dyn Host, p: &Project, findings: &Value) -> Vec<Remedy> {
    let all: Vec<&Value> = findings.as_array().into_iter().flatten().filter(|f| ["OA006", "OA008", "OA011"].contains(&f["ruleId"].as_str().unwrap_or(""))).collect();
    if all.is_empty() {
        return Vec::new();
    }
    let pkg: Value = host.read_file(&format!("{}/package.json", p.path)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let manager = crate::packages::look(host, &p.path).ok().and_then(|l| l.1);
    let locked = manager.and_then(|m| crate::stale::locked_in(&crate::stale::lockfile(host, &p.path, m).ok()?, m).ok());
    let fits = manager.is_some_and(|m| crate::stale::stale(host, &p.path, m).is_ok_and(|s| s.is_empty()));
    let moved: Vec<String> = mended(findings, "").into_iter().filter(|m| m.rule == MOVE).map(|m| m.package).collect();
    all.into_iter().filter_map(|f| {
        let (rule, package, at) = (f["ruleId"].as_str()?, f["package"]["name"].as_str()?, f["location"]["jsonPath"].as_str().unwrap_or(""));
        let asked = pkg.pointer(at)?.as_str()?;
        let what = if rule == "OA011" {
            What::Limit(at.into(), limited(asked, highest(f)?)?)
        } else if moved.iter().any(|m| m == package) {
            What::Move
        } else {
            let mut of = locked.as_ref()?.iter().filter(|(n, _)| n == package).peekable();
            of.peek()?;
            // Versions the override is not about do not have to follow it. Where that is not certain, they count.
            let only = alarms::selector(&last(at), package).flatten();
            let right = of.all(|(_, v)| alarms::allows(asked, v).unwrap_or_else(|| crate::packages::in_range(v, asked)) || only.as_ref().is_some_and(|o| alarms::allows(o, v) == Some(false)));
            // Rule OA006 alone only suspects that it is not applied.
            if !right { What::Apply } else if fits { What::Unused } else if rule == "OA008" || findings.as_array()?.iter().any(|o| o["ruleId"] == "OA008" && o["package"]["name"] == package) { What::Reinstall } else { return None }
        };
        Some(Remedy { at: at.into(), rule: rule.into(), package: package.into(), what })
    }).collect()
}
/// The key at the end of a JSON pointer.
fn last(at: &str) -> String {
    at.rsplit('/').next().unwrap_or_default().replace("~1", "/").replace("~0", "~")
}
/// What speaks for and against each finding about an override, in their order. None where it is not about one that can be read.
fn evidence(host: &dyn Host, p: &Project, findings: &[&Value]) -> Vec<Option<Evidence>> {
    let read = |f: &str| host.read_file(&format!("{}/{f}", p.path)).ok();
    let pkg: Value = read("package.json").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let yaml = read("pnpm-workspace.yaml").map(|y| crate::packages::yaml_overrides(&y)).unwrap_or_default();
    let Some(manager) = crate::packages::look(host, &p.path).ok().and_then(|l| l.1) else { return vec![None; findings.len()] };
    let Some(locked) = crate::stale::locked(host, &p.path, manager).ok() else { return vec![None; findings.len()] };
    let fits = crate::stale::stale(host, &p.path, manager).is_ok_and(|s| s.is_empty());
    let tool = format!("{} {}", CVE_LITE.name, version(host, &CVE_LITE).ok().flatten().unwrap_or_default()).trim().to_string();
    let npmrc = read(".npmrc").unwrap_or_default();
    findings.iter().map(|f| {
        let (at, package) = (f["location"]["jsonPath"].as_str()?, f["package"]["name"].as_str()?);
        let key = last(at);
        let to = pkg.pointer(at).and_then(Value::as_str).map(String::from).or_else(|| yaml.iter().find(|(k, _)| *k == key).map(|x| x.1.clone()))?;
        // Below another package it only holds for what that one brings in.
        let deep = at.split('/').skip_while(|s| !["overrides", "resolutions"].contains(s)).count() > 2;
        let key = if deep { at.split('/').skip_while(|s| !["overrides", "resolutions"].contains(s)).skip(1).map(last).collect::<Vec<_>>().join(">") } else { key };
        let copies: Vec<String> = locked.iter().filter(|(n, _)| n == package).map(|x| x.1.clone()).collect();
        let h = Hygiene { rule: f["ruleId"].as_str()?.into(), severity: Severity::Info, package: package.into(), message: String::new(), details: f["details"].as_str().unwrap_or_default().into(), url: None, mend: None, reinstall: false, evidence: None };
        Some(Evidence { tool: tool.clone(), manager: manager.into(), private: alarms::private(&npmrc, package), ..alarms::weigh(&h, &key, &to, &copies, fits) })
    }).collect()
}
/// The highest major version that a package asking for it accepts. It is only in the text of the finding, and it does not
/// count when CVE Lite could not see all packages.
fn highest(f: &Value) -> Option<u64> {
    let says = f["details"].as_str()?;
    if says.contains("without node_modules") {
        return None;
    }
    says.split_once("stay within major ")?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
/// `>=1.16.2` limited to major 1 is `>=1.16.2 <2`. None when it starts above that, because then there is nothing left of it.
fn limited(range: &str, major: u64) -> Option<String> {
    let from = range.split_whitespace().next()?;
    let version = from.strip_prefix(">=").or(from.strip_prefix('^'))?;
    let starts: u64 = version.split('.').next()?.parse().ok()?;
    (starts <= major && !range.contains("||")).then(|| format!(">={version} <{}", major + 1))
}

/// Its variable for the record, which works for a scan too, and the name of the file.
const RECORD: (&str, &str) = ("CVE_LITE_AUDIT_LOG", "record.ndjson");

/// The edits in its report: of what it would do (`fix`), or in `at` of what it did.
fn mended(all: &Value, at: &str) -> Vec<Mend> {
    let mut out: Vec<Mend> = Vec::new();
    for f in all.as_array().into_iter().flatten() {
        // A proposed one has a guess in it, which it leaves to people.
        if at.is_empty() && f["fix"]["tier"] == "proposed" {
            continue;
        }
        let ops = if at.is_empty() { &f["fix"]["patch"] } else { &f[at] };
        let Some(ops) = ops.as_array().filter(|o| !o.is_empty()) else { continue };
        let package = f["package"].as_str().or(f["package"]["name"].as_str()).unwrap_or_default().to_string();
        out.push(Mend { again: false, rule: f["ruleId"].as_str().unwrap_or_default().into(), package, how: ops.iter().map(crate::record::told).collect::<Vec<_>>().join(", "), removed: ops.iter().all(|o| o["op"] == "remove") });
    }
    out
}
fn lost_connection(r: &Result<Report, Miss>) -> bool {
    match r {
        Ok(r) => r.gaps.iter().any(|g| g.contains("fetch failed")),
        Err(Miss::Failed(e)) => e.contains("fetch failed"),
        Err(_) => false,
    }
}
impl CveLite {
    /// What it says about the overrides, and its record of what it did.
    fn overrides(&self, host: &dyn Host, p: &Project, bin: &str, more: &[&str], cancel: &Cancel) -> Result<(Value, String), String> {
        let folder: String = files::ask(host, &Files::Temp)?;
        let argv = [bin, "overrides", &p.path, "--json", "--output", "-"].into_iter().chain((!p.rules.offline).then_some("--check-network")).chain(more.iter().copied());
        let run = Run::new(argv).cwd(&folder).env(RECORD.0, format!("{folder}/{}", RECORD.1)).timeout(Duration::from_secs(120));
        let out = host.run(&run, cancel);
        let record = host.read_file(&format!("{folder}/{}", RECORD.1)).unwrap_or_default();
        let _ = files::remove(host, &folder);
        let out = out?;
        match out.end {
            End::TimedOut => return Err("CVE Lite gave no answer in 120 s".into()),
            End::Cancelled => return Err("cancelled".into()),
            End::Exited => {}
        }
        // Its exit code says whether findings are left, so the report is what counts.
        let v = serde_json::from_str(out.stdout.trim()).map_err(|_| {
            let said = format!("{}{}", out.stderr, out.stdout);
            format!("CVE Lite: {}", said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it gave no report and no reason"))
        })?;
        Ok((v, record))
    }
    /// Runs it once in a folder of its own: its report, what it said, and its record.
    fn report(&self, host: &dyn Host, argv: Vec<String>, cancel: &Cancel) -> Result<(String, String, String), Miss> {
        const LIMIT: u64 = 120;
        // It saves its report in the current folder, which must not be the project's.
        let folder: String = files::ask(host, &Files::Temp).map_err(Miss::Failed)?;
        // The project's own variables stay out of it: they may be secrets, and it does not need them.
        let run = Run::new(argv).cwd(&folder).env(RECORD.0, format!("{folder}/{}", RECORD.1)).timeout(Duration::from_secs(LIMIT));
        let report = host.run(&run, cancel).and_then(|out| {
            let names: Vec<String> = files::ask(host, &Files::Names { path: folder.clone() })?;
            let file = names.iter().find(|n| n.starts_with("cve-lite-scan-") && n.ends_with(".json"));
            let record = if names.iter().any(|n| n == RECORD.1) { host.read_file(&format!("{folder}/{}", RECORD.1)).unwrap_or_default() } else { String::new() };
            Ok((out, file.map_or(Ok(String::new()), |f| host.read_file(&format!("{folder}/{f}")))?, record))
        });
        let _ = files::remove(host, &folder);
        let (out, report, record) = report.map_err(Miss::Failed)?;
        match out.end {
            End::TimedOut => Err(Miss::Failed(format!("gave no answer in {LIMIT} s"))),
            End::Cancelled => Err(Miss::Failed("cancelled".into())),
            End::Exited => Ok((report, format!("{}{}", out.stdout, out.stderr), record)),
        }
    }
    fn once(&self, host: &dyn Host, p: &Project, cancel: &Cancel) -> Result<Report, Miss> {
        let bin = found(host, &CVE_LITE).map_err(Miss::Failed)?.ok_or(Miss::NotInstalled)?;
        let (asks, base) = source(host, &p.rules).map_err(Miss::Failed)?;
        let argv = |more: &[&str]| [bin.as_str(), &p.path, "--json"].iter().chain(more).map(|a| a.to_string()).chain(asks.iter().cloned()).collect::<Vec<_>>();
        let (report, said, record) = self.report(host, argv(if base.is_none() { &["--check-overrides", "--usage", "--check-network"] } else { &["--check-overrides", "--usage"] }), cancel)?;
        // Which packages are given up, from npm. Asked by itself: together with `--check-network` it also asks GitHub about
        // every package, which answers 60 times an hour. Two projects use that up, for this and for everything else.
        let given_up = (base.is_none() && !report.trim().is_empty()).then(|| {
            let (r, said, _) = self.report(host, argv(&["--check-maintenance"]), cancel)?;
            read_cve_lite(&r, &said)?;
            Ok(serde_json::from_str::<Value>(&r).unwrap_or_default()["maintenanceFindings"].take())
        });
        // Its exit code also says whether it found something, so the report itself is what counts.
        read_cve_lite(&report, &said).map(|mut r| {
            match given_up {
                Some(Ok(all)) => r.overrides.extend(maintenance(&all)),
                Some(Err(Miss::Failed(e))) => r.gaps.push(format!("whether packages are still supported could not be checked: {e}")),
                _ => {}
            }
            let v: Value = serde_json::from_str(&report).unwrap_or_default();
            // In the order of the report, as they were read. CVE Lite fixes what it can for a whole rule at once, which could
            // not leave out a single one, so those cannot be marked.
            let about: Vec<&Value> = v["overrideFindings"].as_array().into_iter().flatten().filter(|o| [&o["ruleId"], &o["package"]["name"]].iter().all(|t| t.as_str().is_some_and(|s| !s.is_empty()))).collect();
            for (h, e) in r.overrides.iter_mut().zip(evidence(host, p, &about)).filter(|(h, _)| h.mend.is_none()) {
                h.evidence = e;
            }
            for o in remedies(host, p, &v["overrideFindings"]) {
                if o.what == What::Unused {
                    let key = last(&o.at);
                    // Unless the versions it complains of are none of this override's business: then there is nothing lying about.
                    r.overrides.retain(|h| h.rule != o.rule || h.package != o.package || h.evidence.as_ref().is_some_and(|e| e.proven || e.key != key));
                    continue;
                }
                let key = last(&o.at);
                for h in r.overrides.iter_mut().filter(|h| h.rule == o.rule && h.package == o.package && h.evidence.as_ref().is_none_or(|e| e.key == key || e.key.ends_with(&format!(">{key}")))) {
                    if o.what == What::Reinstall { h.reinstall = true } else { h.mend = Some(o.what.told()) }
                }
            }
            Report { record, base, ..r }
        })
    }
}

/// Where its database is, on the machine whose projects it is for. Apart from the tool, which can be replaced.
fn base_folder(host: &dyn Host) -> Result<String, String> {
    Ok(format!("{}/tools/cve-lite-database", files::ask::<String>(host, &Files::Data)?))
}
const BASE: &str = "advisories.db";
/// CVE Lite itself calls one that is older than this out of date.
pub const BASE_OLD_MS: u64 = 7 * 24 * 3_600_000;

/// When CVE Lite's database there was updated. None when there is none.
pub fn base(host: &dyn Host) -> Result<Option<u64>, String> {
    let d = base_folder(host)?;
    if files::ask::<Option<u64>>(host, &Files::Size { path: format!("{d}/{BASE}") })?.is_none() {
        return Ok(None);
    }
    Ok(files::ask::<Option<String>>(host, &Files::Tail { path: format!("{d}/updated"), max: 40 })?.and_then(|t| t.trim().parse().ok()))
}
/// Downloads the list of all known vulnerabilities in npm packages. The one before stays until the new one is complete.
pub fn update_base(host: &dyn Host, cancel: &Cancel) -> Result<(), String> {
    let bin = found(host, &CVE_LITE)?.ok_or("CVE Lite is not installed there. Install it first.")?;
    let d = base_folder(host)?;
    files::ask::<()>(host, &Files::CreateFolder { path: d.clone() })?;
    let tidy = || -> Result<(), String> {
        // What one that was cut off left behind, which is large.
        for n in files::ask::<Vec<String>>(host, &Files::Names { path: d.clone() })?.into_iter().filter(|n| n.starts_with(&format!(".{BASE}.tmp-"))) {
            files::remove_in(host, d.clone(), n)?;
        }
        Ok(())
    };
    tidy()?;
    // From before it asks: what is published meanwhile may be missing.
    let at = crate::packages::now_ms();
    let out = host.run(&Run::new([bin.as_str(), "advisories", "sync", "--output", &format!("{d}/{BASE}")]).cwd(&d).timeout(Duration::from_secs(900)), cancel);
    let left = tidy();
    let out = out?;
    match out.end {
        End::Exited if out.ok() => {}
        End::Exited => return Err(format!("the database could not be updated: {}", out.stderr.lines().chain(out.stdout.lines()).map(str::trim).find(|l| l.contains("rror")).unwrap_or("no reason given").trim_start_matches("Error: "))),
        End::TimedOut => return Err("updating the database took more than 15 minutes, so it was stopped".into()),
        End::Cancelled => return Err("cancelled".into()),
    }
    files::write(host, format!("{d}/updated"), at.to_string())?;
    left
}
pub fn remove_base(host: &dyn Host) -> Result<(), String> {
    files::remove(host, base_folder(host)?)
}

/// What to ask, as options of a scan, and how old that is.
fn source(host: &dyn Host, rules: &Rules) -> Result<(Vec<String>, Option<u64>), String> {
    if rules.offline {
        let at = base(host)?.ok_or("its database is not on this project's machine yet. Press Download database in Settings, under Tool options")?;
        return Ok((vec!["--offline-db".into(), format!("{}/{BASE}", base_folder(host)?)], Some(at)));
    }
    Ok((if rules.osv.is_empty() { Vec::new() } else { vec!["--osv-url".into(), rules.osv.clone(), "--allow-private-osv-url".into()] }, None))
}

/// A report for people or other programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper { Html, Sarif, CycloneDx, Spdx }
impl Paper {
    pub const ALL: [Paper; 4] = [Paper::Html, Paper::Sarif, Paper::CycloneDx, Paper::Spdx];
    pub fn id(self) -> &'static str {
        match self { Self::Html => "html", Self::Sarif => "sarif", Self::CycloneDx => "cyclonedx", Self::Spdx => "spdx" }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Html => "Web page", Self::Sarif => "SARIF", Self::CycloneDx => "CycloneDX", Self::Spdx => "SPDX" }
    }
    fn ending(self) -> &'static str {
        match self { Self::Html => "html", Self::Sarif => "sarif", Self::CycloneDx => "cdx.json", Self::Spdx => "spdx.json" }
    }
    /// The name of its file: `tidepool-20261227-140509.sarif`.
    pub fn file(self, p: &Project, at_ms: u64) -> String {
        format!("{}-{}.{}", p.id, crate::patch::stamp(at_ms / 1000), self.ending())
    }
}
/// Has CVE Lite look at the project and write it down in this form. Nothing is saved, neither in the project nor by UanOps.
pub fn paper(host: &dyn Host, p: &Project, what: Paper, cancel: &Cancel) -> Result<String, String> {
    let bin = found(host, &CVE_LITE)?.ok_or("CVE Lite is not installed where this project is")?;
    let (asks, base) = source(host, &p.rules)?;
    let folder: String = files::ask(host, &Files::Temp)?;
    let form: Vec<String> = match what {
        Paper::Html => vec![format!("--report={folder}/page"), "--no-open".into()],
        Paper::Sarif => vec!["--sarif".into()],
        Paper::CycloneDx | Paper::Spdx => vec!["--sbom".into(), what.id().into()],
    };
    // Licences are looked up at npm.
    let run = Run::new([bin, p.path.clone()].into_iter().chain(form).chain(asks).chain(base.is_none().then(|| "--check-licenses".into()))).cwd(&folder).timeout(Duration::from_secs(180));
    let made = host.run(&run, cancel).and_then(|out| {
        let file = if what == Paper::Html { Some("page/index.html".to_string()) } else { files::ask::<Vec<String>>(host, &Files::Names { path: folder.clone() })?.into_iter().find(|n| n.ends_with(what.ending())) };
        // Its exit code says whether it found something, so the file is what counts.
        match (out.end, file.and_then(|f| host.read_file(&format!("{folder}/{f}")).ok())) {
            (End::Exited, Some(t)) if !t.trim().is_empty() => Ok(t),
            (End::TimedOut, _) => Err("CVE Lite gave no answer in 180 s".into()),
            (End::Cancelled, _) => Err("cancelled".into()),
            _ => Err(format!("CVE Lite made no report: {}", out.stderr.lines().chain(out.stdout.lines()).map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("no reason given"))),
        }
    });
    let _ = files::remove(host, &folder);
    made
}

/// Every part of the report of CVE Lite, and whether UanOps passes it on. A part that is not here is new: then a scan says that
/// something is missing, and `the_real_cve_lite_has_nothing_that_is_not_shown` fails until someone decides.
const PARTS: &[(&str, bool)] = &[
    ("complete", true), ("findings", true), ("diagnostics", true), ("warnings", true), ("skippedDependencies", true),
    ("overrideFindings", true), ("maintenanceFindings", true), ("earlyCveFindings", true), ("earlyCveCheck", true),
    // About the scan itself, or said again elsewhere. What was not read also makes it say that it is not complete.
    ("projectPath", false), ("coverageKeys", false), ("scannedUnits", false), ("mode", false), ("source", false), ("registry", false), ("packageCount", false), ("findingCount", false),
    ("status", false), ("suggestedFixCommands", false), ("gateReason", false), ("unevaluatedEpssCount", false), ("excludedDirectories", false), ("notes", false), ("unscannedFolders", false),
    ("cliVersion", false), ("scannedAt", false), ("effectiveOptions", false), ("multiFolder", false), ("folders", false), ("devFilteredFolders", false), ("units", false),
    ("pythonSuggestedFixCommands", false), ("notRushProjectFolders", false),
    // Mostly because packages are not installed, which UanOps says itself.
    ("skippedOverrideRules", false),
    // What the project's own settings for CVE Lite accept.
    ("acceptedFindings", false), ("acceptedFindingCount", false),
    // Never asked for.
    ("licenseFindings", false), ("licenseLimitedToDirectOnly", false),
];
/// What a newer CVE Lite found that this version of UanOps does not know of. Without this it would look as if nothing was found.
fn unknown(v: &Value) -> Vec<String> {
    let known = |k: &str| PARTS.iter().any(|(p, _)| *p == k);
    v.as_object().into_iter().flatten().filter(|(k, v)| !known(k) && v.as_array().is_some_and(|a| a.iter().any(Value::is_object)))
        .map(|(k, v)| format!("it reported something that this version of UanOps cannot show ({k}: {}). Look for a new version of UanOps", v.as_array().unwrap().len())).collect()
}

fn read_cve_lite(report: &str, said: &str) -> Result<Report, Miss> {
    if report.trim().is_empty() {
        let said = said.trim();
        // Only its own words make this a pass; silence does not.
        return Err(if said.to_lowercase().contains("no scannable packages") { Miss::Nothing } else {
            Miss::Failed(said.lines().find(|l| l.contains("rror")).or(said.lines().last()).unwrap_or("it gave no report and no reason").trim_start_matches("Error: ").to_string())
        });
    }
    let v: Value = serde_json::from_str(report).map_err(|e| Miss::Failed(format!("its report could not be read: {e}")))?;
    let (Some(complete), Some(findings)) = (v["complete"].as_bool(), v["findings"].as_array()) else {
        return Err(Miss::Failed(format!("this version is too old, {} is needed", CVE_LITE.version)));
    };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(text).collect::<Vec<_>>();
    let mut out = Report::default();
    if !complete {
        let skipped = v["skippedDependencies"].as_array().map_or(0, Vec::len);
        let mut why = list(&v["warnings"]);
        why.extend(v["diagnostics"].as_array().into_iter().flatten().filter_map(|d| text(&d["message"])));
        if skipped > 0 {
            why.push(format!("{skipped} packages skipped"));
        }
        out.gaps.push(if why.is_empty() { "not everything could be checked".into() } else { why.join("; ") });
    }
    if v["earlyCveCheck"]["ran"] == false {
        out.gaps.push(format!("CVEs that are not in OSV yet were not looked up: {}", text(&v["earlyCveCheck"]["reason"]).unwrap_or_else(|| "it gave no reason".into())));
    }
    out.gaps.extend(unknown(&v));
    let mut lost = 0;
    for f in findings {
        let Some(package) = text(&f["package"]) else { lost += 1; continue };
        let current = text(&f["version"]);
        let direct = f["relationship"] == "direct";
        let fixed = text(&f["validatedFirstFixedVersion"]).or_else(|| text(&f["firstFixedVersion"]));
        let up = &f["recommendedParentUpgrade"];
        let parent = text(&up["package"]).zip(text(&up["targetVersion"])).filter(|_| up["confidence"] == "verified");
        let epss = |id: &str| f["epssScores"].as_array().into_iter().flatten().find(|e| e["cve"] == id).and_then(|e| e["epss"].as_f64());
        let advisories: Vec<Advisory> = f["vulnerabilities"].as_array().into_iter().flatten().filter_map(|a| {
            let id = text(&a["id"])?;
            let cves: Vec<String> = std::iter::once(id.clone()).chain(list(&a["aliases"])).filter(|i| i.starts_with("CVE-")).collect();
            Some(Advisory {
                title: text(&a["summary"]).unwrap_or_else(|| id.clone()),
                severity: Severity::parse(a["severity"].as_str().or(f["severity"].as_str()).unwrap_or("")),
                url: Some(if id.starts_with("GHSA-") { format!("https://github.com/advisories/{id}") } else { format!("https://osv.dev/vulnerability/{id}") }),
                likely: cves.iter().filter_map(|c| epss(c)).map(|e| (e * 1000.0).round() as u16).max(),
                cves,
                seen_by: vec![CVE_LITE.name.into()],
                // What only other packages use is not in the project's own files anyway.
                used: f["usage"]["files"].as_array().filter(|_| direct).map(|a| a.iter().filter_map(text).collect()),
                early: false,
            })
        }).collect();
        if advisories.is_empty() {
            lost += 1;
            continue;
        }
        out.findings.push(Finding {
            severity: advisories.iter().map(|a| a.severity).max().unwrap(),
            breaking: matches!((&current, &fixed), (Some(c), Some(t)) if size(c, t) == Size::Major),
            fix: match (parent, fixed) {
                (_, None) => Fix::None,
                (_, to) if direct => Fix::Update { to },
                (Some((name, to)), _) => Fix::Parent { name, to },
                (None, to) => Fix::Override { to },
            },
            via: f["dependencyPaths"][0].as_array().map_or(Vec::new(), |p| p.iter().skip(1).filter_map(text).collect()),
            package, current, direct, advisories, holders: Vec::new(),
        });
    }
    let early = early(&v["earlyCveFindings"]);
    lost += v["earlyCveFindings"].as_array().map_or(0, Vec::len) - early.len();
    if lost > 0 {
        out.gaps.push(format!("{lost} of its findings could not be read. Look for a new version of UanOps"));
    }
    merge(&mut out.findings, early);
    for o in v["overrideFindings"].as_array().into_iter().flatten() {
        let (Some(rule), Some(package)) = (text(&o["ruleId"]), text(&o["package"]["name"])) else { continue };
        out.overrides.push(Hygiene {
            message: text(&o["message"]).unwrap_or_else(|| rule.clone()),
            severity: Severity::parse(o["severity"].as_str().unwrap_or("")),
            details: text(&o["details"]).unwrap_or_default(),
            url: text(&o["references"][0]),
            mend: mended(&Value::Array(vec![o.clone()]), "").pop().map(|m| m.how),
            rule, package, reinstall: false, evidence: None,
        });
    }
    out.overrides.extend(maintenance(&v["maintenanceFindings"]));
    Ok(out)
}
/// CVEs that are published but not in OSV yet, which CVE Lite lists by themselves.
fn early(all: &Value) -> Vec<Finding> {
    let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let mut out: Vec<Finding> = Vec::new();
    for e in all.as_array().into_iter().flatten() {
        let (Some(package), Some(cve)) = (text(&e["package"]["name"]), text(&e["cve"]).filter(|c| c.starts_with("CVE-"))) else { continue };
        let (current, fixed, direct) = (text(&e["package"]["version"]), text(&e["fixVersion"]), e["direct"] == true);
        // The summary can be cut off in the middle of a sentence.
        let title = text(&e["summary"]).map_or_else(|| cve.clone(), |s| if s.ends_with(['.', '!', '?', '…']) { s } else { s + "…" });
        let a = Advisory {
            title, severity: Severity::parse(e["severity"].as_str().unwrap_or("")), url: Some(format!("https://www.cve.org/CVERecord?id={cve}")),
            cves: vec![cve], seen_by: vec![CVE_LITE.name.into()], early: true, ..Advisory::default()
        };
        out.push(Finding {
            severity: a.severity, advisories: vec![a],
            breaking: e["majorUpgrade"] == true || matches!((&current, &fixed), (Some(c), Some(t)) if size(c, t) == Size::Major),
            fix: match fixed {
                None => Fix::None,
                to if direct => Fix::Update { to },
                to => Fix::Override { to },
            },
            via: e["paths"][0].as_array().map_or(Vec::new(), |p| p.iter().skip(1).filter_map(text).collect()),
            package, current, direct, holders: Vec::new(),
        });
    }
    out
}
fn maintenance(all: &Value) -> Vec<Hygiene> {
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let mut out = Vec::new();
    for m in all.as_array().into_iter().flatten() {
        let (Some(rule), Some(package)) = (text(&m["ruleId"]), text(&m["package"]["name"])) else { continue };
        let mut says = Vec::new();
        if let Some(d) = text(&m["deprecated"]["message"]) {
            says.push(format!("The makers of {package} no longer support it. They say: {d}"));
        }
        let held: Vec<&str> = m["drag"].as_array().into_iter().flatten().filter_map(|d| d["constrainedPackage"].as_str()).collect();
        if !held.is_empty() {
            says.push(format!("{package} holds back a fix for {}. A new major version of {package} accepts it.", held.join(", ")));
        }
        out.push(Hygiene {
            message: "Package that is given up, or holds back a fix".into(), severity: Severity::parse(m["severity"].as_str().unwrap_or("")), details: says.join(" "),
            url: Some(format!("https://www.npmjs.com/package/{package}")), mend: None, rule, package, reinstall: false, evidence: None,
        });
    }
    out
}

/// Adds what a tool found: a vulnerability that is listed already is only marked as seen by it too.
/// Only what was listed before counts: the same one in another version of the package stays a finding of its own.
pub fn merge(findings: &mut Vec<Finding>, more: Vec<Finding>) {
    let before = findings.len();
    for mut f in more {
        let known: Vec<Advisory> = std::mem::take(&mut f.advisories);
        for a in known {
            let mut met = false;
            for b in findings[..before].iter_mut().filter(|x| x.package == f.package).flat_map(|x| &mut x.advisories) {
                if a.same(b) {
                    met = true;
                    b.add(&a);
                }
            }
            if !met {
                f.advisories.push(a);
            }
        }
        if let Some(worst) = f.advisories.iter().map(|a| a.severity).max() {
            f.severity = worst;
            findings.push(f);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;
    use crate::store::TempDir;
    use serde_json::json;

    fn report() -> Value {
        json!({ "complete": true, "findings": [
            { "package": "vite", "version": "8.3.5", "severity": "critical", "relationship": "transitive", "firstFixedVersion": "8.3.7", "epssScores": [{ "cve": "CVE-1", "epss": 0.5947 }],
              "dependencyPaths": [["project", "vitest", "vite"]], "vulnerabilities": [{ "id": "GHSA-a", "aliases": ["CVE-1"], "summary": "RCE", "severity": "critical" }, { "id": "GHSA-b", "summary": "Slow", "severity": "medium" }] },
            { "package": "minimatch", "version": "10.2.6", "relationship": "transitive", "firstFixedVersion": "11.0.22", "recommendedParentUpgrade": { "package": "eslint", "targetVersion": "10.16.0", "confidence": "verified" }, "vulnerabilities": [{ "id": "MAL-1" }] }],
          "overrideFindings": [{ "ruleId": "OA008", "severity": "high", "package": { "name": "postcss" }, "message": "Not applied", "details": "d", "references": ["https://x/OA008.md"] }] })
    }

    #[test]
    fn a_cve_that_osv_does_not_have_yet_counts() {
        let one = |cve: &str, package: &str, version: &str, fix: Value, direct: bool| json!({ "cve": cve, "package": { "name": package, "version": version }, "severity": "high",
            "fixVersion": fix, "majorUpgrade": true, "direct": direct, "paths": [["project", "gull", package]], "summary": "Crafted mail can" });
        let v = json!({ "complete": true, "findings": [{ "package": "known", "version": "1.0.0", "relationship": "direct", "vulnerabilities": [{ "id": "GHSA-k", "aliases": ["CVE-9"], "summary": "Known", "severity": "low" }] }],
            "earlyCveFindings": [one("CVE-1", "dune", "1.0.0", json!("2.0.0"), true), one("CVE-2", "reef", "2.3.2", Value::Null, false), one("CVE-2", "reef", "4.0.4", Value::Null, false),
                one("CVE-3", "cove", "1.0.0", json!("2.0.0"), false), one("CVE-9", "known", "1.0.0", Value::Null, true), json!({ "cve": "odd" })] });
        let r = read_cve_lite(&v.to_string(), "").unwrap();
        let mut all = vec![];
        merge(&mut all, r.findings);
        let brief: Vec<_> = all.iter().map(|f| (f.package.as_str(), f.current.as_deref().unwrap(), f.advisories[0].early, f.advisories[0].number().unwrap())).collect();
        assert_eq!(brief, [("known", "1.0.0", false, "GHSA-k"), ("dune", "1.0.0", true, "CVE-1"), ("reef", "2.3.2", true, "CVE-2"), ("reef", "4.0.4", true, "CVE-2"), ("cove", "1.0.0", true, "CVE-3")]);
        assert_eq!((&all[1].fix, all[1].breaking, all[1].severity, all[1].advisories[0].title.as_str()), (&Fix::Update { to: Some("2.0.0".into()) }, true, Severity::High, "Crafted mail can…"));
        assert_eq!((&all[2].fix, all[2].via.join(">")), (&Fix::None, "gull>reef".into()));
        assert_eq!(all[4].fix, Fix::Override { to: Some("2.0.0".into()) });
        // Once the audit knows it too, it is no longer called new.
        let audit = Finding { advisories: vec![Advisory { cves: vec!["CVE-1".into()], seen_by: vec!["npm audit".into()], ..Default::default() }], ..all[1].clone() };
        let mut both = vec![audit];
        merge(&mut both, vec![all[1].clone()]);
        assert_eq!((both.len(), both[0].advisories[0].early, both[0].advisories[0].seen_by.len()), (1, false, 2));
    }
    #[test]
    fn a_report_is_read_and_joins_what_is_known() {
        let r = read_cve_lite(&report().to_string(), "").unwrap();
        assert_eq!((r.overrides[0].rule.as_str(), r.overrides[0].severity, r.gaps.len()), ("OA008", Severity::High, 0));
        assert_eq!((&r.findings[0].fix, r.findings[0].via.join(">")), (&Fix::Override { to: Some("8.3.7".into()) }, "vitest>vite".into()));
        assert_eq!(r.findings[1].fix, Fix::Parent { name: "eslint".into(), to: "10.16.0".into() });
        assert_eq!(r.findings[1].advisories[0].id(), Some("MAL-1"));
        let mut all = vec![Finding { package: "vite".into(), severity: Severity::High, current: None, fix: Fix::None, breaking: false, direct: true, via: vec![], holders: vec![],
            advisories: vec![Advisory { title: "RCE".into(), url: Some("https://github.com/advisories/GHSA-a".into()), seen_by: vec!["npm audit".into()], ..Default::default() }] }];
        merge(&mut all, r.findings);
        let brief: Vec<_> = all.iter().flat_map(|f| f.advisories.iter().map(move |a| (f.package.as_str(), f.severity, a.id().unwrap(), a.seen_by.join("+"), a.likely))).collect();
        assert_eq!(brief, [
            ("vite", Severity::High, "GHSA-a", "npm audit+CVE Lite".to_string(), Some(595)),
            ("vite", Severity::Moderate, "GHSA-b", "CVE Lite".into(), None),
            ("minimatch", Severity::Info, "MAL-1", "CVE Lite".into(), None),
        ]);
    }

    #[test]
    fn no_report_is_never_a_clean_one() {
        let miss = |out: &str, said: &str| read_cve_lite(out, said).unwrap_err();
        assert_eq!(miss("", "No scannable packages were found in package.json."), Miss::Nothing);
        assert_eq!(miss("", "Error: Failed to read package-lock.json"), Miss::Failed("Failed to read package-lock.json".into()));
        for (out, said) in [("", ""), ("{", ""), ("{}", ""), (r#"{"findings":[]}"#, "")] {
            assert!(matches!(miss(out, said), Miss::Failed(_)), "{out}");
        }
        assert_eq!(read_cve_lite(r#"{"complete":false,"findings":[],"skippedDependencies":[{}]}"#, "").unwrap().gaps, ["1 packages skipped"]);
        assert!(lost_connection(&read_cve_lite("", "Error: OSV batch query failed for https://api.osv.dev: fetch failed: .")));
        assert!(!lost_connection(&read_cve_lite("", "Error: Failed to read package-lock.json")));
    }

    #[test]
    fn tools_are_locked_to_what_was_tried() {
        for a in SCANNERS.iter().map(|s| s.about()).chain(GATES.iter().map(|g| g.about())) {
            let lock: Value = serde_json::from_str(a.lock).unwrap();
            let all = lock["packages"].as_object().unwrap();
            assert_eq!(all[""]["dependencies"], json!({ a.package: a.version }), "{}", a.name);
            let own = &all[&format!("node_modules/{}", a.package)];
            assert_eq!(own["version"], a.version);
            for (k, v) in all.iter().filter(|(k, _)| !k.is_empty()) {
                assert!(v["integrity"].as_str().is_some_and(|i| i.starts_with("sha512-")) && v["resolved"].as_str().is_some_and(|r| r.starts_with("https://registry.npmjs.org/")), "{k}");
            }
            // Either all it needs is in here, or in what it brings.
            assert!(own["hasShrinkwrap"] == true || own["dependencies"].as_object().unwrap().keys().all(|d| all.contains_key(&format!("node_modules/{d}"))));
        }
    }

    #[test]
    fn an_override_is_limited_to_what_its_packages_accept() {
        assert_eq!(limited(">=1.16.2", 1).as_deref(), Some(">=1.16.2 <2"));
        assert_eq!(limited("^7.1.0", 7).as_deref(), Some(">=7.1.0 <8"));
        assert_eq!(limited(">=7.1.1 <9", 7).as_deref(), Some(">=7.1.1 <8"));
        for (range, major) in [(">=8.0.0", 7), ("8.0.0", 7), (">=7 || >=9", 7), ("npm:other@1", 1), ("", 1)] {
            assert_eq!(limited(range, major), None, "{range}");
        }
        let says = |d: &str| highest(&json!({ "details": d }));
        assert_eq!(says("They disagree. Lower the override to stay within major 7, or raise the declaring package(s)."), Some(7));
        assert_eq!(says("Read without node_modules. Lower the override to stay within major 7."), None);
        assert_eq!(says("Something else."), None);
    }

    #[test]
    fn what_cve_lite_only_describes_gets_a_fix() {
        let tmp = TempDir::new();
        let app = tmp.0.join("app");
        std::fs::create_dir_all(app.join("node_modules")).unwrap();
        let put = |f: &str, v: Value| std::fs::write(app.join(f), v.to_string()).unwrap();
        put("package.json", json!({ "overrides": { "low": ">=2.0.0", "wide": ">=1.2.0", "gone": ">=3.0.0" } }));
        let lock = |low: &str| json!({ "lockfileVersion": 3, "packages": { "": {}, "node_modules/low": { "version": low }, "node_modules/wide": { "version": "1.2.0" } } });
        put("package-lock.json", lock("1.0.0"));
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": app, "port": 1, "category": "X" })).unwrap();
        let host = LocalHost::at(&tmp.0);
        let f = |rule: &str, package: &str, details: &str| json!({ "ruleId": rule, "package": { "name": package }, "location": { "jsonPath": format!("/overrides/{package}") }, "details": details });
        let mut all = json!([f("OA008", "low", ""), f("OA006", "low", ""), f("OA011", "wide", "Lower the override to stay within major 1, or"), f("OA008", "gone", ""), f("OA006", "wide", "")]);
        let of = |all: &Value| remedies(&host, &p, all).into_iter().map(|r| (r.rule, r.package, r.what)).collect::<Vec<_>>();
        let r = |rule: &str, package: &str, what| (rule.to_string(), package.to_string(), what);
        // "gone" is not in the lockfile, and nothing is known to be wrong with "wide" but its range.
        assert_eq!(of(&all), [r("OA008", "low", What::Apply), r("OA006", "low", What::Apply), r("OA011", "wide", What::Limit("/overrides/wide".into(), ">=1.2.0 <2".into()))]);
        // The lockfile is right and what is installed is not.
        put("package-lock.json", lock("2.1.0"));
        assert_eq!(of(&all)[..2], [r("OA008", "low", What::Reinstall), r("OA006", "low", What::Reinstall)]);
        put("node_modules/.package-lock.json", lock("2.1.0"));
        for (n, v) in [("low", "2.1.0"), ("wide", "1.2.0")] {
            std::fs::create_dir_all(app.join("node_modules").join(n)).unwrap();
            put(&format!("node_modules/{n}/package.json"), json!({ "name": n, "version": v }));
        }
        assert_eq!(of(&all)[0], r("OA008", "low", What::Unused), "nothing uses the old copy");
        all.as_array_mut().unwrap().push(json!({ "ruleId": "OA003", "package": { "name": "low" }, "fix": { "type": "rfc6902", "patch": [{ "op": "move", "from": "/overrides/low", "path": "/pnpm/overrides/low" }] } }));
        assert_eq!(of(&all)[0], r("OA008", "low", What::Move));
    }

    /// As CVE Lite reports overrides that are only about some versions, and pnpm follows them.
    #[test]
    fn an_override_for_some_versions_is_not_called_unapplied() {
        let tmp = TempDir::new();
        let app = tmp.0.join("app");
        std::fs::create_dir_all(app.join("node_modules/.pnpm")).unwrap();
        let put = |f: &str, t: &str| std::fs::write(app.join(f), t).unwrap();
        put("package.json", r#"{ "pnpm": { "overrides": { "net@^10": "11.0.10", "ver@<6.3.2": "^6.3.2", "old": ">=2.0.0", "a>net": "11.0.10" } } }"#);
        let lock = "lockfileVersion: '9.0'\n\npackages:\n\n  net@3.1.5:\n    resolution: {integrity: sha512-x}\n\n  net@11.0.10:\n    resolution: {integrity: sha512-x}\n\n  ver@6.3.2:\n    resolution: {integrity: sha512-x}\n\n  ver@7.8.6:\n    resolution: {integrity: sha512-x}\n\n  old@1.0.0:\n    resolution: {integrity: sha512-x}\n";
        put("pnpm-lock.yaml", lock);
        put("node_modules/.pnpm/lock.yaml", lock);
        let mut p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": app, "port": 1, "category": "X" })).unwrap();
        let host = LocalHost::at(&tmp.0);
        let f = |key: &str, package: &str, details: &str| json!({ "ruleId": "OA008", "package": { "name": package }, "location": { "jsonPath": format!("/pnpm/overrides/{key}") }, "details": details });
        let all = json!([f("net@^10", "net", "net 3.1.5 is below"), f("ver@<6.3.2", "ver", "ver 7.8.6 is above"), f("old", "old", "old 1.0.0 is below"), f("a>net", "net", "net 3.1.5 is below")]);
        let list: Vec<&Value> = all.as_array().unwrap().iter().collect();
        let e: Vec<Evidence> = evidence(&host, &p, &list).into_iter().map(Option::unwrap).collect();
        assert_eq!(e.iter().map(|e| (e.key.as_str(), e.to.as_str(), e.proven)).collect::<Vec<_>>(), [("net@^10", "11.0.10", true), ("ver@<6.3.2", "^6.3.2", true), ("old", ">=2.0.0", false), ("a>net", "11.0.10", false)]);
        let applied = |p: &Project| remedies(&host, p, &all).into_iter().filter(|r| r.what == What::Apply).map(|r| last(&r.at)).collect::<Vec<_>>();
        assert_eq!(applied(&p), ["old", "a>net"], "Fix leaves what works alone");
        p.path = "/nowhere".into();
        assert_eq!(evidence(&host, &p, &list), vec![None; 4]);
    }

    #[test]
    #[ignore = "installs from npm"]
    fn a_tool_is_updated_or_put_back() {
        let tmp = TempDir::new();
        let (host, go) = (LocalHost::at(&tmp.0), Cancel::default());
        for (tool, other) in [(&CVE_LITE, "1.49.0"), (&SAFE_CHAIN, "1.5.31")] {
            assert_eq!(version(&host, tool).unwrap(), None);
            install(&host, tool, &go).unwrap();
            update(&host, tool, other, &go).unwrap();
            assert_eq!(version(&host, tool).unwrap().as_deref(), Some(other));
            assert!(update(&host, tool, "999.0.0", &go).unwrap_err().ends_with("The old version is back."));
            assert_eq!(version(&host, tool).unwrap().as_deref(), Some(other));
            works(&host, tool, other, &go).unwrap();
            assert!(crate::packages::compare(&newer(&host, tool, other, &go).unwrap().to.unwrap(), other).is_gt());
            update(&host, tool, tool.version, &go).unwrap();
            assert_eq!(version(&host, tool).unwrap().as_deref(), Some(tool.version));
        }
        // Now with the real Safe Chain, which looks everything up first.
        update(&host, &CVE_LITE, "1.49.0", &go).unwrap();
        assert_eq!(version(&host, &CVE_LITE).unwrap().as_deref(), Some("1.49.0"));
    }

    #[test]
    fn a_newer_version_has_to_be_two_days_old() {
        // Far above every real version, so that none of them ever gets between.
        let day = |d: u32| format!("2026-12-{d:02}T00:00:00.000Z");
        let now = crate::notices::ms(&day(20)).unwrap();
        let v = json!({ "versions": { "91.50.0": {}, "91.51.0": {}, "91.52.0": { "deprecated": "broken" }, "91.53.0": {}, "92.0.0-beta.1": {} },
            "time": { "91.50.0": day(1), "91.51.0": day(10), "91.52.0": day(11), "91.53.0": day(19), "92.0.0-beta.1": day(2) } });
        let x = Soon { version: "91.53.0".into(), out_ms: crate::notices::ms(&day(19)).unwrap() };
        assert_eq!(x.from_ms(), crate::notices::ms(&day(21)).unwrap());
        let soon = Some(x);
        assert_eq!(pick(&v, &CVE_LITE, "1.49.0", now), Newer { to: Some("91.51.0".into()), soon: soon.clone() });
        assert_eq!(pick(&v, &CVE_LITE, "91.51.0", now), Newer { to: None, soon }, "what is too new is said, not hidden");
        assert_eq!(pick(&v, &CVE_LITE, "91.51.0", crate::notices::ms(&day(21)).unwrap()), Newer { to: Some("91.53.0".into()), soon: None });
        assert_eq!(pick(&v, &CVE_LITE, "91.53.0", now), Newer::default());
        assert_eq!(pick(&json!({}), &CVE_LITE, "1.49.0", now).to.as_deref(), Some(CVE_LITE.version), "the one this UanOps was tried with needs no wait");
    }

    #[test]
    fn a_tool_is_not_updated_to_known_malware() {
        let tmp = TempDir::new();
        let (host, go) = (LocalHost::at(&tmp.0), Cancel::default());
        let lock = json!({ "packages": { "": { "name": "uanops-tool" }, "node_modules/a": { "version": "1.0.0" }, "node_modules/a/node_modules/@b/c": { "version": "2.0.0" }, "node_modules/other": { "name": "real", "version": "3.0.0" } } });
        assert_eq!(cleared(&host, &lock, &go), Ok(()), "without Safe Chain there is no list to go by");
        let modules = std::path::PathBuf::from(folder(&host, &SAFE_CHAIN).unwrap()).join("node_modules");
        let list = modules.join("@aikidosec/safe-chain/src/scanning/malwareDatabase.js");
        for d in [modules.join(".bin"), list.parent().unwrap().into()] { std::fs::create_dir_all(d).unwrap(); }
        std::fs::write(modules.join("@aikidosec/safe-chain/package.json"), r#"{"type":"module"}"#).unwrap();
        let bin = modules.join(".bin").join(SAFE_CHAIN.bin);
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        assert!(std::process::Command::new("chmod").arg("+x").arg(&bin).status().unwrap().success());
        let knows = |bad: &str| std::fs::write(&list, format!("export const openMalwareDatabase = async () => ({{ isMalware: (n, v) => n + '@' + v === '{bad}' }})")).unwrap();
        knows("nothing@1.0.0");
        assert_eq!(cleared(&host, &lock, &go), Ok(()));
        for bad in ["@b/c@2.0.0", "real@3.0.0"] {
            knows(bad);
            assert!(cleared(&host, &lock, &go).unwrap_err().contains(&format!("known malware: {bad}")));
        }
        std::fs::write(&list, "throw new Error('no network')").unwrap();
        assert!(cleared(&host, &lock, &go).unwrap_err().contains("nothing was installed"), "a list that cannot be read is no all-clear");
    }

    #[test]
    fn it_runs_outside_the_project() {
        let tmp = TempDir::new();
        let at = |s: &str| tmp.0.join(s);
        std::fs::create_dir_all(at("app")).unwrap();
        let bin = at("tools/cve-lite/node_modules/.bin/cve-lite");
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": at("app"), "port": 1, "category": "X", "env": { "SECRET": "s" } })).unwrap();
        let host = LocalHost::at(&tmp.0);
        struct In<'a>(&'a LocalHost);
        impl Host for In<'_> {
            fn run(&self, run: &Run, c: &Cancel) -> Result<crate::host::Output, String> {
                assert!(!run.env.contains_key("SECRET"));
                self.0.run(run, c)
            }
            fn read_file(&self, p: &str) -> Result<String, String> { self.0.read_file(p) }
            fn is_dir(&self, p: &str) -> Result<bool, String> { self.0.is_dir(p) }
            fn files(&self, w: &Files) -> Result<Value, String> {
                // The person's own copy, if there is one here, is none of the test's business.
                if matches!(w, Files::Which { name } if name == CVE_LITE.bin) { Ok(Value::Null) } else { self.0.files(w) }
            }
            fn port_open(&self, p: u16) -> Result<bool, String> { self.0.port_open(p) }
            fn start(&self, s: &crate::host::Service) -> Result<crate::host::ServiceState, String> { self.0.start(s) }
            fn stop(&self, i: &str, g: Duration) -> Result<crate::host::Stopped, String> { self.0.stop(i, g) }
            fn services(&self) -> Result<Vec<crate::host::ServiceState>, String> { self.0.services() }
            fn log(&self, i: &str, m: u64) -> Result<String, String> { self.0.log(i, m) }
        }
        let host = In(&host);
        assert!(!installed(&host, &CVE_LITE).unwrap());
        assert_eq!(CveLite.scan(&host, &p, &Cancel::default()).unwrap_err(), Miss::NotInstalled);
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, format!("#!/bin/sh\necho chatter\n[ \"$1\" = '{}' ] || exit 9\necho '{}' > cve-lite-scan-1.json\nexit 1\n", at("app").display(), report())).unwrap();
        std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(installed(&host, &CVE_LITE).unwrap());
        assert_eq!(CveLite.scan(&host, &p, &Cancel::default()).unwrap().findings.len(), 2, "finding something is not a failure");
        assert_eq!(std::fs::read_dir(at("app")).unwrap().count(), 0, "it left something in the project");
    }

    #[test]
    fn choices_reach_the_tools() {
        use crate::packages::{Scan, scan_saved, scan_with};
        use crate::settings::{Change, change};
        use crate::store::{JsonStore, Store};
        let tmp = TempDir::new();
        let at = |s: &str| tmp.0.join(s);
        let bin = at("tools/cve-lite/node_modules/.bin/cve-lite");
        std::fs::create_dir_all(at("app")).unwrap();
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(at("app/package.json"), "{}").unwrap();
        // Writes down what it was asked, and leaves half a file behind when it is cut off.
        std::fs::write(&bin, format!(r#"#!/bin/sh
echo "$*" >> '{asked}'
if [ "$1" = advisories ]; then
  if [ -e '{cut}' ]; then touch "${{4%/*}}/.advisories.db.tmp-1-x"; echo 'Error: no space left'; exit 1; fi
  echo new > "$4"; exit
fi
case "$*" in *--sarif*) echo '{{"runs":[]}}' > a.sarif; exit 1;; esac
echo '{{"complete":true,"findings":[]}}' > cve-lite-scan-1.json
"#, asked = at("asked").display(), cut = at("cut").display())).unwrap();
        std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": at("app"), "port": 1, "category": "X" })).unwrap();
        let (host, store, go) = (LocalHost::at(&tmp.0), JsonStore::new(at("data")), Cancel::default());
        let asked = || std::fs::read_to_string(at("asked")).unwrap();
        let anew = || std::fs::write(at("asked"), "").unwrap();
        let set = |n: &str, v: &str| { change(&store, &Change::parse(n, v).unwrap()).unwrap(); };
        store.save_scan("app", &Scan { path: p.path.clone(), manager: "npm".into(), fingerprint: crate::packages::look(&host, &p.path).unwrap().0, tools: [("cve-lite".to_string(), Fared::Ran)].into(), ..Default::default() }).unwrap();
        let run = || scan_with(&host, &store, &p, "cve-lite", &go);

        assert_eq!((run().unwrap().base, asked().contains("--check-network"), asked().contains("offline")), (None, true, false));
        // Together they make it ask GitHub about every package.
        assert!(asked().contains("--check-maintenance") && asked().lines().all(|l| !(l.contains("--check-network") && l.contains("--check-maintenance"))), "{}", asked());
        anew();
        set("cve-lite-server", "https://osv.example.com/");
        assert_eq!(run().unwrap().server, "https://osv.example.com");
        assert_eq!(asked().matches("--osv-url https://osv.example.com --allow").count(), 2, "both ask there");

        set("cve-lite-offline", "on");
        assert!(run().unwrap_err().contains("Download database"), "it does not quietly ask online");
        assert_eq!(base(&host).unwrap(), None);
        update_base(&host, &go).unwrap();
        let first = base(&host).unwrap().unwrap();
        anew();
        let s = run().unwrap();
        assert_eq!((s.base, s.server.as_str()), (Some(first), ""));
        assert!(asked().contains("--offline-db") && !asked().contains("--check-network") && !asked().contains("osv.example"), "{}", asked());

        // One that fails leaves the old one, and nothing half.
        std::fs::write(at("cut"), "").unwrap();
        assert!(update_base(&host, &go).unwrap_err().contains("no space left"));
        assert_eq!(base(&host).unwrap(), Some(first));
        let left: Vec<_> = std::fs::read_dir(at("tools/cve-lite-database")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 2, "{left:?}");

        let e = equipped(&store, &p).unwrap();
        assert_eq!(paper(&host, &e, Paper::Sarif, &go).unwrap().trim(), r#"{"runs":[]}"#);
        assert!(paper(&host, &e, Paper::Spdx, &go).unwrap_err().contains("no report"));
        assert_eq!(std::fs::read_dir(at("app")).unwrap().count(), 1, "it left something in the project");
        // A saved scan from another source no longer holds.
        let used = scan_saved(&host, &store, &p, false, &go).unwrap();
        set("cve-lite-offline", "off");
        assert!(used.base.is_some() && scan_saved(&host, &store, &p, false, &go).unwrap().base.is_none());
        remove_base(&host).unwrap();
        assert_eq!(base(&host).unwrap(), None);

        assert_eq!(SafeChain.choices(&Rules::default()), []);
        set("safe-chain-age", "168h");
        set("safe-chain-no-wait", "@own/*, left-pad");
        let rules = equipped(&store, &p).unwrap().rules;
        assert_eq!(SafeChain.choices(&rules), [("SAFE_CHAIN_MINIMUM_PACKAGE_AGE_HOURS".to_string(), "168".to_string()), ("SAFE_CHAIN_MINIMUM_PACKAGE_AGE_EXCLUSIONS".into(), "@own/*,left-pad".into())]);
        assert!(SafeChain.stopped("Safe-chain: blocked 1 direct package download request(s) due to minimum package age:\n - next@16.9.0 (https://x)", &rules).unwrap().contains("168 hours"));
    }

    #[test]
    fn what_cve_lite_says_that_cannot_be_shown_is_never_silent() {
        let gaps = |more: &str| read_cve_lite(&format!(r#"{{"complete":true,"findings":[]{more}}}"#), "").unwrap().gaps;
        assert!(gaps("").is_empty() && gaps(r#","acceptedFindings":[{"package":"kelp"}],"newNumber":3,"newList":["a"],"newFindings":[]"#).is_empty());
        assert_eq!(gaps(r#","secretFindings":[{"file":"a"},{"file":"b"}]"#), ["it reported something that this version of UanOps cannot show (secretFindings: 2). Look for a new version of UanOps"]);
        assert_eq!(gaps(r#","earlyCveCheck":{"ran":false,"reason":"could not load the feed (fetch failed)"}"#), ["CVEs that are not in OSV yet were not looked up: could not load the feed (fetch failed)"]);
        assert_eq!(gaps(r#","earlyCveFindings":[{"name":"kelp","id":"CVE-2026-1"}]"#), ["1 of its findings could not be read. Look for a new version of UanOps"]);
        let odd = read_cve_lite(r#"{"complete":true,"findings":[{"name":"kelp"},{"package":"kelp","version":"1.0.0","vulnerabilities":[]}]}"#, "").unwrap();
        assert_eq!((odd.findings.len(), odd.gaps.len()), (0, 1), "{:?}", odd.gaps);
    }

    /// The newest one from npm that is old enough, on a project with something of every kind: all it reports has to be in what
    /// UanOps shows. `UANOPS_TEST_CVE_LITE=1.51.1` tries another version.
    #[test]
    #[ignore = "installs from npm and asks OSV"]
    fn the_real_cve_lite_has_nothing_that_is_not_shown() {
        let tmp = TempDir::new();
        let (host, go) = (LocalHost::at(&tmp.0), Cancel::default());
        let app = tmp.0.join("app");
        // Known for long, found early, given up, and an override that is lower than what is safe.
        let packages = [("lodash", "4.17.4"), ("postal-mime", "2.7.6"), ("picomatch", "4.0.4"), ("request", "2.88.2"), ("minimist", "1.2.0")];
        let wants: serde_json::Map<String, Value> = packages.iter().map(|(n, v)| (n.to_string(), json!(v))).collect();
        let mut locked = serde_json::Map::from_iter([(String::new(), json!({ "name": "a", "version": "1.0.0", "dependencies": wants }))]);
        for (n, v) in packages {
            locked.insert(format!("node_modules/{n}"), json!({ "version": v, "resolved": format!("https://registry.npmjs.org/{n}/-/{n}-{v}.tgz") }));
            std::fs::create_dir_all(app.join("node_modules").join(n)).unwrap();
            std::fs::write(app.join("node_modules").join(n).join("package.json"), json!({ "name": n, "version": v }).to_string()).unwrap();
        }
        std::fs::write(app.join("package.json"), json!({ "name": "a", "version": "1.0.0", "dependencies": wants, "overrides": { "minimist": "1.2.0", "nobody-uses-this": "1.0.0" } }).to_string()).unwrap();
        std::fs::write(app.join("package-lock.json"), json!({ "name": "a", "version": "1.0.0", "lockfileVersion": 3, "packages": locked }).to_string()).unwrap();
        install(&host, &CVE_LITE, &go).unwrap();
        let version = std::env::var("UANOPS_TEST_CVE_LITE").ok().or_else(|| newer(&host, &CVE_LITE, CVE_LITE.version, &go).unwrap().to).unwrap_or_else(|| CVE_LITE.version.into());
        if version != CVE_LITE.version {
            update(&host, &CVE_LITE, &version, &go).unwrap();
        }
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": app, "port": 1, "category": "X" })).unwrap();
        let shown = CveLite.scan(&host, &p, &go).unwrap();
        assert!(shown.gaps.is_empty(), "{:?}", shown.gaps);
        let bin = found(&host, &CVE_LITE).unwrap().unwrap();
        let ask = |more: &[&str]| -> Value {
            let argv = [bin.as_str(), &p.path, "--json"].iter().chain(more).map(|a| a.to_string()).collect();
            serde_json::from_str(&CveLite.report(&host, argv, &go).unwrap().0).unwrap()
        };
        let (all, given_up) = (ask(&["--check-overrides", "--usage", "--check-network"]), ask(&["--check-maintenance"]));
        for v in [&all, &given_up] {
            let new: Vec<&String> = v.as_object().unwrap().keys().filter(|k| !PARTS.iter().any(|(p, _)| p == k)).collect();
            assert!(new.is_empty(), "CVE Lite {version} reports {new:?}: show it, or say in PARTS why not");
        }
        let rows = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let is = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let has = |package: &str, version: &str, id: &str| shown.findings.iter().any(|f| f.package == package && f.current.as_deref() == Some(version)
            && f.advisories.iter().any(|a| a.cves.iter().any(|c| c == id) || a.url.as_deref().is_some_and(|u| u.ends_with(id))));
        let mut seen = 0;
        for f in rows(&all["findings"]) {
            for a in rows(&f["vulnerabilities"]) {
                assert!(has(&is(&f["package"]), &is(&f["version"]), &is(&a["id"])), "not shown: {} in {}", a["id"], f["package"]);
                seen += 1;
            }
        }
        for e in rows(&all["earlyCveFindings"]) {
            assert!(has(&is(&e["package"]["name"]), &is(&e["package"]["version"]), &is(&e["cve"])), "not shown: {} in {}", e["cve"], e["package"]["name"]);
        }
        let notes: Vec<Value> = [rows(&all["overrideFindings"]), rows(&given_up["maintenanceFindings"])].concat();
        for o in &notes {
            assert!(shown.overrides.iter().any(|h| o["ruleId"] == h.rule.as_str() && o["package"]["name"] == h.package.as_str()), "not shown: {} about {}", o["ruleId"], o["package"]["name"]);
        }
        // Early ones move to the other list once OSV has them, so they are asked for wherever they are. Older versions do not look for them.
        assert!(seen > 0 && (crate::packages::compare(&version, "1.51.0").is_lt() || shown.findings.iter().any(|f| f.package == "postal-mime")), "{seen}");
        assert!(!rows(&all["overrideFindings"]).is_empty() && notes.iter().any(|o| o["package"]["name"] == "request"), "{notes:?}");
    }

    /// The real one, on a database of half a gigabyte: `cargo test -- --ignored the_real_database`.
    #[test]
    #[ignore = "downloads 230 MB"]
    fn the_real_database_answers_without_osv() {
        let tmp = TempDir::new();
        let (host, go) = (LocalHost::at(&tmp.0), Cancel::default());
        std::fs::create_dir_all(tmp.0.join("app")).unwrap();
        std::fs::write(tmp.0.join("app/package.json"), r#"{"name":"a","version":"1.0.0","dependencies":{"lodash":"4.17.4"}}"#).unwrap();
        std::fs::write(tmp.0.join("app/package-lock.json"), r#"{"name":"a","version":"1.0.0","lockfileVersion":3,"packages":{"":{"name":"a","version":"1.0.0","dependencies":{"lodash":"4.17.4"}},"node_modules/lodash":{"version":"4.17.4","license":"MIT"}}}"#).unwrap();
        install(&host, &CVE_LITE, &go).unwrap();
        update_base(&host, &go).unwrap();
        let mut p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": tmp.0.join("app"), "port": 1, "category": "X" })).unwrap();
        p.rules.offline = true;
        let r = CveLite.scan(&host, &p, &go).unwrap();
        assert!(r.base.is_some() && r.findings.iter().any(|f| f.package == "lodash"));
        for w in Paper::ALL {
            assert!(paper(&host, &p, w, &go).unwrap().len() > 300, "{w:?}");
        }
        p.rules.offline = false;
        assert!(paper(&host, &p, Paper::Spdx, &go).unwrap().contains("MIT"), "with the licences the lockfile names");
    }

    #[test]
    fn one_tool_looks_again_by_itself() {
        use crate::packages::{Override, Scan, look, scan_with};
        use crate::store::{JsonStore, Store};
        let tmp = TempDir::new();
        let at = |s: &str| tmp.0.join(s);
        let bin = at("tools/cve-lite/node_modules/.bin/cve-lite");
        std::fs::create_dir_all(at("app")).unwrap();
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(at("app/package.json"), "{}").unwrap();
        let says = |script: String| {
            std::fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        };
        let p: Project = serde_json::from_value(json!({ "id": "app", "name": "A", "path": at("app"), "port": 1, "category": "X" })).unwrap();
        let (host, store) = (LocalHost::at(&tmp.0), JsonStore::new(at("data")));
        let seen = |package: &str, id: &str, by: &[&str]| Finding { package: package.into(), severity: Severity::High, current: None, fix: Fix::None, breaking: false, direct: true, via: vec![], holders: vec![],
            advisories: vec![Advisory { title: id.into(), url: Some(format!("https://github.com/advisories/{id}")), seen_by: by.iter().map(|b| b.to_string()).collect(), likely: Some(7), ..Default::default() }] };
        let force = |package: &str, quiet| Override { package: package.into(), version: "1".into(), quiet };
        let old = Scan { path: p.path.clone(), manager: "npm".into(), scanned_ms: 5, fingerprint: look(&host, &p.path).unwrap().0, problems: vec!["CVE Lite: fetch failed".into()],
            findings: vec![seen("gone", "GHSA-z", &["CVE Lite"]), seen("both", "GHSA-y", &["npm audit", "CVE Lite"]), seen("vite", "GHSA-a", &["npm audit"])],
            overrides: vec![force("gone", false), force("minimatch", true), force("vite", false)], tools: [("cve-lite".to_string(), Fared::Failed)].into(), ..Default::default() };
        store.save_scan("app", &old).unwrap();
        let run = || scan_with(&host, &store, &p, "cve-lite", &Cancel::default());

        says("echo 'Error: fetch refused' >&2; exit 1".into());
        assert_eq!(run().unwrap_err(), "CVE Lite: fetch refused");
        assert_eq!(store.load_scan("app").unwrap(), old, "a failure takes nothing away");

        says(format!("echo '{}' > cve-lite-scan-1.json", report()));
        let s = run().unwrap();
        let brief: Vec<_> = s.findings.iter().flat_map(|f| f.advisories.iter().map(move |a| (f.package.as_str(), a.id().unwrap(), a.seen_by.join("+"), a.likely))).collect();
        assert_eq!(brief, [("both", "GHSA-y", "npm audit".to_string(), None), ("vite", "GHSA-a", "npm audit+CVE Lite".into(), Some(595)), ("vite", "GHSA-b", "CVE Lite".into(), None), ("minimatch", "MAL-1", "CVE Lite".into(), None)]);
        assert_eq!((s.problems.len(), s.hygiene.len(), s.tools["cve-lite"], s.scanned_ms), (0, 1, Fared::Ran, 5));
        assert!(s.looked_ms("cve-lite") > 5);
        assert_eq!(s.overrides.iter().map(|o| o.quiet).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(store.load_scan("app").unwrap(), s);
        assert_eq!(run().unwrap().findings, s.findings, "the same again, not twice");

        crate::settings::change(&store, &crate::settings::Change::Tool("cve-lite".into(), false)).unwrap();
        assert!(run().unwrap_err().contains("off in Settings"));
    }

    #[test]
    fn why_safe_chain_stopped_an_install() {
        let said = |t: &str| SafeChain.stopped(t, &Rules::default());
        // As 1.5.32 prints them.
        assert_eq!(said("\u{2716} Safe-chain: Malicious changes detected:\n - safe-chain-test@0.0.1-security\n\n").unwrap(), "Safe Chain stopped the install because of malware: safe-chain-test@0.0.1-security");
        let both = "Safe-chain: blocked 1 malicious package downloads:\n - @x/bad@1.0.0 (https://registry.npmjs.org/bad.tgz)\n\nSafe-chain: Exiting without installing malicious packages.\n - not-this@1.0.0\n";
        assert!(said(both).unwrap().ends_with("malware: @x/bad@1.0.0"));
        assert!(said("Safe-chain: blocked 1 direct package download request(s) due to minimum package age:\n - next@16.9.0 (https://x)").unwrap().contains("48 hours: next@16.9.0"));
        assert!(said("npm error 403 403 Forbidden - blocked by safe-chain direct download minimum package age (minimatch@11.0.31) - GET https://registry.npmjs.org/minimatch/-/minimatch-11.0.31.tgz").unwrap().contains("48 hours: minimatch@11.0.31"));
        assert!(said("Failed to check for malicious packages: Error fetching NPM_MALWARE_LIST").unwrap().contains("let nothing through"));
        assert_eq!(said("npm error code ERESOLVE\n - some@1.0.0"), None);
    }
}
