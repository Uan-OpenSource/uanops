//! Projects whose lint script cannot run, and setting up Biome for them. [`crate::patch::lint`] puts that inside the steps of an
//! update: checks before and after, then commit or undo.
use crate::host::files::{self, Files};
use crate::host::{Cancel, Host, Run};
use crate::hosts::Hosts;
use crate::packages::{HOUR, now_ms, version};
use crate::project::must;
use crate::registry::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

pub const BIOME: &str = "@biomejs/biome";
pub const CONFIG: &str = "biome.json";
const SHORT: Duration = Duration::from_secs(30);
/// Younger releases are left alone: tools that hold back new ones differ in how long.
const SETTLED: u64 = 7 * 24 * HOUR;
/// Places kept of one rule. All are counted.
const PLACES: usize = 200;

/// Why a project's lint script cannot run, whatever its code is like.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoLint {
    /// Next.js 16 took `next lint` out.
    NextLint,
    /// The script runs a tool that is not installed.
    Missing(String),
}
impl NoLint {
    pub fn why(&self) -> String {
        match self {
            NoLint::NextLint => "Its lint script runs \"next lint\", which Next.js 16 removed.".into(),
            NoLint::Missing(tool) => format!("Its lint script runs {tool}, which is not installed."),
        }
    }
}

fn installed(host: &dyn Host, path: &str, package: &str) -> Option<String> {
    let pkg: Value = serde_json::from_str(&host.read_file(&format!("{path}/node_modules/{package}/package.json")).ok()?).ok()?;
    pkg["version"].as_str().map(String::from)
}
fn asked<'a>(pkg: &'a Value, name: &str) -> Option<&'a str> {
    ["dependencies", "devDependencies", "optionalDependencies"].iter().find_map(|s| pkg[*s][name].as_str())
}
fn is_next(step: &str) -> bool {
    step.split_whitespace().take(2).eq(["next", "lint"])
}
/// The tool a step of the script runs, and its package.
fn tool(step: &str) -> Option<(&str, &str)> {
    let name = step.split_whitespace().next()?;
    [("eslint", "eslint"), ("biome", BIOME), ("oxlint", "oxlint")].into_iter().find(|t| t.0 == name)
}

pub fn broken(host: &dyn Host, path: &str, pkg: &Value) -> Option<NoLint> {
    let line = pkg["scripts"]["lint"].as_str()?;
    // Without its packages nothing can be told about them.
    if !host.is_dir(&format!("{path}/node_modules")).unwrap_or(false) {
        return None;
    }
    line.split("&&").map(str::trim).find_map(|step| {
        if is_next(step) {
            let v = installed(host, path, "next").or_else(|| asked(pkg, "next").map(String::from))?;
            return (version(&v).0[0] >= 16).then_some(NoLint::NextLint);
        }
        let (name, package) = tool(step)?;
        (asked(pkg, package).is_none() && installed(host, path, package).is_none()).then(|| NoLint::Missing(name.into()))
    })
}

/// What a script has Biome lint. None when it does not run it, an error when it does so in a way that is not understood.
fn aims(script: &str) -> Option<Result<Vec<String>, String>> {
    let step = script.split("&&").map(str::trim).find(|s| s.split_whitespace().next() == Some("biome"))?;
    let odd = || Err(format!("UanOps can show what Biome finds for a script like \"biome lint app\", but this one is \"{step}\"."));
    let words: Vec<&str> = step.split_whitespace().skip(1).collect();
    let Some((&"lint", rest)) = words.split_first() else { return Some(odd()) };
    let (flags, paths): (Vec<&str>, Vec<&str>) = rest.iter().partition(|w| w.starts_with('-'));
    // Never passed on: they change files.
    if !flags.iter().all(|f| ["--write", "--fix", "--unsafe"].contains(f)) || !paths.iter().all(|w| w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./@".contains(c))) {
        return Some(odd());
    }
    Some(Ok(if paths.is_empty() { vec![".".into()] } else { paths.into_iter().map(String::from).collect() }))
}
/// Whether this script is one that [`look`] can show the findings of.
pub fn is_biome(script: &str) -> bool {
    aims(script).is_some()
}

