//! The package scanner: what is outdated, what has a known vulnerability, and which overrides are in force. Read-only.
//! A tool that fails or runs out of time is reported as a problem, never as "nothing found".
use crate::events::note_vulnerable;
use crate::holders::{self, Holder};
use crate::managers;
use crate::parents;
use crate::stale::{self, Stale};
use crate::tools::{self, GATES, installed as installed_tool, Fared, Hygiene, Miss, SCANNERS, equipped, merge, scanner};
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Output, Run};
use crate::hosts::Hosts;
use crate::registry::Project;
use crate::status::parallel;
use crate::store::Store;
use crate::workspaces::{self, Ask};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Info,
    Low,
    Moderate,
    High,
    Critical,
}

impl Severity {
    pub(crate) fn parse(s: &str) -> Self {
        match s {
            "critical" => Self::Critical,
            "high" => Self::High,
            "moderate" | "medium" => Self::Moderate,
            "low" => Self::Low,
            _ => Self::Info,
        }
    }
    pub fn word(self) -> &'static str {
        ["info", "low", "moderate", "high", "critical"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Patch,
    Minor,
    Major,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outdated {
    pub name: String,
    /// None when it is not installed.
    pub current: Option<String>,
    pub latest: String,
    pub size: Size,
    pub dev: bool,
}

/// What removes a vulnerability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "by")]
pub enum Fix {
    /// Nothing newer is safe yet.
    None,
    /// Update the package itself; without a version, to the latest.
    Update { to: Option<String> },
    /// Update the direct dependency that brings it in.
    Parent { name: String, to: String },
    /// Force a version of a package the project does not depend on directly.
    Override { to: Option<String> },
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    pub title: String,
    pub severity: Severity,
    pub url: Option<String>,
    pub cves: Vec<String>,
    /// The tools that reported it.
    pub seen_by: Vec<String>,
    /// Chance in a thousand that it is attacked within 30 days (EPSS), when a tool knows it.
    pub likely: Option<u16>,
    /// The project's own files that import the package, when a tool looked. A guess from their text.
    #[serde(default)]
    pub used: Option<Vec<String>>,
    /// Published as a CVE, but not in the OSV database yet. The package manager's audit does not know it either.
    #[serde(default)]
    pub early: bool,
}
impl Advisory {
    /// `GHSA-…`, or what osv.dev calls it.
    pub fn id(&self) -> Option<&str> {
        self.url.as_deref().and_then(|u| u.rsplit('/').next().filter(|i| i.starts_with("GHSA-") || u.starts_with("https://osv.dev/vulnerability/")))
    }
    /// What to call it: its advisory, or else its CVE.
    pub fn number(&self) -> Option<&str> {
        self.id().or(self.cves.first().map(String::as_str))
    }
    pub fn same(&self, b: &Advisory) -> bool {
        self.id().is_some() && self.id() == b.id() || self.cves.iter().any(|c| b.cves.contains(c))
    }
    /// Takes over what another report of the same one adds.
    pub fn add(&mut self, b: &Advisory) {
        for (mine, theirs) in [(&mut self.cves, &b.cves), (&mut self.seen_by, &b.seen_by)] {
            for x in theirs {
                if !mine.contains(x) {
                    mine.push(x.clone());
                }
            }
        }
        self.likely = self.likely.max(b.likely);
        self.early &= b.early;
        self.used = self.used.take().or(b.used.clone());
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub package: String,
    pub severity: Severity,
    pub advisories: Vec<Advisory>,
    pub current: Option<String>,
    pub fix: Fix,
    /// The fix is a new major version.
    pub breaking: bool,
    pub direct: bool,
    /// The packages it comes in through.
    pub via: Vec<String>,
    /// What does not accept the fixed version.
    pub holders: Vec<Holder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Override {
    pub package: String,
    pub version: String,
    /// No vulnerability is reported for the package now. The override may be the reason, or may no longer be needed.
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub path: String,
    pub manager: String,
    pub scanned_ms: u64,
    pub expires_ms: u64,
    /// Of package.json and the lockfiles, so a change made outside UanOps is noticed.
    pub fingerprint: String,
    pub outdated: Vec<Outdated>,
    pub findings: Vec<Finding>,
    pub overrides: Vec<Override>,
    /// What tools say about the overrides, and how each tool fared, by its id.
    pub hygiene: Vec<Hygiene>,
    pub tools: BTreeMap<String, Fared>,
    /// Installed packages that are not what the lockfile says.
    pub stale: Vec<Stale>,
    /// Everything the lockfile names, and what package.json asks for.
    pub deps: Vec<Dep>,
    /// Parts that could not be checked. What is listed above is then incomplete.
    pub problems: Vec<String>,
    /// None of its packages is installed.
    #[serde(default)]
    pub bare: bool,
    /// Why its lint script cannot run.
    #[serde(default)]
    pub no_lint: Option<crate::lint::NoLint>,
    /// When a tool looked by itself, after the scan.
    #[serde(default)]
    pub looked: BTreeMap<String, u64>,
    /// When the database that CVE Lite went by was updated. None when it asked online.
    #[serde(default)]
    pub base: Option<u64>,
    /// The server CVE Lite asked, if not osv.dev.
    #[serde(default)]
    pub server: String,
    /// Updates that go to a version too new to install yet, and until when.
    #[serde(default)]
    pub late: Vec<crate::patch::Skipped>,
    /// What decided that: the gate and how long new versions wait. Asked again when it changes.
    #[serde(default)]
    pub patience: String,
    /// What the tools recorded of this scan, by id. Kept elsewhere.
    #[serde(skip)]
    pub records: Vec<(&'static str, String)>,
}
impl Scan {
    /// When this tool last looked at the project.
    pub fn looked_ms(&self, tool: &str) -> u64 {
        self.looked.get(tool).copied().unwrap_or(self.scanned_ms)
    }
    /// Why this tool gave no answer in the last scan.
    pub fn failed(&self, tool: &tools::About) -> Option<&str> {
        let says = || self.problems.iter().find(|e| e.strip_prefix(tool.name).is_some_and(|e| e.starts_with(": ")));
        (self.tools.get(tool.id) == Some(&Fared::Failed)).then(|| says().map_or("It gave no answer", String::as_str))
    }
    /// Each vulnerable package once, with the worst that is known about it. Some audits give a finding for every advisory.
    pub fn vulnerable(&self) -> BTreeMap<&str, Severity> {
        let mut out = BTreeMap::new();
        for f in &self.findings {
            let worst = out.entry(f.package.as_str()).or_insert(f.severity);
            *worst = f.severity.max(*worst);
        }
        out
    }
    /// How many packages one tool finds vulnerable.
    pub fn found_in(&self, name: &str) -> usize {
        self.found_by(name).map(|f| f.package.as_str()).collect::<BTreeSet<_>>().len()
    }
    /// What it said, without what others found.
    pub fn found_by<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Finding> {
        self.findings.iter().filter(move |f| f.advisories.iter().any(|a| a.seen_by.iter().any(|s| s == name)))
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub(crate) const HOUR: u64 = 3_600_000;
/// An incomplete scan is worth repeating sooner.
const SOON: u64 = 600_000;

// ---- versions ----

/// Numbers, and whether it is a release rather than a pre-release.
pub(crate) fn version(s: &str) -> ([u64; 3], bool) {
    let s = s.trim().trim_start_matches(['^', '~', '=', 'v', '>', '<', ' ']);
    let s = s.split('+').next().unwrap_or("");
    let (nums, pre) = s.split_once('-').map_or((s, false), |(n, _)| (n, true));
    let mut n = nums.split('.').map(|x| x.parse().unwrap_or(0));
    ([n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0)], !pre)
}
pub fn compare(a: &str, b: &str) -> Ordering {
    version(a).cmp(&version(b))
}
pub(crate) fn size(from: &str, to: &str) -> Size {
    let ([a, b, _], [x, y, _]) = (version(from).0, version(to).0);
    if x > a { Size::Major } else if x == a && y > b { Size::Minor } else { Size::Patch }
}

/// `>=1.0.0 <1.2.3 || 2.0.0`, as advisories write it: each part as its operator and version.
fn clauses(range: &str) -> impl Iterator<Item = Vec<(&str, &str)>> {
    range.split("||").map(|c| {
        let mut out = Vec::new();
        let mut op = "";
        for word in c.split_whitespace() {
            let at = word.find(|c: char| !"<>=".contains(c)).unwrap_or(word.len());
            if at > 0 {
                op = &word[..at];
            }
            if at < word.len() {
                out.push((op, &word[at..]));
                op = "";
            }
        }
        out
    })
}
fn in_clause(v: &str, clause: &[(&str, &str)]) -> bool {
    clause.iter().all(|(op, x)| {
        let o = compare(v, x);
        *x == "*" || match *op {
            ">=" => o.is_ge(),
            ">" => o.is_gt(),
            "<=" => o.is_le(),
            "<" => o.is_lt(),
            _ => o.is_eq(),
        }
    })
}
pub(crate) fn in_range(v: &str, range: &str) -> bool {
    clauses(range).any(|c| in_clause(v, &c))
}

/// The first safe version after `current`, read off the vulnerable range: the end of the part `current` is in.
fn after_range(current: Option<&str>, ranges: &[&str]) -> Option<String> {
    let mut ends: Vec<&str> = Vec::new();
    for c in ranges.iter().flat_map(|r| clauses(r)) {
        if current.is_none_or(|v| in_clause(v, &c)) {
            // Without an open end there is no telling which version is safe.
            ends.push(c.iter().find(|(op, _)| *op == "<").map(|(_, v)| *v)?);
        }
    }
    ends.into_iter().max_by(|a, b| compare(a, b)).map(String::from)
}

/// The lowest version named in `patched` that is newer than `current`.
fn patched(current: Option<&str>, patched: &str) -> Option<String> {
    let mut starts: Vec<&str> = clauses(patched).flatten().filter(|(op, _)| !op.starts_with('<')).map(|(_, v)| v).filter(|v| v.starts_with(|c: char| c.is_ascii_digit())).collect();
    starts.sort_by(|a, b| compare(a, b));
    starts.into_iter().find(|v| current.is_none_or(|c| compare(v, c).is_gt())).map(String::from)
}

// ---- reading tools ----

/// Tools print warnings around their JSON, and exit with an error code merely for finding something.
fn json_in(text: &str) -> Option<Value> {
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
    starts.filter(|i| text[*i..].starts_with(['{', '['])).find_map(|i| {
        serde_json::Deserializer::from_str(&text[i..]).into_iter::<Value>().next()?.ok()
    })
}

/// Has a package manager print something, in the project's folder.
pub(crate) fn printed(host: &dyn Host, p: &Project, argv: &[&str], cancel: &Cancel) -> Result<Output, String> {
    const LIMIT: u64 = 90;
    let name = argv[..2.min(argv.len())].join(" ");
    // With NODE_ENV=production around, npm would silently leave out every dev dependency.
    let mut run = Run::new(argv.iter().copied()).cwd(&p.path).timeout(Duration::from_secs(LIMIT));
    // An .npmrc may ask for a token that is set here.
    run.bare = !managers::settled(host, &p.path);
    if !run.bare {
        run.env = p.env.clone();
    }
    // cmd.exe would take a `node` that lies in the project for the real one.
    run = run.env("NoDefaultCurrentDirectoryInExePath", "1");
    // Corepack would wait for an answer before it gets the Yarn a project asks for.
    let out = host.run(&run.env("NODE_ENV", "development").env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"), cancel)?;
    match out.end {
        End::TimedOut => Err(format!("{name} gave no answer in {LIMIT} s")),
        End::Cancelled => Err("cancelled".into()),
        End::Exited => Ok(out),
    }
}
fn tool(host: &dyn Host, p: &Project, argv: &[&str], cancel: &Cancel) -> Result<Value, String> {
    let name = argv[..2.min(argv.len())].join(" ");
    let out = printed(host, p, argv, cancel)?;
    match json_in(&out.stdout) {
        Some(v) => match &v["error"] {
            // A package may be called `error`; its entry has versions, not a code.
            e if e["code"].is_string() || e["summary"].is_string() || e["message"].is_string() => {
                let why = ["summary", "message", "code"].iter().find_map(|k| e[k].as_str().filter(|s| !s.trim().is_empty())).unwrap_or("it failed without a reason");
                Err(format!("{name}: {}", why.lines().next().unwrap_or("failed")))
            }
            _ => Ok(v),
        },
        // Nothing outdated prints nothing at all.
        None if out.ok() && out.stdout.trim().is_empty() => Ok(Value::Object(Default::default())),
        None => {
            let line = [&out.stderr, &out.stdout].into_iter().flat_map(|t| t.lines()).map(str::trim).find(|l| !l.is_empty());
            Err(format!("{name}: {}", line.unwrap_or("it failed without a message")))
        }
    }
}

pub(crate) const LOCKS: [(&str, &str); 5] = [("pnpm-lock.yaml", "pnpm"), ("package-lock.json", "npm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun")];

/// A fingerprint of the dependency files, and the package manager: the one whose lockfile changed last.
pub(crate) fn look(host: &dyn Host, path: &str) -> Result<(String, Option<&'static str>), String> {
    let members: Vec<String> = files::ask(host, &Files::Members { path: path.into() }).map_err(|e| format!("could not read the dependency files: {e}"))?;
    let names = ["package.json", "pnpm-workspace.yaml"].into_iter().chain(LOCKS.iter().map(|l| l.0)).map(String::from).chain(members.iter().map(|m| format!("{m}/package.json"))).collect();
    let seen: Vec<(String, u64, String)> = files::ask(host, &Files::Look { folder: path.into(), names }).map_err(|e| format!("could not read the dependency files: {e}"))?;
    let (mut print, mut newest) = (String::new(), None::<(u64, &str)>);
    for (file, time, hash) in seen {
        print += &format!("{hash} {file}\n");
        if let Some((_, pm)) = LOCKS.iter().find(|l| l.0 == file)
            && newest.is_none_or(|(t, _)| time > t)
        {
            newest = Some((time, pm));
        }
    }
    if !print.contains(" package.json\n") {
        return Err("it has no package.json".into());
    }
    Ok((print, newest.map(|n| n.1)))
}

/// Without a lockfile: what package.json asks for, then npm.
fn declared_manager(pkg: &Value, print: &str) -> &'static str {
    let named = pkg["packageManager"].as_str().and_then(|m| m.split('@').next());
    ["pnpm", "yarn", "bun", "npm"].into_iter().find(|m| named == Some(m)).unwrap_or(if print.contains("pnpm-workspace.yaml") { "pnpm" } else { "npm" })
}

pub(crate) fn installed(host: &dyn Host, folder: &str) -> Option<String> {
    let v: Value = serde_json::from_str(&host.read_file(&format!("{folder}/package.json")).ok()?).ok()?;
    v["version"].as_str().map(String::from)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

// ---- parsing ----

fn parse_outdated(v: &Value, dev: &BTreeSet<String>) -> Vec<Outdated> {
    let mut out = Vec::new();
    for (name, info) in v.as_object().into_iter().flatten() {
        // Workspaces give a list, one entry for each place it is used.
        for e in info.as_array().map_or(std::slice::from_ref(info), Vec::as_slice) {
            let Some(latest) = text(&e["latest"]) else { continue };
            let (current, wanted) = (text(&e["current"]), text(&e["wanted"]));
            let Some(from) = current.as_ref().or(wanted.as_ref()) else { continue };
            // `latest` can be older than what is installed, for someone on a pre-release.
            if compare(&latest, from).is_gt() {
                out.push(Outdated { size: size(from, &latest), dev: dev.contains(name), name: name.clone(), current, latest });
                break;
            }
        }
    }
    out.sort_by(|a: &Outdated, b| a.name.cmp(&b.name));
    out
}

/// The `advisories` form, from pnpm. `dirs` are the folders of a workspace, which has a finding for each version in use.
fn parse_advisories(v: &Value, dirs: &[String]) -> Vec<Finding> {
    // A path begins with the package of the project it is in: `.` or `apps__web`.
    let ours = |p: &str| p == "." || dirs.iter().any(|d| d == p || d.replace('/', "__") == p);
    let mut out = Vec::new();
    for a in v["advisories"].as_object().into_iter().flat_map(|m| m.values()) {
        let Some(package) = text(&a["module_name"]) else { continue };
        let none = [Value::Null];
        let all = a["findings"].as_array().filter(|f| !f.is_empty()).map_or(&none[..], Vec::as_slice);
        for first in if dirs.is_empty() { &all[..1] } else { all } {
            let current = text(&first["version"]);
            let ways: Vec<Vec<String>> = first["paths"].as_array().into_iter().flatten().filter_map(Value::as_str)
                .map(|p| p.split('>').map(str::trim).enumerate().filter(|(i, p)| *i > 0 || !ours(p)).map(|(_, p)| p.to_string()).collect()).collect();
            let direct = if dirs.is_empty() { ways.first().is_none_or(|w| w.len() <= 1) } else { ways.iter().any(|w| w.len() <= 1) };
            let via = ways.into_iter().next().unwrap_or_else(|| vec![package.clone()]);
            let safe = patched(current.as_deref(), a["patched_versions"].as_str().unwrap_or(""));
            out.push(Finding {
                severity: Severity::parse(a["severity"].as_str().unwrap_or("")),
                advisories: vec![Advisory {
                    title: text(&a["title"]).unwrap_or_else(|| "Vulnerability".into()),
                    severity: Severity::parse(a["severity"].as_str().unwrap_or("")),
                    url: text(&a["url"]),
                    cves: a["cves"].as_array().into_iter().flatten().filter_map(text).collect(),
                    ..Default::default()
                }],
                breaking: matches!((&current, &safe), (Some(c), Some(s)) if size(c, s) == Size::Major),
                fix: match safe {
                    None => Fix::None,
                    to if direct => Fix::Update { to },
                    to => Fix::Override { to },
                },
                package: package.clone(), current, direct, via, holders: Vec::new(),
            });
        }
    }
    out
}

/// The `vulnerabilities` form, from npm. `version_of` reads the version in a folder below the project.
fn parse_vulnerabilities(v: &Value, version_of: &dyn Fn(&str) -> Option<String>) -> Vec<Finding> {
    let mut out = Vec::new();
    let all = &v["vulnerabilities"];
    for (package, i) in all.as_object().into_iter().flatten() {
        // The copy npm points at: the one at the top may be a different, safe version.
        let nodes = i["nodes"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let current = nodes.map(String::from).chain([format!("node_modules/{package}")]).find_map(|n| version_of(&n));
        let direct = i["isDirect"].as_bool().unwrap_or(false);
        let causes = i["via"].as_array().map_or(&[][..], Vec::as_slice);
        let advisories: Vec<&Value> = causes.iter().filter(|c| c.is_object()).collect();
        let through: Vec<String> = causes.iter().filter_map(text).collect();
        // npm repeats a problem for every package on the way to it. It is listed once, where it is.
        if advisories.is_empty() && !through.is_empty() && through.iter().all(|t| all[t].is_object()) {
            continue;
        }
        let ranges: Vec<&str> = advisories.iter().filter_map(|a| a["range"].as_str()).collect();
        let safe = after_range(current.as_deref(), &ranges);

        let offer = &i["fixAvailable"];
        let offered = offer["name"].as_str().zip(offer["version"].as_str());
        // npm also offers going back to a version from before the problem. That is not a fix.
        let forward = |name: &str, to: &str| {
            let have = if name == package { current.clone() } else { version_of(&format!("node_modules/{name}")) };
            have.is_none_or(|h| compare(to, &h).is_gt())
        };
        let major = offer["isSemVerMajor"].as_bool().unwrap_or(false);
        let fix = match offered {
            Some((name, to)) if forward(name, to) && name == package => Fix::Update { to: Some(to.into()) },
            Some((name, to)) if forward(name, to) && (direct || !major) => Fix::Parent { name: name.into(), to: to.into() },
            _ if direct && (offer.as_bool() == Some(true) || safe.is_some()) => Fix::Update { to: safe },
            _ if direct => Fix::None,
            _ if safe.is_some() || offer.as_bool() == Some(true) => Fix::Override { to: safe },
            _ => Fix::None,
        };
        let breaking = match &fix {
            Fix::None => false,
            Fix::Parent { .. } => major,
            Fix::Update { to } | Fix::Override { to } => matches!((&current, to), (Some(c), Some(t)) if size(c, t) == Size::Major),
        };
        out.push(Finding {
            package: package.clone(),
            severity: Severity::parse(i["severity"].as_str().unwrap_or("")),
            advisories: if advisories.is_empty() {
                vec![Advisory { title: format!("Uses a vulnerable {}", through.join(", ")), severity: Severity::parse(i["severity"].as_str().unwrap_or("")), ..Default::default() }]
            } else {
                advisories.iter().map(|a| Advisory {
                    title: text(&a["title"]).unwrap_or_else(|| "Vulnerability".into()),
                    severity: Severity::parse(a["severity"].as_str().or(i["severity"].as_str()).unwrap_or("")),
                    url: text(&a["url"]),
                    ..Default::default()
                }).collect()
            },
            // The packages that use it.
            via: i["effects"].as_array().into_iter().flatten().filter_map(text).collect(),
            current, fix, breaking, direct, holders: Vec::new(),
        });
    }
    out
}

/// The package an override is for, as this package manager writes it.
fn forced_package<'a>(manager: &str, key: &'a str) -> &'a str {
    if manager == "yarn" { managers::target(key) } else { override_target(key) }
}
/// `a>b@<2` forces `b`.
fn override_target(key: &str) -> &str {
    let last = key.char_indices().rfind(|(i, c)| *c == '>' && key[i + 1..].starts_with(|c: char| c == '@' || c.is_ascii_alphabetic()));
    let name = last.map_or(key, |(i, _)| &key[i + 1..]);
    name[1.min(name.len())..].find('@').map_or(name, |i| &name[..i + 1])
}

/// The `overrides:` block of pnpm-workspace.yaml, where newer pnpm keeps them.
pub(crate) fn yaml_overrides(text: &str) -> Vec<(String, String)> {
    let clean = |s: &str| s.trim().trim_matches(['"', '\'']).to_string();
    text.lines().skip_while(|l| l.trim_end() != "overrides:").skip(1)
        .take_while(|l| l.starts_with([' ', '\t']) || l.trim().is_empty() || l.starts_with('#'))
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| l.rsplit_once(": ").map(|(k, v)| (clean(k), clean(v)))).collect()
}

// ---- without an audit ----

/// Every version in a lockfile that has a known vulnerability. For Yarn and Bun, whose own audits differ from version to
/// version. Sends the names and versions to the npm registry, as those do.
fn audited(host: &dyn Host, p: &Project, all: &[managers::Entry], asks: &[Ask], cancel: &Cancel) -> Result<Vec<Finding>, String> {
    let mut versions: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for e in all.iter().filter(|e| e.public) {
        versions.entry(&e.name).or_default().insert(&e.version);
    }
    // Windows takes no command longer than 32,767 characters.
    let mut parts: Vec<(usize, BTreeMap<&str, &BTreeSet<&str>>)> = Vec::new();
    for (name, v) in &versions {
        let long = name.len() + 6 + v.iter().map(|v| v.len() + 5).sum::<usize>();
        match parts.last_mut().filter(|l| l.0 + long < 20_000) {
            Some(l) => { l.0 += long; l.1.insert(name, v); }
            None => parts.push((long, [(*name, v)].into())),
        }
    }
    let mut answers = serde_json::Map::new();
    for a in parallel(&parts, 3, |(_, ask)| advisories(host, &p.env, &serde_json::to_string(ask).unwrap(), cancel)) {
        if let Value::Object(a) = a? {
            answers.extend(a);
        }
    }
    let mut out = Vec::new();
    for (package, list) in &answers {
        let list = list.as_array().map_or(&[][..], Vec::as_slice);
        for v in versions.get(package.as_str()).into_iter().flatten() {
            let hit: Vec<&Value> = list.iter().filter(|a| in_range(v, &range_of(a))).collect();
            if hit.is_empty() {
                continue;
            }
            let ranges: Vec<String> = hit.iter().map(|a| range_of(a)).collect();
            let direct = asks.iter().any(|a| a.name == *package && a.got.as_deref() == Some(v));
            let safe = after_range(Some(v), &ranges.iter().map(String::as_str).collect::<Vec<_>>());
            out.push(Finding {
                package: package.clone(),
                severity: hit.iter().map(|a| Severity::parse(a["severity"].as_str().unwrap_or(""))).max().unwrap(),
                advisories: hit.iter().map(|a| Advisory {
                    title: text(&a["title"]).unwrap_or_else(|| "Vulnerability".into()),
                    severity: Severity::parse(a["severity"].as_str().unwrap_or("")),
                    url: text(&a["url"]),
                    seen_by: vec!["npm advisories".into()],
                    ..Default::default()
                }).collect(),
                current: Some(v.to_string()),
                breaking: false,
                fix: if direct { Fix::Update { to: safe } } else { Fix::Override { to: safe } },
                direct,
                via: Vec::new(),
                holders: Vec::new(),
            });
        }
    }
    // A range that ends with the last bad version does not name the first good one.
    let found = parallel(&out, 6, |f| match &f.fix {
        Fix::Update { to: None } | Fix::Override { to: None } => {
            let bad: Vec<String> = answers[&f.package].as_array().into_iter().flatten().map(range_of).collect();
            first_safe(host, p, &f.package, f.current.as_deref().unwrap_or_default(), &bad, cancel)
        }
        _ => None,
    });
    for (f, safe) in out.iter_mut().zip(found) {
        match &mut f.fix {
            Fix::Update { to } | Fix::Override { to } if to.is_none() => *to = safe,
            _ => {}
        }
        match &f.fix {
            Fix::Update { to: None } | Fix::Override { to: None } => f.fix = Fix::None,
            Fix::Update { to: Some(to) } | Fix::Override { to: Some(to) } => f.breaking = size(f.current.as_deref().unwrap_or_default(), to) == Size::Major,
            _ => {}
        }
    }
    Ok(out)
}
fn range_of(a: &Value) -> String {
    a["vulnerable_versions"].as_str().unwrap_or("*").to_string()
}
/// npm says how far a vulnerability goes, not where it ends: with `<=4.0.2` the first good version has to be looked up.
fn find_fixes(host: &dyn Host, p: &Project, audit: &Value, all: &mut [Finding], cancel: &Cancel) {
    let found = parallel(&*all, 6, |f| {
        let current = f.current.as_deref().filter(|_| f.fix == Fix::None || f.fix == Fix::Override { to: None })?;
        let bad: Vec<String> = audit["vulnerabilities"][&f.package]["via"].as_array()?.iter().filter_map(|a| text(&a["range"])).collect();
        if bad.is_empty() { None } else { first_safe(host, p, &f.package, current, &bad, cancel) }
    });
    for (f, to) in all.iter_mut().zip(found).filter(|(_, to)| to.is_some()) {
        f.breaking = matches!((&f.current, &to), (Some(c), Some(t)) if size(c, t) == Size::Major);
        f.fix = if f.direct { Fix::Update { to } } else { Fix::Override { to } };
    }
}

/// Finds what stands in the way of the fixes that would have to be forced. A step nobody promised to survive counts only.
fn find_holders(host: &dyn Host, p: &Project, (lock, manager): (&str, &str), asks: &[Ask], outdated: Option<&[Outdated]>, all: &mut [Finding], cancel: &Cancel) {
    let forced = |f: &Finding| match (&f.fix, &f.current) {
        (Fix::Override { to: Some(to) }, Some(c)) if holders::leap(c, to) => Some(((f.package.clone(), c.clone()), to.clone())),
        _ => None,
    };
    if !all.iter().any(|f| forced(f).is_some()) {
        return;
    }
    let needs = holders::needs(lock, manager);
    let asked: BTreeSet<(String, String)> = asks.iter().filter_map(|a| Some((a.name.clone(), a.got.clone()?))).collect();
    let found = parallel(&*all, 4, |f| forced(f).map_or(Vec::new(), |(copy, to)| holders::holders(&needs, &asked, &copy, &to, &|n| asked_range(host, p, n, cancel))));
    for (f, mut held) in all.iter_mut().zip(found) {
        for h in &mut held {
            h.newest = outdated.map(|o| o.iter().find(|o| o.name == h.through).map_or_else(|| h.through_version.clone(), |o| o.latest.clone()));
        }
        f.holders = held;
    }
}
/// Where packages are looked up. Lets the tests use a registry of their own.
pub(crate) fn registry() -> String {
    std::env::var("UANOPS_REGISTRY_URL").map_or("https://registry.npmjs.org".into(), |u| u.trim_end_matches('/').into())
}
/// What a published version asks for, from the npm registry.
fn asked_range(host: &dyn Host, p: &Project, n: &holders::Need, cancel: &Cancel) -> Option<String> {
    let url = format!("{}/{}/{}", registry(), n.by.0.replace('/', "%2f"), n.by.1);
    let mut run = Run::new(["curl", "-sS", "--fail", "--max-time", "20", &url]).timeout(Duration::from_secs(25));
    run.env = p.env.clone();
    let about = json_in(&host.run(&run, cancel).ok().filter(Output::ok)?.stdout)?;
    ["dependencies", "optionalDependencies", "peerDependencies"].iter().find_map(|s| text(&about[*s][&n.of.0]))
}

/// Every version of a package, from the npm registry.
fn releases(host: &dyn Host, p: &Project, package: &str, cancel: &Cancel) -> Option<Value> {
    let url = format!("{}/{}", registry(), package.replace('/', "%2f"));
    let mut run = Run::new(["curl", "-sS", "--fail", "--max-time", "20", "-H", "Accept: application/vnd.npm.install-v1+json", &url]).timeout(Duration::from_secs(25));
    run.env = p.env.clone();
    json_in(&host.run(&run, cancel).ok().filter(Output::ok)?.stdout)
}

/// Where an update of what the project asks for brings a fix along, takes that in place of an override. `forced` are the
/// packages that have an override already: those stay as they are whatever the parent asks for.
fn find_parents(host: &dyn Host, p: &Project, (lock, manager): (&str, &str), asks: &[Ask], forced: &BTreeSet<&str>, all: &mut [Finding], cancel: &Cancel) {
    let mut safe: BTreeMap<String, String> = BTreeMap::new();
    for f in all.iter().filter(|f| !forced.contains(f.package.as_str())) {
        if let Fix::Override { to: Some(to) } = &f.fix {
            let most = safe.entry(f.package.clone()).or_insert_with(|| to.clone());
            if compare(to, most).is_gt() {
                *most = to.clone();
            }
        }
    }
    // npm has worked it out itself.
    if safe.is_empty() || manager == "npm" {
        return;
    }
    let needs = holders::needs(lock, manager);
    let asked: BTreeSet<(String, String)> = asks.iter().filter_map(|a| Some((a.name.clone(), a.got.clone()?))).collect();
    let own: BTreeSet<String> = if manager == "pnpm" { BTreeSet::new() } else { managers::entries(lock).unwrap_or_default().into_iter().filter(|e| !e.public).map(|e| e.name).collect() };
    let mut parents: BTreeMap<(String, String), BTreeMap<String, String>> = BTreeMap::new();
    for (package, to) in &safe {
        // With more than one, all of them would have to be updated together.
        let above = parents::above(&needs, &asked, package, to);
        if let (1, Some(a)) = (above.len(), above.first()) && !p.holds.contains(&a.0) && asked.iter().filter(|x| x.0 == a.0).count() == 1 {
            parents.entry(a.clone()).or_default().insert(package.clone(), to.clone());
        }
    }
    let known: Mutex<BTreeMap<String, Option<Arc<parents::About>>>> = Mutex::default();
    // Names of packages that are not public stay here.
    let look = |name: &str| {
        if let Some(a) = known.lock().unwrap().get(name) {
            return a.clone();
        }
        let a = if own.contains(name) { None } else { releases(host, p, name, cancel).and_then(|v| parents::About::read(&v)).map(Arc::new) };
        known.lock().unwrap().insert(name.into(), a.clone());
        a
    };
    let found = parallel(&parents.into_iter().collect::<Vec<_>>(), 4, |(parent, bad)| {
        let (to, mut fine) = parents::raise(&needs, parent, bad, &look)?;
        let mut then: BTreeMap<String, String> = fine.iter().filter_map(|(n, v)| Some((n.clone(), v.clone()?))).collect();
        then.insert(parent.0.clone(), to.clone());
        let hit = vulnerable(host, p, &then, cancel).ok()?;
        fine.retain(|n, _| !hit.contains(n));
        (!hit.contains(&parent.0) && !fine.is_empty()).then(|| (parent.0.clone(), to, fine))
    });
    for (name, to, fine) in found.into_iter().flatten() {
        for f in all.iter_mut() {
            if fine.contains_key(&f.package) && matches!(f.fix, Fix::Override { .. }) {
                (f.fix, f.breaking) = (Fix::Parent { name: name.clone(), to: to.clone() }, false);
            } else if f.package == name && let Fix::Update { to: Some(own) } = &mut f.fix && compare(own, &to).is_lt() {
                // One update for all of it, not two versions to choose from.
                *own = to.clone();
            }
        }
    }
}

/// The lowest release after `current` that is in none of these ranges.
fn first_safe(host: &dyn Host, p: &Project, package: &str, current: &str, bad: &[String], cancel: &Cancel) -> Option<String> {
    let about = releases(host, p, package, cancel)?;
    let fine = |v: &str, about: &Value| !v.contains('-') && about["deprecated"].is_null() && compare(v, current).is_gt() && !bad.iter().any(|r| in_range(v, r));
    about["versions"].as_object()?.iter().filter(|(v, a)| fine(v, a)).map(|(v, _)| v.clone()).min_by(|a, b| compare(a, b))
}

// ---- what audits miss ----

/// What the npm registry knows about versions of packages, asked for as `{"name":["1.0.0"]}`.
pub(crate) fn advisories(host: &dyn Host, env: &BTreeMap<String, String>, ask: &str, cancel: &Cancel) -> Result<Value, String> {
    let url = &format!("{}/-/npm/v1/security/advisories/bulk", registry());
    let mut run = Run::new(["curl", "-sS", "--fail", "--max-time", "20", "-H", "Content-Type: application/json", "--data-raw", ask, url]).timeout(Duration::from_secs(25));
    run.env = env.clone();
    let out = host.run(&run, cancel)?;
    json_in(&out.stdout).filter(|_| out.ok()).ok_or_else(|| format!("npm advisories: {}", out.stderr.lines().next().unwrap_or("no answer")))
}

/// Which of these packages have a known vulnerability in the version given.
pub(crate) fn vulnerable(host: &dyn Host, p: &Project, versions: &BTreeMap<String, String>, cancel: &Cancel) -> Result<BTreeSet<String>, String> {
    let ask: BTreeMap<&String, [&String; 1]> = versions.iter().map(|(n, v)| (n, [v])).collect();
    let answer = advisories(host, &p.env, &serde_json::to_string(&ask).unwrap(), cancel)?;
    let hit = |n: &str, v: &str| answer[n].as_array().into_iter().flatten().any(|a| a["vulnerable_versions"].as_str().is_none_or(|r| in_range(v, r)));
    Ok(versions.iter().filter(|(n, v)| hit(n, v)).map(|(n, _)| n.clone()).collect())
}

/// Versions package.json pins or starts at that are vulnerable although the installed copy is fine or absent: a fresh
/// install would bring them in. Sends package names and versions to the npm registry, as `npm audit` does.
fn declared(host: &dyn Host, p: &Project, asks: &[Ask], known: &BTreeSet<String>, there: &dyn Fn(&Ask) -> Option<String>, cancel: &Cancel) -> Result<Vec<Finding>, String> {
    let low = |spec: &str| {
        let ([a, b, c], release) = version(spec);
        (release && spec.trim_start_matches(['^', '~', '>', '=', ' ']).starts_with(|c: char| c.is_ascii_digit())).then(|| format!("{a}.{b}.{c}"))
    };
    let mut lowest: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for a in asks.iter().filter(|a| !a.optional && !known.contains(&a.name)) {
        if let Some(v) = low(&a.range) {
            lowest.entry(&a.name).or_default().insert(v);
        }
    }
    if lowest.is_empty() {
        return Ok(Vec::new());
    }
    let answer = advisories(host, &p.env, &serde_json::to_string(&lowest).unwrap(), cancel)?;
    let mut found = Vec::new();
    for (package, list) in answer.as_object().into_iter().flatten() {
        // Packages of a workspace that ask for the same and have the same are one.
        let mut seen = BTreeSet::new();
        for (ask, low) in asks.iter().filter(|a| a.name == *package && !a.optional).filter_map(|a| Some((a, low(&a.range)?))) {
            let (spec, have) = (&ask.range, there(ask));
            if !seen.insert((spec, have.clone())) {
                continue;
            }
            let pinned = spec.trim().starts_with(|c: char| c.is_ascii_digit()) && !spec.contains(' ');
            for a in list.as_array().into_iter().flatten() {
                let range = a["vulnerable_versions"].as_str().unwrap_or("");
                // A range resolves to its newest version, which is safe if the installed one is; a pin does not move.
                if range.is_empty() || !in_range(&low, range) || (!pinned && have.as_ref().is_some_and(|h| !in_range(h, range))) {
                    continue;
                }
                let safe = after_range(Some(&low), &[range]);
                found.push(Finding {
                    package: package.clone(),
                    severity: Severity::parse(a["severity"].as_str().unwrap_or("")),
                    advisories: vec![Advisory {
                        title: format!("{} (package.json still allows it: {spec})", a["title"].as_str().unwrap_or("Vulnerability")),
                        severity: Severity::parse(a["severity"].as_str().unwrap_or("")),
                        url: text(&a["url"]),
                        seen_by: vec!["npm advisories".into()],
                        ..Default::default()
                    }],
                    current: Some(have.clone().unwrap_or_else(|| low.clone())),
                    breaking: safe.as_ref().is_some_and(|s| size(&low, s) == Size::Major),
                    fix: if safe.is_some() { Fix::Update { to: safe } } else { Fix::None },
                    direct: true,
                    via: Vec::new(),
                holders: Vec::new(),
                });
            }
        }
    }
    Ok(found)
}

// ---- a project ----

/// Err when the project has nothing to scan or cannot be reached; part failures are in `problems`.
/// Scanners in `off` are not run.
pub fn scan(host: &dyn Host, p: &Project, off: &BTreeSet<String>, cancel: &Cancel) -> Result<Scan, String> {
    if !host.is_dir(&p.path)? {
        return Err(format!("{} is not a folder", p.path));
    }
    let (fingerprint, locked) = look(host, &p.path)?;
    if locked.is_none() && let Some(top) = workspaces::above(host, &p.path) {
        return Err(format!("it is one package of the project in {top}: add that folder instead, and its packages are updated together"));
    }
    let members = workspaces::members(host, &p.path, &fingerprint)?;
    let pkg = &members[0].pkg;
    let no_lint = crate::lint::broken(host, &p.path, pkg).filter(|_| !p.checking.off.contains("Lint") && !p.checking.own.contains_key("Lint"));
    // Of a workspace, the folders of its packages.
    let dirs: Vec<String> = members.iter().skip(1).map(|m| m.dir.clone()).collect();
    let many = !dirs.is_empty();
    let manager = locked.unwrap_or_else(|| declared_manager(pkg, &fingerprint));
    let own = ["npm", "pnpm"].contains(&manager);
    let lock = if locked.is_some() { stale::lockfile(host, &p.path, manager) } else { Ok(String::new()) };
    let yaml = if fingerprint.contains(" pnpm-workspace.yaml\n") { host.read_file(&format!("{}/pnpm-workspace.yaml", p.path))? } else { String::new() };
    let asks = workspaces::asks(&members, &yaml, lock.as_deref().ok().filter(|_| locked.is_some()).map(|l| (l, manager)));
    let dev: BTreeSet<String> = asks.iter().filter(|a| a.dev && asks.iter().all(|b| b.name != a.name || b.dev)).map(|a| a.name.clone()).collect();
    let listed = lock.clone().and_then(|l| dependencies(&l, if locked.is_some() { manager } else { "" }, &asks, many));
    // Yarn and Bun have nothing to say about a project without a lockfile.
    let lock = lock.and_then(|l| if own || locked.is_some() { Ok(l) } else { Err(format!("it has no lockfile yet, so its packages could not be checked: run `{manager} install` once")) });

    let may = managers::may_ask(host, &p.path, manager);
    let lock = lock.and_then(|l| may.clone().map(|()| l));

    let outdated_args: &[&str] = if manager == "pnpm" && many { &["pnpm", "outdated", "-r", "--format", "json"] } else if manager == "pnpm" { &["pnpm", "outdated", "--format", "json"] } else { &["npm", "outdated", "--json"] };
    let (outdated, audit, reports) = std::thread::scope(|s| {
        let a = s.spawn(|| match &lock {
            _ if own => may.clone().and_then(|()| tool(host, p, outdated_args, cancel)).map(|v| {
                let all = parse_outdated(&v, &dev);
                // The tools name one version of a package, whichever others there are.
                if many { all.into_iter().filter(|o| asks.iter().any(|a| a.name == o.name)).map(|o| managers::behind(&o.name, &o.latest, &asks).unwrap_or(o)).collect() } else { all }
            }),
            Ok(lock) => managers::fits(host, p, manager, lock, cancel).and_then(|_| managers::outdated(host, p, manager, &asks, lock, cancel)),
            Err(e) => Err(e.clone()),
        });
        let more: Vec<_> = SCANNERS.iter().filter(|t| !off.contains(t.about().id)).map(|t| (t.about(), s.spawn(|| t.scan(host, p, cancel)))).collect();
        let audit = match &lock {
            _ if own => may.clone().and_then(|()| tool(host, p, &[manager, "audit", "--json"], cancel)).map(|v| {
                let mut f = parse_advisories(&v, &dirs);
                // npm judges the lockfile, which can differ from what is installed, or nothing is installed yet.
                let lock: Value = host.read_file(&format!("{}/package-lock.json", p.path)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                let mut own = parse_vulnerabilities(&v, &|folder| text(&lock["packages"][folder]["version"]).or_else(|| installed(host, &format!("{}/{folder}", p.path))));
                find_fixes(host, p, &v, &mut own, cancel);
                f.extend(own);
                f
            }),
            Ok(lock) => managers::entries(lock).and_then(|all| audited(host, p, &all, &asks, cancel)),
            Err(e) => Err(e.clone()),
        };
        (a.join().unwrap(), audit, more.into_iter().map(|(about, r)| (about, r.join().unwrap())).collect::<Vec<_>>())
    });
    let mut problems = Vec::new();
    let all_seen = outdated.is_ok();
    let outdated = outdated.unwrap_or_else(|e| { problems.push(e); Vec::new() });
    let audit = audit.map_err(|e| if !problems.contains(&e) { problems.push(e) }).ok();
    let deps_all = listed.unwrap_or_else(|e| { problems.push(e); Vec::new() });
    let audited = audit.is_some();
    let mut findings = audit.unwrap_or_default();
    findings.sort_by(|a, b| a.package.cmp(&b.package));
    let known = findings.iter().map(|f| f.package.clone()).collect();
    match declared(host, p, &asks, &known, &|a| a.got.clone().filter(|_| !own).or_else(|| workspaces::copy(host, &p.path, &a.dir, &a.name)), cancel) {
        Ok(f) => findings.extend(f),
        Err(e) => problems.push(e),
    }
    for a in findings.iter_mut().flat_map(|f| &mut f.advisories).filter(|a| a.seen_by.is_empty()) {
        a.seen_by.push(format!("{manager} audit"));
    }
    let (mut hygiene, mut tools, mut records, mut base) = (Vec::new(), BTreeMap::new(), Vec::new(), None);
    for (about, r) in reports {
        let fared = match r {
            Ok(r) => {
                merge(&mut findings, r.findings);
                hygiene.extend(r.overrides);
                base = base.or(r.base);
                records.push((about.id, r.record));
                problems.extend(r.gaps.iter().map(|g| format!("{}: {g}", about.name)));
                Fared::Ran
            }
            Err(Miss::Nothing) => Fared::Nothing,
            Err(Miss::NotInstalled) => Fared::NotInstalled,
            Err(Miss::Failed(e)) => {
                problems.push(format!("{}: {e}", about.name));
                Fared::Failed
            }
        };
        tools.insert(about.id.to_string(), fared);
    }
    let sections = match manager {
        "pnpm" => vec![&pkg["pnpm"]["overrides"]],
        "yarn" => vec![&pkg["resolutions"]],
        "bun" => vec![&pkg["overrides"], &pkg["resolutions"]],
        _ => vec![&pkg["overrides"]],
    };
    let mut forced: Vec<(String, String)> = sections.into_iter().filter_map(Value::as_object).flatten().filter_map(|(k, v)| Some((k.clone(), text(v)?))).collect();
    if manager == "pnpm" {
        forced.extend(yaml_overrides(&yaml));
    }
    let already = forced.iter().map(|(k, _)| forced_package(manager, k)).collect();
    find_parents(host, p, (lock.as_deref().unwrap_or_default(), manager), &asks, &already, &mut findings, cancel);
    find_holders(host, p, (lock.as_deref().unwrap_or_default(), manager), &asks, all_seen.then_some(&outdated[..]), &mut findings, cancel);
    tools.extend(SCANNERS.iter().filter(|t| off.contains(t.about().id)).map(|t| (t.about().id.to_string(), Fared::Off)));
    tools.extend(gates_there(host)?);
    let stale = if locked.is_some() { stale::stale(host, &p.path, manager).unwrap_or_else(|e| { problems.push(e); Vec::new() }) } else { Vec::new() };
    if cancel.is_set() {
        return Err("cancelled".into());
    }

    let overrides = forced.into_iter().map(|(package, version)| {
        let quiet = audited && !findings.iter().any(|f| f.package == forced_package(manager, &package));
        Override { package, version, quiet }
    }).collect();
    let now = now_ms();
    // Spread out, so projects scanned together do not all expire together.
    let spread = p.id.bytes().fold(now, |h, b| h.wrapping_mul(31).wrapping_add(b as u64)) % (HOUR / 4);
    // Without npm, each thing asked of it fails for the same reason.
    let mut told = BTreeSet::new();
    problems.retain(|p| told.insert(p.clone()));
    let expires_ms = now + if problems.is_empty() { HOUR + spread } else { SOON };
    Ok(Scan { path: p.path.clone(), manager: manager.into(), scanned_ms: now, expires_ms, fingerprint, outdated, findings, overrides, hygiene, tools, stale, deps: deps_all, problems, bare: stale::bare(host, &p.path), no_lint, base, server: server(&p.rules), looked: BTreeMap::new(), late: Vec::new(), patience: String::new(), records })
}

/// Finds out which updates are too new to install yet.
fn wait_for(host: &dyn Host, p: &Project, s: &mut Scan, cancel: &Cancel) -> Result<(), String> {
    s.late = crate::patch::waits(host, p, &s.manager, &updates(p, s), cancel);
    s.patience = patience(p, s);
    if cancel.is_set() { Err("cancelled".into()) } else { Ok(()) }
}
fn patience(p: &Project, s: &Scan) -> String {
    let there: Vec<&String> = p.gates.iter().filter(|g| s.tools.get(*g) == Some(&Fared::Ran)).collect();
    // Without a gate its choices change nothing.
    let gated = if there.is_empty() { String::new() } else { format!("{there:?} {:?} {:?}", p.rules.age_hours, p.rules.free) };
    if s.manager == "yarn" { format!("yarn {gated}") } else { gated }
}
/// What decides now which updates are too new, when the scan went by something else: then [`wait_again`] brings it up to date.
/// `p` is [`equipped`].
pub fn impatient(p: &Project, s: &Scan) -> Option<String> {
    Some(patience(p, s)).filter(|now| *now != s.patience)
}
/// Asks again which updates of the saved scan are too new, and nothing else. None when there is no scan of the project as it is now.
pub fn wait_again(host: &dyn Host, store: &dyn Store, p: &Project, cancel: &Cancel) -> Result<Option<Scan>, String> {
    let Some(mut s) = store.load_scan(&p.id).filter(|s| s.path == p.path) else { return Ok(None) };
    if look(host, &p.path)?.0 != s.fingerprint {
        return Ok(None);
    }
    s.tools.extend(gates_there(host)?);
    wait_for(host, &equipped(store, p)?, &mut s, cancel)?;
    // Another scan may have ended meanwhile.
    if store.load_scan(&p.id).is_none_or(|now| now.scanned_ms != s.scanned_ms) {
        return Ok(None);
    }
    store.save_scan(&p.id, &s)?;
    Ok(Some(s))
}

fn gates_there(host: &dyn Host) -> Result<Vec<(String, Fared)>, String> {
    GATES.iter().map(|g| Ok((g.about().id.to_string(), if installed_tool(host, g.about())? { Fared::Ran } else { Fared::NotInstalled }))).collect()
}

/// `asks` is what package.json names, or all of them in a workspace. Without a lockfile there is nothing more to tell.
fn dependencies(lock: &str, manager: &str, asks: &[Ask], many: bool) -> Result<Vec<Dep>, String> {
    let mut all = if manager.is_empty() { Vec::new() } else { stale::locked_in(lock, manager)? };
    let own: BTreeSet<(&str, &str)> = asks.iter().filter_map(|a| Some((a.name.as_str(), a.got.as_deref()?))).collect();
    all.retain(|(n, v)| !own.contains(&(n.as_str(), v.as_str())));
    let mut direct: Vec<Dep> = Vec::new();
    for a in asks {
        let same = |d: &&mut Dep| d.name == a.name && d.version == a.got && d.range.as_ref() == Some(&a.range) && d.dev == a.dev;
        let dir = many.then(|| a.dir.clone());
        match direct.iter_mut().find(same) {
            Some(d) => d.members.extend(dir),
            None => direct.push(Dep { name: a.name.clone(), version: a.got.clone(), range: Some(a.range.clone()), dev: a.dev, members: dir.into_iter().collect() }),
        }
    }
    direct.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(direct.into_iter().chain(all.into_iter().map(|(name, v)| Dep { name, version: Some(v), range: None, dev: false, members: Vec::new() })).collect())
}

/// The server CVE Lite asks, if any and not osv.dev.
fn server(rules: &tools::Rules) -> String {
    if rules.offline { String::new() } else { rules.osv.clone() }
}

/// The saved scan if it still holds, else a new one, which is saved.
pub fn scan_saved(host: &dyn Host, store: &dyn Store, p: &Project, force: bool, cancel: &Cancel) -> Result<Scan, String> {
    let settings = store.load_settings()?;
    // One made with a tool that is off now still lists what that found, and the other way around.
    let same_source = |s: &Scan| s.tools.get("cve-lite") != Some(&Fared::Ran) || (s.base.is_some(), &s.server) == (settings.rules.offline, &server(&settings.rules));
    let same_tools = |s: &Scan| same_source(s) && SCANNERS.iter().all(|t| settings.off.contains(t.about().id) == (s.tools.get(t.about().id) == Some(&Fared::Off)));
    if !force
        && let Some(mut s) = store.load_scan(&p.id).filter(|s| s.path == p.path && settings.is_fresh(s) && same_tools(s))
        && look(host, &p.path)?.0 == s.fingerprint
    {
        // An install by hand changes none of the files the fingerprint is of, nor does installing a tool.
        let old = (s.stale.clone(), s.bare, s.tools.clone());
        s.bare = stale::bare(host, &p.path);
        if let Ok(now) = stale::stale(host, &p.path, &s.manager) {
            s.stale = now;
        }
        s.tools.extend(gates_there(host)?);
        let p = &equipped(store, p)?;
        let asks = patience(p, &s) != s.patience;
        if asks {
            wait_for(host, p, &mut s, cancel)?;
        }
        if asks || old != (s.stale.clone(), s.bare, s.tools.clone()) {
            store.save_scan(&p.id, &s)?;
        }
        return Ok(s);
    }
    let old = store.load_scan(&p.id);
    let s = scan_quietly(host, store, p, cancel)?;
    if let Some(old) = old.filter(|o| o.path == s.path) {
        note_news(store, &p.id, &old, &s);
    }
    Ok(s)
}
/// Has one tool look at the project again, and puts what it finds in the saved scan in place of what it found before.
/// Without a scan of the project as it is now, everything is looked at, and `Scan::failed` says whether the tool did.
/// When only the tool was asked and it fails, what is known stays.
pub fn scan_with(host: &dyn Host, store: &dyn Store, p: &Project, id: &str, cancel: &Cancel) -> Result<Scan, String> {
    let tool = scanner(id).ok_or(format!("no scanner `{id}`; `tools list` shows the tools"))?;
    let name = tool.about().name;
    if store.load_settings()?.off.contains(id) {
        return Err(format!("{name} is off in Settings. Nothing was scanned."));
    }
    if !installed_tool(host, tool.about())? {
        return Err(format!("{name} is not installed where this project is. Nothing was scanned."));
    }
    if !host.is_dir(&p.path)? {
        return Err(format!("{} is not a folder", p.path));
    }
    let (fingerprint, locked) = look(host, &p.path)?;
    let old = match store.load_scan(&p.id) {
        Some(s) if s.path == p.path && s.fingerprint == fingerprint => s,
        _ => return scan_saved(host, store, p, true, cancel),
    };
    let (report, fared) = match tool.scan(host, &equipped(store, p)?, cancel) {
        Ok(r) => (r, Fared::Ran),
        Err(Miss::Nothing) => (Default::default(), Fared::Nothing),
        Err(Miss::NotInstalled) => return Err(format!("{name} is not installed where this project is. Nothing was scanned.")),
        Err(Miss::Failed(e)) => return Err(format!("{name}: {e}")),
    };
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let mut s = old.clone();
    let mine = format!("{name}: ");
    s.problems.retain(|e| !e.starts_with(&mine));
    let whole = s.problems.is_empty();
    s.problems.extend(report.gaps.iter().map(|g| format!("{mine}{g}")));
    forget(&mut s.findings, name);
    let known = s.findings.len();
    merge(&mut s.findings, report.findings);
    if s.findings.len() > known {
        let members = workspaces::members(host, &p.path, &fingerprint)?;
        let lock = if locked.is_some() { stale::lockfile(host, &p.path, &s.manager).unwrap_or_default() } else { String::new() };
        let yaml = if fingerprint.contains(" pnpm-workspace.yaml\n") { host.read_file(&format!("{}/pnpm-workspace.yaml", p.path))? } else { String::new() };
        let asks = workspaces::asks(&members, &yaml, locked.map(|m| (lock.as_str(), m)));
        find_holders(host, p, (&lock, &s.manager), &asks, whole.then_some(&s.outdated[..]), &mut s.findings[known..], cancel);
        wait_for(host, &equipped(store, p)?, &mut s, cancel)?;
    }
    let hit = |all: &[Finding], key: &str| all.iter().any(|f| f.package == forced_package(&old.manager, key));
    for o in &mut s.overrides {
        let (before, now) = (hit(&old.findings, &o.package), hit(&s.findings, &o.package));
        if before != now {
            o.quiet = !now && whole;
        }
    }
    s.hygiene = report.overrides;
    (s.base, s.server) = (report.base, server(&store.load_settings()?.rules));
    let _ = store.add_record(id, &p.id, &report.record);
    s.tools.insert(id.into(), fared);
    s.looked.insert(id.into(), now_ms());
    store.save_scan(&p.id, &s)?;
    note_news(store, &p.id, &old, &s);
    Ok(s)
}
/// Takes out what only this tool found, and its name from the rest.
fn forget(all: &mut Vec<Finding>, name: &str) {
    for f in all.iter_mut() {
        for a in f.advisories.iter_mut().filter(|a| a.seen_by.iter().any(|s| s == name)) {
            a.seen_by.retain(|s| s != name);
            // Only tools know this one.
            a.likely = None;
        }
        f.advisories.retain(|a| !a.seen_by.is_empty());
        f.severity = f.advisories.iter().map(|a| a.severity).max().unwrap_or(f.severity);
    }
    all.retain(|f| !f.advisories.is_empty());
}

/// After an update was put back: the vulnerabilities that come back with it are no news to anyone.
pub(crate) fn scan_quietly(host: &dyn Host, store: &dyn Store, p: &Project, cancel: &Cancel) -> Result<Scan, String> {
    let p = &equipped(store, p)?;
    let mut s = scan(host, p, &store.load_settings()?.off, cancel)?;
    wait_for(host, p, &mut s, cancel)?;
    store.save_scan(&p.id, &s)?;
    for (tool, lines) in std::mem::take(&mut s.records) {
        // The result counts, with or without a record of it.
        let _ = store.add_record(tool, &p.id, &lines);
    }
    Ok(s)
}

/// Notes vulnerabilities the last scan did not have. A tool that did not look then finds nothing new now.
fn note_news(store: &dyn Store, id: &str, old: &Scan, new: &Scan) {
    let ran = |s: &Scan| s.tools.iter().filter(|(_, f)| **f == Fared::Ran).map(|(t, _)| t.clone()).collect::<Vec<_>>();
    // Nor is what another source knows published just now.
    if !old.problems.is_empty() || ran(old) != ran(new) || (old.base.is_some(), &old.server) != (new.base.is_some(), &new.server) {
        return;
    }
    let known: BTreeSet<String> = problems([("", old)]).iter().map(Problem::key).collect();
    let fresh: Vec<Problem> = problems([("", new)]).into_iter().filter(|p| !known.contains(&p.key())).collect();
    if fresh.is_empty() {
        return;
    }
    let what = if fresh.len() == 1 { "1 new vulnerability".into() } else { format!("{} new vulnerabilities", fresh.len()) };
    let text = if old.fingerprint == new.fingerprint { format!("{what} published") } else { format!("{what} came with changed packages") };
    let detail: Vec<String> = fresh.iter().map(|p| format!("{} in {}: {}", p.advisory.severity.word(), p.package, p.title())).collect();
    note_vulnerable(store, id, fresh.iter().map(|p| p.advisory.severity).max(), &text, &detail.join("\n"));
}

/// Five at a time, telling `done` about each as it finishes.
pub fn scan_all(hosts: &Hosts, store: &dyn Store, projects: &[Project], force: bool, cancel: &Cancel, begun: &(dyn Fn(&Project) + Sync), done: &(dyn Fn(&Project, Result<Scan, String>) + Sync)) {
    parallel(projects, 5, |p| {
        if !cancel.is_set() {
            begun(p);
            done(p, hosts.get(&p.host).and_then(|h| scan_saved(h.as_ref(), store, p, force, cancel)));
        }
    });
}

// ---- what to do ----

/// One package to update in one project: everything known about it, merged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Update {
    pub project: String,
    pub package: String,
    pub from: Option<String>,
    /// None when no fixed version is known.
    pub to: Option<String>,
    pub size: Size,
    /// The worst of its vulnerabilities; None for a routine update.
    pub severity: Option<Severity>,
    pub titles: Vec<String>,
    pub fix: Option<Fix>,
    /// All the ways its copies are fixed: one can be asked for directly while another comes in through a parent.
    pub fixes: Vec<Fix>,
    pub held: bool,
    /// In a workspace, the folders of its packages that ask for an older version themselves.
    pub members: Vec<String>,
    /// What does not accept the fixed version: only forcing it is left, and that can break them.
    pub holders: Vec<Holder>,
}

pub fn updates(p: &Project, scan: &Scan) -> Vec<Update> {
    let mut out: BTreeMap<&str, Update> = BTreeMap::new();
    for f in &scan.findings {
        let u = out.entry(&f.package).or_insert_with(|| Update {
            project: p.id.clone(), package: f.package.clone(), from: f.current.clone(), to: None, size: Size::Patch, severity: None,
            titles: Vec::new(), fix: None, fixes: Vec::new(), held: p.holds.contains(&f.package), members: Vec::new(), holders: Vec::new(),
        });
        u.severity = u.severity.max(Some(f.severity));
        u.titles.extend(f.advisories.iter().map(|a| a.title.clone()));
        if f.fix != Fix::None && !u.fixes.contains(&f.fix) {
            u.fixes.push(f.fix.clone());
        }
        for h in &f.holders {
            if !u.holders.contains(h) {
                u.holders.push(h.clone());
            }
        }
        let to = match &f.fix {
            Fix::Update { to } | Fix::Override { to } => to.clone(),
            Fix::None | Fix::Parent { .. } => None,
        };
        // The version that fixes all of them is the highest one.
        let better = match (&u.to, &to) {
            (Some(a), Some(b)) => compare(b, a).is_gt(),
            (None, Some(_)) => true,
            _ => u.fix.as_ref().is_none_or(|x| *x == Fix::None),
        };
        if better {
            (u.to, u.fix) = (to, Some(f.fix.clone()));
        }
    }
    for o in &scan.outdated {
        let u = out.entry(&o.name).or_insert_with(|| Update {
            project: p.id.clone(), package: o.name.clone(), from: o.current.clone(), to: None, size: o.size, severity: None,
            titles: Vec::new(), fix: None, fixes: Vec::new(), held: p.holds.contains(&o.name), members: Vec::new(), holders: Vec::new(),
        });
        // The version that fixes a vulnerability is the smaller step; the latest is a routine update afterwards.
        if u.fix != Some(Fix::None) && u.to.is_none() {
            u.to = Some(o.latest.clone());
        }
    }
    let mut out: Vec<Update> = out.into_values().collect();
    for u in &mut out {
        // A newer parent brings the fix along, and nothing has to be forced.
        if !matches!(u.fix, Some(Fix::Override { .. })) || u.fixes.iter().any(|f| matches!(f, Fix::Parent { .. })) {
            u.holders.clear();
        }
        for d in scan.deps.iter().filter(|d| d.name == u.package && !d.members.is_empty()) {
            let old = |v: &String| u.to.as_ref().is_none_or(|t| compare(t, v).is_gt());
            if let Some(v) = d.version.as_ref().filter(|v| old(v)) {
                u.members.extend(d.members.iter().cloned());
                // Told of the one that is furthest behind, so that its step is not made to look smaller.
                if u.from.as_ref().is_none_or(|f| compare(v, f).is_lt()) {
                    u.from = Some(v.clone());
                }
            }
        }
        u.members.sort();
        u.members.dedup();
        if let (Some(a), Some(b)) = (&u.from, &u.to) {
            u.size = size(a, b);
        }
    }
    out.sort_by(|a, b| (b.severity, &a.package).cmp(&(a.severity, &b.package)));
    out
}

/// The packages of a workspace this is about: "In apps/web", "In 3 packages". Nothing in a project of one package.
pub fn within(members: &[String]) -> String {
    match members {
        [] => String::new(),
        [a] => format!("In {}", workspaces::place(a)),
        [a, b] => format!("In {} and {}", workspaces::place(a), workspaces::place(b)),
        all => format!("In {} packages", all.len()),
    }
}

/// One vulnerability, wherever it appears.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub package: String,
    pub advisory: Advisory,
    /// Ids of the projects that have it.
    pub projects: Vec<String>,
}
impl Problem {
    /// Without the package's name in front, as it is always shown beside it.
    pub fn title(&self) -> String {
        let t = &self.advisory.title;
        let rest = t.split_once(": ").filter(|(name, _)| name.eq_ignore_ascii_case(&self.package) || name.eq_ignore_ascii_case(&format!("{}.js", self.package)));
        match rest.and_then(|(_, r)| Some((r.chars().next()?, r))) {
            Some((first, r)) => first.to_uppercase().chain(r.chars().skip(1)).collect(),
            None => t.clone(),
        }
    }
    pub fn key(&self) -> String {
        format!("{} {}", self.package, self.advisory.url.as_ref().unwrap_or(&self.advisory.title))
    }
}

/// Worst first, then the most widespread.
pub fn problems<'a>(scans: impl IntoIterator<Item = (&'a str, &'a Scan)>) -> Vec<Problem> {
    let mut by: BTreeMap<String, Problem> = BTreeMap::new();
    for (project, scan) in scans {
        for (f, a) in scan.findings.iter().flat_map(|f| f.advisories.iter().map(move |a| (f, a))) {
            let new = Problem { package: f.package.clone(), advisory: a.clone(), projects: Vec::new() };
            let at = by.entry(new.key()).or_insert(new);
            // Tools word the same one differently; the plain title is the shorter one.
            if a.title.len() < at.advisory.title.len() {
                at.advisory.title = a.title.clone();
            }
            at.advisory.severity = at.advisory.severity.max(a.severity);
            at.advisory.add(a);
            if !at.projects.iter().any(|p| p == project) {
                at.projects.push(project.into());
            }
        }
    }
    let mut out: Vec<Problem> = by.into_values().collect();
    out.sort_by(|a, b| (b.advisory.severity, b.projects.len(), &a.package).cmp(&(a.advisory.severity, a.projects.len(), &b.package)));
    out
}

/// A package one project has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dep {
    pub name: String,
    /// As locked; None when there is no lockfile, or it is a folder.
    pub version: Option<String>,
    /// What package.json asks for; None when it only comes in through others.
    pub range: Option<String>,
    pub dev: bool,
    /// In a workspace, the folders of the packages that ask for it like this. Empty for the one at the top.
    #[serde(default)]
    pub members: Vec<String>,
}

/// Where a package is used, and in which versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Used {
    pub package: String,
    /// The worst known vulnerability of any copy.
    pub severity: Option<Severity>,
    pub uses: Vec<Use>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Use {
    pub project: String,
    pub version: Option<String>,
    pub range: Option<String>,
    pub dev: bool,
    pub members: Vec<String>,
    pub severity: Option<Severity>,
}
impl Used {
    /// How many projects have it; with `direct`, how many ask for it themselves.
    pub fn projects(&self, direct: bool) -> usize {
        self.uses.iter().filter(|u| !direct || u.range.is_some()).map(|u| &u.project).collect::<BTreeSet<_>>().len()
    }
    /// Newest first.
    pub fn versions(&self, direct: bool) -> Vec<&str> {
        let mut all: Vec<&str> = self.uses.iter().filter(|u| !direct || u.range.is_some()).filter_map(|u| u.version.as_deref()).collect();
        all.sort_by(|a, b| compare(b, a).then(b.cmp(a)));
        all.dedup();
        all
    }
}

/// Every package of every project; those most projects ask for first.
pub fn used<'a>(scans: impl IntoIterator<Item = (&'a str, &'a Scan)>) -> Vec<Used> {
    let mut by: BTreeMap<&str, Used> = BTreeMap::new();
    for (project, scan) in scans {
        for d in &scan.deps {
            let hits = || scan.findings.iter().filter(|f| f.package == d.name);
            let at = by.entry(&d.name).or_insert_with(|| Used { package: d.name.clone(), severity: None, uses: Vec::new() });
            at.severity = at.severity.max(hits().map(|f| f.severity).max());
            // Which copy is meant is not always known.
            let severity = hits().filter(|f| f.current.is_none() || f.current == d.version).map(|f| f.severity).max();
            at.uses.push(Use { project: project.into(), version: d.version.clone(), range: d.range.clone(), dev: d.dev, members: d.members.clone(), severity });
        }
    }
    let mut out: Vec<(usize, usize, Used)> = by.into_values().map(|u| (u.projects(true), u.projects(false), u)).collect();
    out.sort_by(|a, b| (b.0, b.1, &a.2.package).cmp(&(a.0, a.1, &b.2.package)));
    out.into_iter().map(|x| x.2).collect()
}

/// One package across projects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Group {
    pub package: String,
    /// The highest version any project would go to.
    pub to: Option<String>,
    pub size: Size,
    pub severity: Option<Severity>,
    pub updates: Vec<Update>,
}