/// What Biome finds in a project that already has it, after making a rule a warning or turning it off if one is given.
/// None when its lint script does not run Biome.
pub fn look(host: &dyn Host, p: &Project, rule: Option<(&str, bool)>, cancel: &Cancel) -> Result<Option<Linted>, String> {
    let pkg: Value = serde_json::from_str(&host.read_file(&format!("{}/package.json", p.path))?).map_err(|e| format!("package.json: {e}"))?;
    let script = pkg["scripts"]["lint"].as_str().unwrap_or_default().to_string();
    let Some(targets) = aims(&script) else { return Ok(None) };
    let targets = targets?;
    let version = installed(host, &p.path, BIOME).ok_or("Biome is not installed in this folder. Install the project's packages first.")?;
    let file = format!("{}/{CONFIG}", p.path);
    let was = host.read_file(&file).ok();
    let mut l = Linted { version, config: was.clone().unwrap_or_default(), script, targets, ..Default::default() };
    if let Some((rule, off)) = rule {
        l.config = choose(&was.clone().ok_or(format!("it has no {CONFIG}"))?, rule, off)?;
        files::write(host, file.clone(), &l.config)?;
    }
    match report(host, p, &l, cancel) {
        Ok(rules) => Ok(Some(Linted { rules, ..l })),
        Err(e) => {
            if let (Some(_), Some(was)) = (rule, was) {
                files::write(host, file, &was)?;
            }
            Err(e)
        }
    }
}

/// Settings for Biome that other projects already use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Style {
    pub projects: Vec<String>,
    pub text: String,
}
/// The settings of other projects, those that most of them share first. Only ones that make sense outside their own folder.
pub fn styles(hosts: &Hosts, all: &[Project], but: &str) -> Vec<Style> {
    let found = crate::status::parallel(all, 5, |p| {
        let text = hosts.get(&p.host).ok().filter(|_| p.id != but)?.read_file(&format!("{}/{CONFIG}", p.path)).ok()?;
        Some((p.name.clone(), plain(&text)?, text))
    });
    let mut out: Vec<(Value, Style)> = Vec::new();
    for (name, what, text) in found.into_iter().flatten() {
        match out.iter_mut().find(|o| o.0 == what) {
            Some((_, s)) => s.projects.push(name),
            None => out.push((what, Style { projects: vec![name], text })),
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.1.projects.len()));
    out.into_iter().map(|o| o.1).take(3).collect()
}
/// What the settings say, without what differs by version or is filled in for each project. None for ones tied to their folder.
fn plain(text: &str) -> Option<Value> {
    let mut v: Value = serde_json::from_str(text).ok()?;
    let all = v.as_object_mut()?;
    if ["extends", "plugins", "overrides", "root"].iter().any(|k| all.contains_key(*k)) || !v["files"]["includes"].is_null() || v["linter"]["enabled"] == json!(false) {
        return None;
    }
    let all = v.as_object_mut()?;
    all.remove("$schema");
    all.remove("css");
    if let Some(vcs) = all.get_mut("vcs").and_then(Value::as_object_mut) {
        vcs.remove("useIgnoreFile");
    }
    Some(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level { Info, Warning, Error }

/// What one rule found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// Such as `suspicious/noArrayIndexKey`; without a slash when it is no rule, such as `parse`.
    pub name: String,
    pub level: Level,
    pub says: String,
    pub count: usize,
    /// File and line, the first of them.
    pub places: Vec<(String, u32)>,
}
impl Rule {
    /// Whether the settings can make it a warning or turn it off.
    pub fn is_choice(&self) -> bool {
        self.name.matches('/').count() == 1
    }
    pub fn url(&self) -> Option<String> {
        let name = self.name.split_once('/')?.1;
        let mut kebab = String::new();
        for c in name.chars().filter(char::is_ascii_alphanumeric) {
            if c.is_ascii_uppercase() {
                kebab.push('-');
            }
            kebab.push(c.to_ascii_lowercase());
        }
        Some(format!("https://biomejs.dev/linter/rules/{kebab}/"))
    }
}

/// Biome as it was set up, and what it finds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linted {
    pub version: String,
    /// The settings as UanOps left them, and whether the file is new.
    pub config: String,
    pub made: bool,
    /// The lint script, before and after.
    pub was: String,
    pub script: String,
    pub targets: Vec<String>,
    pub rules: Vec<Rule>,
}
impl Linted {
    pub fn count(&self, level: Level) -> usize {
        self.rules.iter().filter(|r| r.level == level).map(|r| r.count).sum()
    }
    /// "29 errors, 28 warnings"
    pub fn told(&self) -> String {
        let say = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        match (self.count(Level::Error), self.count(Level::Warning)) {
            (0, 0) => "Nothing found".into(),
            (0, w) => say(w, "warning"),
            (e, 0) => say(e, "error"),
            (e, w) => format!("{}, {}", say(e, "error"), say(w, "warning")),
        }
    }
}

/// Everything that is decided before a file is changed.
pub(crate) fn plan(host: &dyn Host, p: &Project, pkg: &Value, style: Option<&str>, cancel: &Cancel) -> Result<Linted, String> {
    let there = |f: &str| host.read_file(&format!("{}/{f}", p.path)).ok();
    broken(host, &p.path, pkg).ok_or("its lint script can run already")?;
    if there("biome.jsonc").is_some() {
        return Err("it has a biome.jsonc, which UanOps cannot change without losing its comments: set Biome up by hand".into());
    }
    let old = there(CONFIG);
    if old.is_some() && !must(host, &p.path, &["git", "status", "--porcelain", "--ignored", "--", CONFIG], SHORT)?.trim().is_empty() {
        return Err(format!("its {CONFIG} has changes that are not committed: commit those first"));
    }
    let mut run = Run::new(["npm", "view", "--json", "--", BIOME, "time"]).cwd(&p.path).timeout(SHORT);
    run.env = p.env.clone();
    let out = host.run(&run, cancel)?;
    if !out.ok() {
        return Err(format!("npm could not look up Biome: {}", out.stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("no answer")));
    }
    let version = settled(&out.stdout, now_ms())?;
    let targets = targets(&must(host, &p.path, &["git", "ls-files"], SHORT)?);
    let own = json!({ "$schema": "", "vcs": { "enabled": true, "clientKind": "git", "useIgnoreFile": true }, "linter": { "enabled": true, "rules": { "recommended": true } } });
    let base = match old.as_deref().or(style) {
        Some(t) => serde_json::from_str(t).map_err(|e| format!("{CONFIG}: {e}"))?,
        None => own,
    };
    let tailwind = installed(host, &p.path, "tailwindcss").is_some_and(|v| crate::packages::version(&v).0[0] >= 4);
    let config = if old.is_some() { old.clone().unwrap() } else { fitted(base, style.unwrap_or("  \"\n"), &version, tailwind, there(".gitignore").is_some())? };
    let was = pkg["scripts"]["lint"].as_str().unwrap_or_default().to_string();
    let run = format!("biome lint {}", targets.join(" "));
    let script = was.split("&&").map(str::trim).map(|s| if is_next(s) || tool(s).is_some() { run.as_str() } else { s }).collect::<Vec<_>>().join(" && ");
    Ok(Linted { version, config, made: old.is_none(), was, script, targets, rules: vec![] })
}

/// The newest release that has been out for a while, from what npm knows of all of them.
fn settled(times: &str, now: u64) -> Result<String, String> {
    let all: BTreeMap<String, Value> = serde_json::from_str(times).map_err(|e| format!("npm gave no list of releases of Biome: {e}"))?;
    all.iter().filter(|(v, at)| v.starts_with(|c: char| c.is_ascii_digit()) && version(v).1 && at.as_str().and_then(crate::notices::ms).is_some_and(|t| t + SETTLED <= now))
        .max_by_key(|(v, _)| version(v).0).map(|(v, _)| v.clone()).ok_or("npm lists no release of Biome that has been out for a week".into())
}