impl Update {
    /// The version to go to, in words.
    pub fn aim(&self) -> &str {
        match (&self.to, &self.fix) {
            (Some(v), _) => v,
            (None, Some(Fix::Parent { .. })) => "through its parent",
            (None, Some(Fix::Update { .. } | Fix::Override { .. })) => "latest",
            _ => "no fix yet",
        }
    }
}
impl Update {
    /// "Held back by cheerio 1.2.0", when another package does not accept the fixed version.
    pub fn held_back(&self) -> Option<String> {
        holders::brief(&self.holders)
    }
    /// The whole reason, and what can be done.
    pub fn held_why(&self) -> Option<String> {
        holders::reason(&self.holders, &self.package, self.to.as_deref()?)
    }
}
impl Group {
    pub fn aim(&self) -> &str {
        self.to.as_deref().or_else(|| self.updates.iter().map(Update::aim).find(|a| *a != "no fix yet")).unwrap_or("no fix yet")
    }
}

/// Vulnerabilities first, worst first, then the packages most projects are behind on.
pub fn group(all: impl IntoIterator<Item = Update>) -> Vec<Group> {
    let mut by: BTreeMap<String, Vec<Update>> = BTreeMap::new();
    for u in all {
        by.entry(u.package.clone()).or_default().push(u);
    }
    let mut out: Vec<Group> = by.into_iter().map(|(package, updates)| Group {
        to: updates.iter().filter_map(|u| u.to.as_ref()).max_by(|a, b| compare(a, b)).cloned(),
        size: updates.iter().map(|u| u.size).max().unwrap(),
        severity: updates.iter().map(|u| u.severity).max().unwrap(),
        package, updates,
    }).collect();
    for g in &mut out {
        g.updates.sort_by_key(|u| std::cmp::Reverse(u.severity));
    }
    out.sort_by(|a, b| (b.severity, b.updates.len(), &a.package).cmp(&(a.severity, a.updates.len(), &b.package)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_and_ranges() {
        assert!(compare("1.10.0", "1.9.9").is_gt() && compare("2.0.0-beta.1", "2.0.0").is_lt() && compare("^1.2.3", "1.2.3").is_eq());
        assert_eq!([size("1.2.3", "2.0.0"), size("1.2.3", "1.3.0"), size("1.2.3", "1.2.9")], [Size::Major, Size::Minor, Size::Patch]);
        let r = ">=19.0.0 <19.0.1 || >=19.2.0 <=19.2.1 || 5.0.0";
        for (v, hit) in [("19.0.0", true), ("19.0.1", false), ("19.2.1", true), ("19.2.2", false), ("5.0.0", true), ("5.0.1", false)] {
            assert_eq!(in_range(v, r), hit, "{v}");
        }
        assert!(in_range("3.0.0", "*") && in_range("1.0.0", ">= 1.0.0 < 2.0.0"));
        assert_eq!(after_range(Some("8.1.0"), &["<7.3.8", ">=8.0.0 <8.2.5"]).as_deref(), Some("8.2.5"));
        assert_eq!(after_range(Some("1.0.0"), &["<2.0.0", "<=3.0.0"]), None, "one problem has no known end");
        assert_eq!(patched(Some("8.1.0"), ">=7.3.8 <8.0.0 || >=8.2.5").as_deref(), Some("8.2.5"));
        assert_eq!(patched(Some("1.0.0"), "<0.0.0"), None);
    }

    #[test]
    fn outdated_from_both_tools() {
        let dev = BTreeSet::from(["tailwindcss".to_string()]);
        let v = json!({
            "tailwindcss": { "current": "3.4.19", "wanted": "3.4.19", "latest": "4.3.1", "dependencyType": "devDependencies" },
            "react": [{ "current": "18.0.0", "wanted": "18.2.0", "latest": "18.2.0" }, { "current": "17.0.0", "latest": "18.2.0" }],
            "same": { "current": "1.0.0", "latest": "1.0.0" },
            "canary": { "current": "2.0.0-rc.1", "latest": "1.9.0" },
            "absent": { "wanted": "1.0.0", "latest": "1.1.0" }
        });
        let out: Vec<_> = parse_outdated(&v, &dev).into_iter().map(|o| (o.name, o.current, o.size, o.dev)).collect();
        assert_eq!(out, [
            ("absent".into(), None, Size::Minor, false),
            ("react".into(), Some("18.0.0".into()), Size::Minor, false),
            ("tailwindcss".into(), Some("3.4.19".into()), Size::Major, true),
        ]);
    }

    #[test]
    fn pnpm_advisories() {
        let a = |path: &str, version: &str, patched: &str| json!({ "module_name": "vite", "severity": "high", "title": "T", "cves": ["CVE-1"],
            "findings": [{ "version": version, "paths": [path] }], "patched_versions": patched });
        let v = json!({ "advisories": { "1": a(".>vitest>vite", "8.1.0", ">=8.2.5"), "2": a(".>vite", "7.0.0", ">=8.2.5"), "3": a(".>vite", "7.0.0", "<0.0.0") } });
        let f = parse_advisories(&v, &[]);
        assert_eq!((&f[0].fix, f[0].direct, f[0].breaking), (&Fix::Override { to: Some("8.2.5".into()) }, false, false));
        assert_eq!((f[0].via.join(">"), f[0].severity, f[0].advisories[0].cves.len()), ("vitest>vite".into(), Severity::High, 1));
        assert_eq!((&f[1].fix, f[1].direct, f[1].breaking), (&Fix::Update { to: Some("8.2.5".into()) }, true, true));
        assert_eq!(f[2].fix, Fix::None);

        // In a workspace each version counts, and the package it is in is not what brings it in.
        let v = json!({ "advisories": { "1": { "module_name": "qs", "severity": "high", "title": "T", "patched_versions": ">=6.7.3",
            "findings": [{ "version": "6.5.0", "paths": ["apps__web>express>qs"] }, { "version": "6.7.0", "paths": [".>express>qs", "packages__ui>qs"] }] } } });
        let f = parse_advisories(&v, &["apps/web".into(), "packages/ui".into()]);
        assert_eq!(f.iter().map(|f| (f.current.as_deref().unwrap(), f.direct, f.via.join(">"))).collect::<Vec<_>>(), [("6.5.0", false, "express>qs".to_string()), ("6.7.0", true, "express>qs".to_string())]);
    }

    #[test]
    fn npm_vulnerabilities() {
        let v = json!({ "vulnerabilities": {
            "cheerio": { "severity": "high", "isDirect": true, "via": [{ "title": "DoS", "range": ">=1.0.0-rc.1" }], "nodes": ["node_modules/cheerio"],
                "fixAvailable": { "name": "cheerio", "version": "0.22.0", "isSemVerMajor": true } },
            "repeat": { "severity": "high", "isDirect": true, "via": ["cheerio"], "nodes": [], "fixAvailable": false },
            "next": { "severity": "critical", "isDirect": true, "via": [{ "title": "RCE", "range": ">=16.0.0 <16.1.5", "url": "u" }], "nodes": ["node_modules/next"],
                "fixAvailable": { "name": "next", "version": "16.2.0", "isSemVerMajor": false } },
            "postcss": { "severity": "moderate", "isDirect": false, "via": [{ "title": "XSS", "range": "<8.5.10" }], "nodes": ["node_modules/next/node_modules/postcss"],
                "fixAvailable": { "name": "next", "version": "9.3.3", "isSemVerMajor": true } },
            "tar": { "severity": "low", "isDirect": false, "via": ["x"], "nodes": [], "fixAvailable": { "name": "next", "version": "16.2.0", "isSemVerMajor": false } }
        }});
        let have = |f: &str| match f { "node_modules/next/node_modules/postcss" => Some("8.4.31"), "node_modules/postcss" => Some("8.5.12"), "node_modules/next" => Some("16.0.3"), "node_modules/cheerio" => Some("1.1.0"), _ => None }.map(String::from);
        let f = parse_vulnerabilities(&v, &have);
        assert_eq!((&f[0].fix, f[0].advisories[0].title.as_str()), (&Fix::None, "DoS"), "going back a major is not a fix, and it must still be listed");
        assert_eq!((&f[1].fix, f[1].breaking), (&Fix::Update { to: Some("16.2.0".into()) }, false));
        assert_eq!((&f[2].fix, f[2].current.as_deref()), (&Fix::Override { to: Some("8.5.10".into()) }, Some("8.4.31")));
        assert_eq!(f[3].fix, Fix::Parent { name: "next".into(), to: "16.2.0".into() });
    }

    #[test]
    fn json_is_found_among_warnings() {
        assert_eq!(json_in(" WARN [x] {bad\n[old] note\n{\"a\":1}\ntrailing"), Some(json!({ "a": 1 })));
        assert_eq!(json_in("nothing"), None);
    }

    #[test]
    fn overrides_are_matched_by_the_package_they_force() {
        for (k, name) in [("undici", "undici"), ("next>postcss", "postcss"), ("@a/b@<2", "@a/b"), ("foo@>=1 <2", "foo"), ("x@1>@s/y@^2", "@s/y")] {
            assert_eq!(override_target(k), name);
        }
        let y = "packages:\n  - a\noverrides:\n  # why\n  '@a/b@<2': \">=2.0.1\"\n  tar: 7.5.1\n\nother: x\n";
        assert_eq!(yaml_overrides(y), [("@a/b@<2".into(), ">=2.0.1".into()), ("tar".to_string(), "7.5.1".to_string())]);
    }

    fn project(id: &str) -> Project {
        serde_json::from_value(json!({ "id": id, "name": id, "path": "/x", "port": 1, "category": "X", "holds": ["held"] })).unwrap()
    }

    #[test]
    fn one_problem_for_each_advisory_with_its_own_severity() {
        let v = json!({ "vulnerabilities": { "next": { "severity": "critical", "isDirect": true, "nodes": [], "range": "*", "fixAvailable": false, "via": [
            { "title": "RCE", "severity": "critical", "url": "https://github.com/advisories/GHSA-1", "range": "<2" },
            { "title": "Slow", "severity": "low", "url": "https://github.com/advisories/GHSA-2", "range": "<2" }] } } });
        let scan = |findings| Scan { late: vec![], patience: String::new(), base: None, server: String::new(), bare: false, no_lint: None, records: vec![], path: "/x".into(), manager: "npm".into(), scanned_ms: 0, expires_ms: 0, fingerprint: String::new(), overrides: vec![], hygiene: vec![], tools: BTreeMap::new(), looked: BTreeMap::new(), stale: vec![], deps: vec![], problems: vec![], findings, outdated: vec![] };
        let (a, mut b) = (scan(parse_vulnerabilities(&v, &|_| None)), scan(parse_vulnerabilities(&v, &|_| None)));
        b.findings[0].advisories.remove(0);
        b.findings[0].advisories[0].title = "Slow (package.json still allows it: ^1)".into();
        let out = problems([("b", &b), ("a", &a)]);
        let brief: Vec<_> = out.iter().map(|p| (p.advisory.title.as_str(), p.advisory.severity, p.advisory.id(), p.projects.join(" "))).collect();
        let titled = |package: &str, title: &str| Problem { package: package.into(), advisory: Advisory { title: title.into(), severity: Severity::Low, ..Default::default() }, projects: vec![] }.title();
        assert_eq!([titled("next", "Next.js: cache poisoning"), titled("vite", "Hono: x"), titled("a", "a: ")], ["Cache poisoning", "Hono: x", "a: "]);
        assert_eq!(brief, [("RCE", Severity::Critical, Some("GHSA-1"), "a".into()), ("Slow", Severity::Low, Some("GHSA-2"), "b a".to_string())]);
    }

    #[test]
    fn updates_merge_and_group() {
        let find = |package: &str, severity, fix| Finding { package: package.into(), severity, advisories: vec![Advisory { title: "T".into(), severity, ..Default::default() }], current: Some("1.0.0".into()), fix, breaking: false, direct: true, via: vec![], holders: vec![] };
        let old = |name: &str, latest: &str| Outdated { name: name.into(), current: Some("1.0.0".into()), latest: latest.into(), size: size("1.0.0", latest), dev: false };
        let to = |v: &str| Fix::Update { to: Some(v.into()) };
        let scan = Scan { late: vec![], patience: String::new(), base: None, server: String::new(), bare: false, no_lint: None, records: vec![], path: "/x".into(), manager: "npm".into(), scanned_ms: 0, expires_ms: 0, fingerprint: String::new(), overrides: vec![], hygiene: vec![], tools: BTreeMap::new(), looked: BTreeMap::new(), stale: vec![], deps: vec![], problems: vec![],
            findings: vec![find("a", Severity::High, to("1.0.5")), find("a", Severity::Critical, to("1.0.3")), find("stuck", Severity::Low, Fix::None)],
            outdated: vec![old("a", "1.2.0"), old("stuck", "1.1.0"), old("held", "2.0.0")] };
        let u = updates(&project("p"), &scan);
        let brief: Vec<_> = u.iter().map(|u| (u.package.as_str(), u.to.as_deref(), u.severity, u.size, u.held)).collect();
        assert_eq!(brief, [
            ("a", Some("1.0.5"), Some(Severity::Critical), Size::Patch, false),
            ("stuck", None, Some(Severity::Low), Size::Patch, false),
            ("held", Some("2.0.0"), None, Size::Major, true),
        ]);
        let g = group(u.into_iter().chain(updates(&project("q"), &Scan { findings: vec![], ..scan })));
        assert_eq!(g.iter().map(|g| (g.package.as_str(), g.updates.len())).collect::<Vec<_>>(), [("a", 2), ("stuck", 2), ("held", 2)]);
    }

    #[cfg(unix)]
    #[test]
    fn scans_are_saved_until_the_files_change_and_failures_are_told() {
        use crate::host::LocalHost;
        use crate::store::{JsonStore, TempDir};
        let (tmp, data) = (TempDir::new(), TempDir::new());
        // Stand-ins for the tools: no network, and each run leaves a mark.
        let fake = "#!/bin/sh\necho run >> \"$PWD/runs\"\ncase $1 in outdated) echo '{\"a\":{\"current\":\"1.0.0\",\"latest\":\"1.1.0\"}}'; exit 1;; *) echo 'ERR broken' >&2; exit 1;; esac\n";
        let bin = tmp.0.join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("npm"), fake).unwrap();
        std::fs::set_permissions(bin.join("npm"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        std::fs::write(tmp.0.join("package.json"), "{}").unwrap();
        struct Faked(LocalHost, String);
        impl Host for Faked {
            fn run(&self, r: &Run, c: &Cancel) -> Result<crate::host::Output, String> {
                let mut r = r.clone();
                if r.argv[0] == "npm" { r.argv[0] = format!("{}/npm", self.1); }
                self.0.run(&r, c)
            }
            fn read_file(&self, p: &str) -> Result<String, String> { self.0.read_file(p) }
            fn is_dir(&self, p: &str) -> Result<bool, String> { self.0.is_dir(p) }
            fn files(&self, w: &Files) -> Result<Value, String> { self.0.files(w) }
            fn port_open(&self, _: u16) -> Result<bool, String> { unreachable!() }
            fn start(&self, _: &crate::host::Service) -> Result<crate::host::ServiceState, String> { unreachable!() }
            fn stop(&self, _: &str, _: Duration) -> Result<crate::host::Stopped, String> { unreachable!() }
            fn services(&self) -> Result<Vec<crate::host::ServiceState>, String> { unreachable!() }
            fn log(&self, _: &str, _: u64) -> Result<String, String> { unreachable!() }
        }
        let host = Faked(LocalHost::new(), bin.to_str().unwrap().into());
        let store = JsonStore::new(&data.0);
        let mut p = project("odd/id");
        p.path = tmp.0.to_str().unwrap().into();
        let runs = || std::fs::read_to_string(tmp.0.join("runs")).unwrap().lines().count();
        let s = scan_saved(&host, &store, &p, false, &Cancel::default()).unwrap();
        assert_eq!((s.outdated.len(), s.problems.as_slice(), runs()), (1, &["npm audit: ERR broken".to_string()][..], 2));
        assert_eq!(scan_saved(&host, &store, &p, false, &Cancel::default()).unwrap(), s);
        assert_eq!(runs(), 2, "scanned again although nothing changed");
        std::fs::write(tmp.0.join("package.json"), "{ }").unwrap();
        scan_saved(&host, &store, &p, false, &Cancel::default()).unwrap();
        scan_saved(&host, &store, &p, true, &Cancel::default()).unwrap();
        assert_eq!(runs(), 6);
        let ask = || scan_saved(&host, &store, &p, false, &Cancel::default()).unwrap().tools["cve-lite"];
        assert_ne!(ask(), Fared::Off);
        let turn = |on| crate::settings::change(&store, &crate::settings::Change::Tool("cve-lite".into(), on)).unwrap();
        turn(false);
        assert_eq!((ask(), runs()), (Fared::Off, 8), "a tool that is off is not run, and what it found is not kept");
        assert_eq!((ask(), runs()), (Fared::Off, 8));
        turn(true);
        assert_ne!(ask(), Fared::Off);
        assert_eq!(runs(), 10);
    }

    #[test]
    fn who_uses_what() {
        let lock = r#"{"packages":{"":{"name":"me"},"node_modules/react":{"version":"19.2.0"},"node_modules/old/node_modules/react":{"version":"18.3.1"},"node_modules/old":{"version":"1.0.0"}}}"#;
        let ask = |dir: &str, name: &str, range: &str, got: Option<&str>| Ask { dir: dir.into(), name: name.into(), range: range.into(), catalog: None, dev: name == "tool", optional: false, got: got.map(String::from) };
        let scan = |deps, findings| Scan { late: vec![], patience: String::new(), base: None, server: String::new(), bare: false, no_lint: None, records: vec![], path: "/x".into(), manager: "npm".into(), scanned_ms: 0, expires_ms: 0, fingerprint: String::new(), overrides: vec![], hygiene: vec![], tools: BTreeMap::new(), looked: BTreeMap::new(), stale: vec![], deps, problems: vec![], findings, outdated: vec![] };
        let bad = Finding { package: "react".into(), severity: Severity::High, advisories: vec![], current: Some("18.3.1".into()), fix: Fix::None, breaking: false, direct: false, via: vec![], holders: vec![] };
        let a = scan(dependencies(lock, "npm", &[ask("", "react", "^19.0.0", Some("19.2.0")), ask("", "tool", "1", None)], false).unwrap(), vec![bad]);
        let b = scan(dependencies("", "", &[ask("", "react", "^17.0.0", None)], false).unwrap(), vec![]);
        let all = used([("a", &a), ("b", &b)]);
        assert_eq!(all.iter().map(|u| (u.package.as_str(), u.projects(true), u.projects(false))).collect::<Vec<_>>(), [("react", 2, 2), ("tool", 1, 1), ("old", 0, 1)]);
        assert_eq!((all[0].versions(true), all[0].versions(false), all[0].severity), (vec!["19.2.0"], vec!["19.2.0", "18.3.1"], Some(Severity::High)));
        assert_eq!(all[0].uses.iter().map(|u| u.severity).collect::<Vec<_>>(), [None, Some(Severity::High), None], "only the copy that has it");
        assert!(all[1].uses[0].dev);

        // A workspace: the same wish is one line, and an update names the packages it is for.
        let deps = dependencies(lock, "npm", &[ask("", "react", "^19.0.0", Some("19.2.0")), ask("apps/a", "react", "^18.0.0", Some("18.3.1")), ask("apps/b", "react", "^18.0.0", Some("18.3.1"))], true).unwrap();
        assert_eq!(deps.iter().map(|d| (d.name.as_str(), d.version.as_deref(), d.members.join(" "))).collect::<Vec<_>>(), [("react", Some("19.2.0"), String::new()), ("react", Some("18.3.1"), "apps/a apps/b".into()), ("old", Some("1.0.0"), String::new())]);
        let mut s = scan(deps, vec![]);
        s.outdated = vec![Outdated { name: "react".into(), current: Some("19.2.0".into()), latest: "19.2.0".into(), size: Size::Patch, dev: false }];
        let u = updates(&project("p"), &s);
        assert_eq!((u[0].from.as_deref(), u[0].size, u[0].members.join(" ")), (Some("18.3.1"), Size::Major, "apps/a apps/b".into()));
    }

    #[test]
    fn new_vulnerabilities_are_noted_and_known_ones_are_not() {
        let tmp = crate::store::TempDir::new();
        let d = crate::store::JsonStore::new(&tmp.0);
        let find = |url: &str| Finding { package: "next".into(), severity: Severity::Critical, current: None, fix: Fix::None, breaking: false, direct: true, via: vec![], holders: vec![],
            advisories: vec![Advisory { title: "next: Bad thing".into(), severity: Severity::Critical, url: Some(url.into()), cves: vec![], seen_by: vec![], used: None, early: false, likely: None }] };
        let scan = |findings, tool| Scan { late: vec![], patience: String::new(), base: None, server: String::new(), bare: false, no_lint: None, looked: BTreeMap::new(), records: vec![], path: "/x".into(), manager: "npm".into(), scanned_ms: 0, expires_ms: 0, fingerprint: "f".into(), overrides: vec![], hygiene: vec![], tools: [("cve-lite".to_string(), tool)].into(), stale: vec![], deps: vec![], problems: vec![], findings, outdated: vec![] };
        let old = scan(vec![find("u1")], Fared::Ran);
        note_news(&d, "a", &old, &old);
        note_news(&d, "a", &scan(vec![], Fared::NotInstalled), &old);
        assert!(d.events().is_empty(), "a tool that is new finds what was there before");
        note_news(&d, "a", &old, &scan(vec![find("u1"), find("u2")], Fared::Ran));
        let e = &d.events()[0];
        assert_eq!((e.text.as_str(), e.detail.as_str()), ("1 new vulnerability published", "critical in next: Bad thing"));
    }

    /// npm names no fix, because the only one there is does not fit what the project uses.
    #[cfg(unix)]
    #[test]
    fn a_fix_that_another_package_does_not_accept() {
        let tmp = crate::store::TempDir::new();
        let put = |name: &str, text: &str| {
            let at = tmp.0.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        };
        put("app/package.json", r#"{"dependencies":{"cheerio":"^1.2.0"}}"#);
        put("app/package-lock.json", r#"{"lockfileVersion":3,"packages":{"":{"dependencies":{"cheerio":"^1.2.0"}},"node_modules/cheerio":{"version":"1.2.0","dependencies":{"domutils":"^3.2.2"}},"node_modules/domutils":{"version":"3.2.2"}}}"#);
        put("bin/npm", r#"#!/bin/sh
case $1 in
audit) echo '{"vulnerabilities":{"domutils":{"severity":"high","isDirect":false,"nodes":["node_modules/domutils"],"effects":["cheerio"],"via":[{"title":"Slow","severity":"high","range":">=1.3.0 <=4.0.2"}],"fixAvailable":{"name":"cheerio","version":"0.22.0","isSemVerMajor":true}}}}';;
*) echo '{}';;
esac
"#);
        put("bin/curl", r#"#!/bin/sh
case "$*" in
*org/domutils) echo '{"versions":{"3.2.2":{},"4.0.2":{},"4.1.0-rc.1":{},"4.1.2":{},"4.1.0":{}}}';;
*) echo '{}';;
esac
"#);
        assert!(std::process::Command::new("chmod").arg("+x").args([tmp.0.join("bin/npm"), tmp.0.join("bin/curl")]).status().unwrap().success());
        let mut p = project("app");
        p.path = tmp.0.join("app").to_str().unwrap().into();
        p.env.insert("PATH".into(), format!("{}:{}", tmp.0.join("bin").display(), std::env::var("PATH").unwrap()));
        let off = SCANNERS.iter().map(|t| t.about().id.to_string()).collect();
        let scan = scan(&crate::host::LocalHost::at(tmp.0.join("host")), &p, &off, &Cancel::default()).unwrap();
        let u = &updates(&p, &scan)[0];
        assert_eq!((u.package.as_str(), u.aim(), u.size, &u.fix), ("domutils", "4.1.0", Size::Major, &Some(Fix::Override { to: Some("4.1.0".into()) })));
        assert_eq!(u.held_back().as_deref(), Some("Held back by cheerio 1.2.0"));
        assert!(u.held_why().unwrap().contains("There is no newer cheerio."), "{:?}", u.held_why());
        assert!(!crate::patch::suggested(u));
    }
}