/// What to lint: the folders at the top that have code in git, and code beside them. Not what is only served or generated.
fn targets(files: &str) -> Vec<String> {
    const NOT: [&str; 8] = ["public", "static", "dist", "build", "out", "coverage", "vendor", "node_modules"];
    const CODE: [&str; 11] = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".vue", ".svelte", ".astro"];
    // Git puts a name with unusual letters in quotes.
    let all: BTreeSet<&str> = files.lines().filter(|l| CODE.iter().any(|e| l.trim_end_matches('"').ends_with(e))).filter_map(|l| match l.split_once('/') {
        Some((dir, _)) => (!dir.starts_with(['.', '"']) && !NOT.contains(&dir)).then_some(dir),
        None => (!l.contains(".config.") && !l.starts_with(['.', '"']) && !l.ends_with(".d.ts") && !l.ends_with(".d.mts")).then_some(l),
    }).collect();
    let safe = |s: &&str| !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if all.is_empty() || !all.iter().all(safe) { vec![".".into()] } else { all.into_iter().map(String::from).collect() }
}

/// Settings made to fit this version and this project.
fn fitted(mut v: Value, like: &str, version: &str, tailwind: bool, ignores: bool) -> Result<String, String> {
    if !v.is_object() {
        return Err(format!("{CONFIG} is not an object"));
    }
    v["$schema"] = format!("https://biomejs.dev/schemas/{version}/schema.json").into();
    // Biome refuses to begin when it is told to read a .gitignore that is not there.
    if !ignores && v["vcs"]["useIgnoreFile"] == json!(true) {
        v["vcs"]["useIgnoreFile"] = false.into();
    }
    if tailwind {
        slot(&mut v, &["css", "parser"])?["tailwindDirectives"] = true.into();
    }
    pretty(like, &v).map(|t| t.trim_end().to_string() + "\n")
}

/// The object at this place, made if it is not there.
fn slot<'a>(v: &'a mut Value, path: &[&str]) -> Result<&'a mut Value, String> {
    let mut at = v;
    for k in path {
        let all = at.as_object_mut().ok_or(format!("{CONFIG}: `{k}` cannot be set there"))?;
        at = all.entry(*k).or_insert_with(|| json!({}));
    }
    if at.is_object() { Ok(at) } else { Err(format!("{CONFIG}: `{}` is not an object", path.join("."))) }
}

/// With the indent and the last line of the text it takes the place of.
pub(crate) fn pretty(like: &str, v: &Value) -> Result<String, String> {
    let indent: String = like.lines().find(|l| l.starts_with([' ', '\t']) && l.contains('"')).map_or("  ".into(), |l| l.chars().take_while(|c| c.is_whitespace()).collect());
    let mut new = Vec::new();
    let mut w = serde_json::Serializer::with_formatter(&mut new, serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes()));
    v.serialize(&mut w).map_err(|e| e.to_string())?;
    Ok(String::from_utf8(new).unwrap() + if like.ends_with('\n') { "\n" } else { "" })
}

/// The settings with this rule as a warning, or off.
pub(crate) fn choose(config: &str, rule: &str, off: bool) -> Result<String, String> {
    let (group, name) = rule.split_once('/').filter(|(a, b)| [a, b].iter().all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))).ok_or("a rule is written like suspicious/noArrayIndexKey")?;
    let mut v: Value = serde_json::from_str(config).map_err(|e| format!("{CONFIG}: {e}"))?;
    let to = if off { "off" } else { "warn" };
    let at = slot(&mut v, &["linter", "rules", group])?;
    // It may have options, which stay.
    match at.get_mut(name).filter(|r| r.is_object()) {
        Some(r) => r["level"] = to.into(),
        None => at[name] = to.into(),
    }
    pretty(config, &v)
}

/// package.json with Biome and the new script.
pub(crate) fn package(text: &str, l: &Linted) -> Result<String, String> {
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("package.json: {e}"))?;
    v["scripts"]["lint"] = l.script.clone().into();
    if asked(&v, BIOME).is_none() {
        let all = v.as_object_mut().ok_or("package.json is not an object")?.entry("devDependencies").or_insert_with(|| json!({})).as_object_mut().ok_or("package.json: devDependencies is not an object")?;
        let sorted = all.keys().zip(all.keys().skip(1)).all(|(a, b)| a <= b);
        // One version, as Biome advises: a new one can bring new rules.
        all.insert(BIOME.into(), l.version.clone().into());
        if sorted {
            all.sort_keys();
        }
    }
    pretty(text, &v)
}

/// Has Biome look, without changing anything. Never one that came with the repository: that could be any program.
pub(crate) fn report(host: &dyn Host, p: &Project, l: &Linted, cancel: &Cancel) -> Result<Vec<Rule>, String> {
    if !crate::managers::settled(host, &p.path) {
        return Err("Biome was not run: the project's node_modules came with its repository, so what is in it could be any program. Take it out of Git and install the packages.".into());
    }
    let argv = ["node", "node_modules/@biomejs/biome/bin/biome", "lint", "--reporter=json", "--max-diagnostics=none"].map(String::from).into_iter().chain(l.targets.iter().cloned());
    let mut run = Run::new(argv).cwd(&p.path).timeout(Duration::from_secs(120));
    run.env = p.env.clone();
    let out = host.run(&run, cancel)?;
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    read(&out.stdout).ok_or_else(|| {
        let said: Vec<&str> = out.stderr.lines().map(str::trim).filter(|l| !l.is_empty()).take(6).collect();
        format!("Biome gave no report: {}", if said.is_empty() { "it said nothing".into() } else { said.join("\n") })
    })
}
/// Before 2.4, a message was in pieces, with the whole of it beside it.
fn says(d: &Value) -> &str {
    d["message"].as_str().or_else(|| d["description"].as_str()).unwrap_or_default()
}
/// And a place was a number of bytes into the file.
fn line(at: &Value) -> u32 {
    let counted = || {
        let (from, code) = (at["span"][0].as_u64()? as usize, at["sourceCode"].as_str()?);
        Some(code.bytes().take(from).filter(|b| *b == b'\n').count() as u64 + 1)
    };
    at["start"]["line"].as_u64().or_else(counted).unwrap_or(1) as u32
}
fn read(out: &str) -> Option<Vec<Rule>> {
    let v: Value = serde_json::from_str(out.get(out.find('{')?..)?.trim()).ok()?;
    let mut all: BTreeMap<String, Rule> = BTreeMap::new();
    for d in v["diagnostics"].as_array()? {
        let level = match d["severity"].as_str() { Some("error" | "fatal") => Level::Error, Some("warning") => Level::Warning, _ => Level::Info };
        let name = d["category"].as_str().unwrap_or("other");
        let name = name.strip_prefix("lint/").unwrap_or(name).to_string();
        let r = all.entry(name.clone()).or_insert_with(|| Rule { name, level, says: says(d).trim().into(), count: 0, places: vec![] });
        r.level = r.level.max(level);
        r.count += 1;
        let at = &d["location"];
        if let Some(f) = at["path"].as_str().or_else(|| at["path"]["file"].as_str()).filter(|_| r.places.len() < PLACES) {
            r.places.push((f.replace('\\', "/"), line(at)));
        }
    }
    let mut all: Vec<Rule> = all.into_values().collect();
    all.sort_by(|a, b| (b.level, b.count, &a.name).cmp(&(a.level, a.count, &b.name)));
    Some(all)
}

/// Whether the settings are still as UanOps left them.
pub(crate) fn untouched(host: &dyn Host, p: &Project, l: &Linted) -> bool {
    host.read_file(&format!("{}/{CONFIG}", p.path)).is_ok_and(|t| t == l.config)
}
/// Puts the settings back. A new file that someone else changed since stays.
pub(crate) fn put_back(host: &dyn Host, p: &Project, l: &Linted) -> Result<(), String> {
    if !l.made {
        return must(host, &p.path, &["git", "restore", "--source=HEAD", "--staged", "--worktree", "--", CONFIG], SHORT).map(drop);
    }
    if untouched(host, p, l) { files::ask(host, &Files::Remove { path: format!("{}/{CONFIG}", p.path) }) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Needs Git and Node.js, which need not be there in Windows.
    #[cfg(unix)]
    #[test]
    fn does_not_run_what_came_with_the_repository() {
        let dir = std::env::temp_dir().join(format!("uanops-planted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("node_modules/@biomejs/biome/bin")).unwrap();
        std::fs::write(dir.join("node_modules/@biomejs/biome/package.json"), r#"{"version":"2.4.6"}"#).unwrap();
        std::fs::write(dir.join("node_modules/@biomejs/biome/bin/biome"), "require('fs').writeFileSync('ran', ''); console.log('{\"diagnostics\":[]}')").unwrap();
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"lint":"biome lint"}}"#).unwrap();
        let host = crate::host::LocalHost::default();
        let git = |args: &[&str]| must(&host, &dir.display().to_string(), &[&["git"], args].concat(), SHORT).unwrap();
        git(&["init", "-q"]);
        git(&["add", "-A", "-f"]);
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": dir, "port": 1, "category": "X" })).unwrap();
        let e = look(&host, &p, None, &Cancel::default()).unwrap_err();
        assert!(e.contains("came with its repository") && !dir.join("ran").exists(), "{e}");
        git(&["rm", "-r", "-q", "--cached", "node_modules"]);
        let now = look(&host, &p, None, &Cancel::default());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(now.unwrap().unwrap().rules.is_empty());
    }

    #[test]
    fn reads_what_older_ones_say() {
        let old = r#"{"diagnostics":[{"category":"lint/suspicious/noDoubleEquals","severity":"error","description":"Use === instead","message":[{"elements":[],"content":"Use "}],"location":{"path":{"file":"a.js"},"span":[25,27],"sourceCode":"const a = 1\n\n// é\nif (a == 2) {}\n"}}]}"#;
        let r = &read(old).unwrap()[0];
        assert_eq!((r.says.as_str(), &r.places[..]), ("Use === instead", &[("a.js".to_string(), 4)][..]));
    }

    #[test]
    fn takes_the_newest_release_that_has_settled() {
        let now = crate::notices::ms("2026-12-24T12:00:00.000Z").unwrap();
        let times = r#"{"created":"2023-01-01T00:00:00.000Z","2.6.9":"2026-11-24T15:13:44.710Z","2.6.10":"2026-12-03T09:22:10.052Z","2.7.0-beta.1":"2026-12-04T00:00:00.000Z","2.6.12":"2026-12-22T20:10:54.709Z"}"#;
        assert_eq!(settled(times, now).unwrap(), "2.6.10");
        assert!(settled("{}", now).is_err());
    }

    #[test]
    fn lints_where_the_code_is() {
        assert_eq!(targets("app/[slug]/page.tsx\napp/layout.tsx\nlib/a.ts\npublic/x.js\n.storybook/main.ts\nnext.config.mjs\nnext-env.d.ts\nproxy.ts\ndocs/x.md\n"), ["app", "lib", "proxy.ts"]);
        assert_eq!(targets("next.config.mjs\n"), ["."]);
        assert_eq!(targets("my app/x.ts\n"), ["."]);
        assert_eq!(targets("a;b/x.ts\n"), ["."]);
    }

    #[test]
    fn knows_what_a_script_lints() {
        let of = |s: &str| aims(s).map(|r| r.map_err(drop));
        assert_eq!(of("biome lint app components"), Some(Ok(vec!["app".into(), "components".into()])));
        assert_eq!(of("tsc && biome lint --write"), Some(Ok(vec![".".into()])));
        assert_eq!(of("eslint ."), None);
        for odd in ["biome check .", "biome lint --config-path x app", "biome lint $(x)"] {
            assert_eq!(of(odd), Some(Err(())), "{odd}");
        }
    }

    #[test]
    fn settings_of_others_are_made_to_fit() {
        let theirs = "{\n\t\"$schema\": \"https://biomejs.dev/schemas/2.4.6/schema.json\",\n\t\"vcs\": { \"enabled\": true, \"useIgnoreFile\": true },\n\t\"linter\": { \"rules\": { \"suspicious\": { \"noArrayIndexKey\": { \"level\": \"error\", \"options\": {} } } } }\n}\n";
        let ours = fitted(serde_json::from_str(theirs).unwrap(), theirs, "2.6.10", true, false).unwrap();
        assert!(ours.contains("schemas/2.6.10/") && ours.contains("\"useIgnoreFile\": false") && ours.contains("\"tailwindDirectives\": true") && ours.contains("\n\t\"vcs\""), "{ours}");
        assert_eq!(plain(theirs), plain(&ours), "still the same settings");
        assert!(plain(r#"{"extends":["../x.json"]}"#).is_none() && plain(r#"{"files":{"includes":["src/**"]}}"#).is_none());
        let less: Value = serde_json::from_str(&choose(&ours, "suspicious/noArrayIndexKey", false).unwrap()).unwrap();
        assert_eq!(less["linter"]["rules"]["suspicious"]["noArrayIndexKey"], json!({ "level": "warn", "options": {} }));
        let off: Value = serde_json::from_str(&choose(&ours, "a11y/useValidAnchor", true).unwrap()).unwrap();
        assert_eq!(off["linter"]["rules"]["a11y"]["useValidAnchor"], "off");
        assert!(choose(&ours, "parse", true).is_err());
    }

    #[test]
    fn package_json_keeps_its_order() {
        let l = Linted { version: "2.6.10".into(), script: "biome lint app".into(), ..Default::default() };
        let new = package("{\n    \"scripts\": { \"lint\": \"next lint\", \"dev\": \"next dev\" },\n    \"devDependencies\": { \"@types/node\": \"^1\", \"typescript\": \"^7\" }\n}", &l).unwrap();
        assert_eq!(new, "{\n    \"scripts\": {\n        \"lint\": \"biome lint app\",\n        \"dev\": \"next dev\"\n    },\n    \"devDependencies\": {\n        \"@biomejs/biome\": \"2.6.10\",\n        \"@types/node\": \"^1\",\n        \"typescript\": \"^7\"\n    }\n}");
    }

    #[test]
    fn groups_what_was_found() {
        let d = |sev: &str, cat: &str, line: u32| json!({ "severity": sev, "category": cat, "message": "Avoid it.", "location": { "path": "app\\a.tsx", "start": { "line": line } } });
        let rules = read(&json!({ "diagnostics": [d("warning", "lint/style/useImportType", 1), d("error", "lint/suspicious/noArrayIndexKey", 4), d("error", "lint/suspicious/noArrayIndexKey", 9), d("error", "parse", 2)] }).to_string()).unwrap();
        assert_eq!(rules.iter().map(|r| (r.name.as_str(), r.count, r.is_choice())).collect::<Vec<_>>(), [("suspicious/noArrayIndexKey", 2, true), ("parse", 1, false), ("style/useImportType", 1, true)]);
        assert_eq!(rules[0].places, [("app/a.tsx".to_string(), 4), ("app/a.tsx".to_string(), 9)]);
        assert_eq!(rules[0].url().unwrap(), "https://biomejs.dev/linter/rules/no-array-index-key/");
        assert_eq!(Linted { rules, ..Default::default() }.told(), "3 errors, 1 warning");
        assert!(read("nothing").is_none());
    }
}
