//! What is different for projects that use Yarn or Bun: their lockfiles, what they have installed, and how they are told
//! to install. npm and pnpm are dealt with where the work is done.
use crate::host::files::{self, Files};
use crate::host::{Cancel, Host, Run};
use crate::holders::Need;
use crate::packages::{Outdated, compare, printed, size};
use crate::registry::Project;
use crate::stale::{MARK, Stale, pair};
use crate::workspaces::Ask;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// A package in a lockfile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The name it is published with.
    pub name: String,
    pub version: String,
    /// What it answers to: `name@range` with Yarn, its place with Bun.
    pub keys: Vec<String>,
    /// Where it came from, as far as the lockfile says.
    pub source: String,
    /// Only for some systems.
    pub picky: bool,
    /// From a registry, rather than from Git or a folder.
    pub public: bool,
    /// What it asks for: the name and the range.
    pub needs: Vec<(String, String)>,
}

/// `name@rest`, where the name can begin with an @ itself.
fn at(s: &str) -> (&str, &str) {
    s.get(1..).and_then(|r| r.find('@')).map_or((s, ""), |i| (&s[..i + 1], &s[i + 2..]))
}

/// A lockfile of Yarn 2 or newer.
pub(crate) fn berry(lock: &str) -> bool {
    lock.lines().any(|l| l == "__metadata:")
}

pub(crate) fn entries(lock: &str) -> Result<Vec<Entry>, String> {
    if lock.trim_start().starts_with('{') { bun(lock) } else { Ok(yarn(lock)) }
}

/// Both generations of Yarn. Bun prints its binary lockfile in the older form.
fn yarn(lock: &str) -> Vec<Entry> {
    let new = berry(lock);
    let mut out = Vec::new();
    let (mut keys, mut fields) = (Vec::<String>::new(), BTreeMap::<&str, &str>::new());
    let (mut needs, mut asking) = (Vec::new(), false);
    for line in lock.lines().chain(["end:"]) {
        // A very long key is written as `? "key"`, with the colon on the next line.
        if line.trim().is_empty() || line.starts_with('#') || line == ":" {
            continue;
        }
        if !line.starts_with(' ') {
            let field = |k: &str| fields.get(k).copied().unwrap_or_default();
            let version = field("version").to_string();
            let source = field(if new { "resolution" } else { "resolved" }).to_string();
            if let Some(first) = keys.first().filter(|_| !version.is_empty()) {
                let (name, rest) = if new { at(&source) } else { at(first) };
                // `left@npm:left-pad@1.1.0` is left-pad under another name.
                let name = if new { name } else { rest.strip_prefix("npm:").map(at).filter(|a| !a.1.is_empty()).map_or(name, |a| a.0) }.to_string();
                let public = if new { rest.starts_with("npm:") || rest.starts_with("patch:") } else { source.contains("/-/") };
                if !(new && (rest.is_empty() || rest.starts_with("workspace:"))) {
                    out.push(Entry { name, version, picky: fields.contains_key("conditions"), keys: std::mem::take(&mut keys), public, source, needs: std::mem::take(&mut needs) });
                }
            }
            keys = line.trim_start_matches("? ").trim_end_matches(':').split(", ").map(|k| k.trim_matches('"').to_string()).collect();
            fields.clear();
            needs.clear();
            asking = false;
        } else if let Some(l) = line.strip_prefix("    ").filter(|l| !l.starts_with(' ')) {
            if let Some((k, v)) = l.split_once(' ').filter(|_| asking) {
                needs.push((k.trim_end_matches(':').trim_matches('"').to_string(), v.trim_matches('"').to_string()));
            }
        } else if ["  dependencies:", "  optionalDependencies:"].contains(&line) {
            asking = true;
        } else if let Some((k, v)) = line.strip_prefix("  ").filter(|l| !l.starts_with(' ')).and_then(|l| l.split_once(' ')) {
            asking = false;
            fields.insert(k.trim_end_matches(':'), v.trim_matches('"'));
        } else {
            asking = false;
        }
    }
    out
}

/// JSON with commas after the last item too.
fn lenient(text: &str) -> Result<Value, String> {
    let (mut out, mut quoted, mut escaped) = (String::with_capacity(text.len()), false, false);
    for (i, c) in text.char_indices() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = c == '\\' && !escaped;
        } else if c == '"' {
            quoted = true;
        } else if c == ',' && text[i + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    serde_json::from_str(&out).map_err(|e| format!("bun.lock: {e}"))
}

fn bun(lock: &str) -> Result<Vec<Entry>, String> {
    let lock = lenient(lock)?;
    let all = lock["packages"].as_object().ok_or("bun.lock is in a form UanOps does not know")?;
    Ok(all.iter().filter_map(|(key, v)| {
        let (name, version) = at(v[0].as_str()?);
        if ["workspace:", "link:"].iter().any(|w| version.starts_with(w)) {
            return None;
        }
        let about = v.as_array()?.iter().find(|x| x.is_object());
        Some(Entry {
            name: name.into(), version: version.into(), keys: vec![key.clone()], source: String::new(),
            picky: about.is_some_and(|a| ["os", "cpu", "libc"].iter().any(|k| !a[*k].is_null())),
            public: version.starts_with(|c: char| c.is_ascii_digit()),
            needs: ["dependencies", "optionalDependencies"].iter().filter_map(|s| about?[*s].as_object()).flatten().filter_map(|(n, r)| Some((n.clone(), r.as_str()?.into()))).collect(),
        })
    }).collect())
}

/// Which copy of a package each one gets.
pub(crate) fn needs(lock: &str) -> Vec<Need> {
    let all = entries(lock).unwrap_or_default();
    let is_bun = lock.trim_start().starts_with('{');
    let by_key: BTreeMap<&str, &Entry> = all.iter().flat_map(|e| e.keys.iter().map(move |k| (k.as_str(), e))).collect();
    let find = |e: &Entry, name: &str, range: &str| -> Option<&Entry> {
        if !is_bun {
            let own = || all.iter().filter(|x| x.keys.iter().any(|k| at(k).0 == name));
            // A resolution puts its own range in the place of this one, for every copy.
            return by_key.get(format!("{name}@{range}").as_str()).copied().or_else(|| own().next().filter(|_| own().count() == 1));
        }
        // Its place is its path: first below itself, then below each one above it.
        let mut from = e.keys[0].as_str();
        loop {
            if let Some(e) = by_key.get(format!("{from}/{name}").as_str()) {
                return Some(e);
            }
            let Some(cut) = from.rfind('/') else { return by_key.get(name).copied() };
            from = &from[..cut];
            // `@x/b` is one name.
            if from.rsplit('/').next().is_some_and(|l| l.starts_with('@')) {
                let Some(cut) = from.rfind('/') else { return by_key.get(name).copied() };
                from = &from[..cut];
            }
        }
    };
    all.iter().flat_map(|e| e.needs.iter().filter_map(move |(name, range)| {
        let of = find(e, name, range)?;
        Some(Need { by: (e.name.clone(), e.version.clone()), of: (of.name.clone(), of.version.clone()), range: Some(range.clone()) })
    })).collect()
}

/// The versions in a lockfile, by what they answer to.
pub(crate) struct Known { bun: bool, by_key: BTreeMap<String, String>, by_name: BTreeMap<String, BTreeSet<String>> }
impl Known {
    pub fn new(lock: &str) -> Known {
        let mut k = Known { bun: lock.trim_start().starts_with('{'), by_key: BTreeMap::new(), by_name: BTreeMap::new() };
        for e in entries(lock).unwrap_or_default() {
            for key in e.keys {
                k.by_name.entry(at(&key).0.into()).or_default().insert(e.version.clone());
                k.by_key.insert(key, e.version.clone());
            }
        }
        k
    }
    /// The version one package of the project gets. `member` is its name, empty for the one at the top.
    pub fn get(&self, member: &str, a: &Ask) -> Option<String> {
        let (name, key) = (&a.name, |k: String| self.by_key.get(&k).cloned());
        if self.bun {
            return key(format!("{member}/{name}")).or_else(|| key(name.clone()));
        }
        key(format!("{name}@{}", a.range)).or_else(|| key(format!("{name}@npm:{}", a.range)))
            .or_else(|| key(format!("{name}@catalog:{}", a.catalog.as_ref()?)))
            // A resolution puts its own range in the place of this one, for every copy.
            .or_else(|| self.by_name.get(name).filter(|v| v.len() == 1)?.first().cloned())
    }
}

/// Bun's older lockfile is not text. Bun itself can print it.
pub(crate) fn lockfile(host: &dyn Host, path: &str, manager: &str) -> Result<String, String> {
    if manager == "yarn" {
        return host.read_file(&format!("{path}/yarn.lock"));
    }
    if text_lock(host, path)? {
        return host.read_file(&format!("{path}/bun.lock"));
    }
    let out = host.run(&Run::new(["bun", "bun.lockb"]).cwd(path).timeout(Duration::from_secs(30)), &Cancel::default())?;
    if out.ok() && out.stdout.contains("yarn lockfile v1") { Ok(out.stdout) } else {
        Err(format!("bun.lockb could not be read: {}", out.stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("Bun gave no reason")))
    }
}
fn text_lock(host: &dyn Host, path: &str) -> Result<bool, String> {
    let seen: Vec<(String, u64, String)> = files::ask(host, &Files::Look { folder: path.into(), names: vec!["bun.lock".into(), "bun.lockb".into()] })?;
    Ok(seen.iter().max_by_key(|s| s.1).is_some_and(|s| s.0 == "bun.lock"))
}

/// Yarn without a node_modules folder.
pub(crate) fn plug_and_play(host: &dyn Host, path: &str) -> bool {
    host.read_file(&format!("{path}/.pnp.cjs")).is_ok()
}

pub(crate) fn stale(host: &dyn Host, path: &str, manager: &str, lock: &str) -> Result<Vec<Stale>, String> {
    let modules = format!("{path}/node_modules");
    let half = host.read_file(&format!("{modules}/{MARK}")).is_ok();
    let all = entries(lock)?;
    let id = |n: &str, v: &str| format!("{n}@{v}");
    let mut locked: BTreeMap<String, bool> = all.iter().filter(|e| e.public).map(|e| (id(&e.name, &e.version), !e.picky)).collect();
    if manager == "bun" {
        // It keeps no record, so what is there is looked at.
        let there: BTreeSet<String> = if half { BTreeSet::new() } else { installed(host, path)?.iter().map(|x| id(&x.0, &x.1)).collect() };
        if !lock.trim_start().starts_with('{') {
            // This form does not say which packages are for other systems only.
            let pkg: Value = serde_json::from_str(&host.read_file(&format!("{path}/package.json"))?).unwrap_or_default();
            locked.iter_mut().for_each(|(k, must)| *must = ["dependencies", "devDependencies"].iter().any(|s| pkg[*s].get(at(k).0).is_some()));
        }
        // It can leave old copies lying about that nothing uses.
        return Ok(pair(&locked, &there).into_iter().filter(|s| s.locked.is_some()).collect());
    }
    if !berry(lock) {
        // Removed when an install begins, written when it ends.
        let record = if half { String::new() } else { host.read_file(&format!("{modules}/.yarn-integrity")).unwrap_or_default() };
        let record: Value = serde_json::from_str(&record).unwrap_or_default();
        let there = record["lockfileEntries"].as_object().into_iter().flatten().filter_map(|(_, url)| {
            let (before, _) = url.as_str()?.split_once("/-/")?;
            let (rest, last) = before.rsplit_once('/')?;
            let scope = rest.rsplit('/').next().filter(|s| s.starts_with('@')).map_or(String::new(), |s| format!("{s}/"));
            Some(id(&format!("{scope}{last}"), version_in(url.as_str()?)?))
        }).collect();
        return Ok(pair(&locked, &there));
    }
    let there = match (host.read_file(&format!("{path}/.pnp.cjs")), host.read_file(&format!("{modules}/.yarn-state.yml"))) {
        _ if half => BTreeSet::new(),
        (Ok(pnp), _) => {
            let (mut name, mut out) = (String::new(), BTreeSet::new());
            for l in pnp.lines() {
                let word = |n: usize| l.strip_prefix(&" ".repeat(n)).and_then(|l| l.strip_prefix("[\"")).and_then(|l| l.split('"').next());
                if let Some(n) = word(4) {
                    name = n.into();
                } else if let Some(v) = word(6).and_then(resolved) {
                    out.insert(id(&name, v));
                }
            }
            out
        }
        (_, Ok(state)) => state.lines().filter(|l| l.starts_with('"')).filter_map(|l| {
            let (name, rest) = at(l.trim_end_matches(':').trim_matches('"'));
            Some(id(name, resolved(rest)?))
        }).collect(),
        _ if host.is_dir(&format!("{modules}/.store"))? => return Err("cannot tell whether the installed packages match the lockfile: Yarn left no record".into()),
        _ => BTreeSet::new(),
    };
    Ok(pair(&locked, &there))
}

/// `https://…/-/name-1.2.3.tgz#hash`
fn version_in(url: &str) -> Option<&str> {
    let file = url.split_once("/-/")?.1.split(".tgz").next()?;
    // The name can have dashes and digits, and the version dashes too.
    let name = url.split_once("/-/")?.0.rsplit('/').next()?;
    file.rsplit('/').next()?.strip_prefix(name)?.strip_prefix('-')
}
/// The version in `npm:1.2.3`, `virtual:abc#npm:1.2.3` or `patch:…::version=1.2.3&hash=…`. None when it is not from a registry.
fn resolved(rest: &str) -> Option<&str> {
    match rest.split_once("::version=") {
        Some((_, v)) => v.split('&').next(),
        None => rest.rsplit('#').next()?.strip_prefix("npm:")?.split("::").next(),
    }
}

/// Name, version, and whether it runs something of its own when it is installed.
pub(crate) fn installed(host: &dyn Host, path: &str) -> Result<Vec<(String, String, bool)>, String> {
    let mut out: Vec<(String, String, bool)> = files::ask(host, &Files::Installed { path: path.into() })?;
    // The packages of a workspace can have some of their own.
    for dir in files::ask::<Vec<String>>(host, &Files::Members { path: path.into() })? {
        out.extend(files::ask::<Vec<_>>(host, &Files::Installed { path: format!("{path}/{dir}") })?);
    }
    Ok(out)
}

/// Whether the packages were installed on this machine, and did not come with the repository. Until then nothing of the
/// project ran here, and only looking at it must not be what runs it.
pub(crate) fn settled(host: &dyn Host, path: &str) -> bool {
    match in_git(host, path) {
        Some(Ok(l)) => l.trim().is_empty(),
        // Without Git there is no telling, and no clone. Any other error is not an answer.
        Some(Err(e)) => e.contains("not a git repository") || e.contains("Git is not installed"),
        None => false,
    }
}
/// Whether there are packages that Git does not know about. They were installed here, or came along in an archive: only the
/// person can tell, so that is asked before [`settled`] goes by it.
pub(crate) fn unexplained(host: &dyn Host, path: &str) -> bool {
    in_git(host, path).is_some_and(|l| l.map_or(true, |l| l.trim().is_empty()))
}
/// Which of the installed packages Git knows. None when there are none.
fn in_git(host: &dyn Host, path: &str) -> Option<Result<String, String>> {
    const LEFT: [&str; 2] = ["node_modules", ".yarn/install-state.gz"];
    let there: Vec<&str> = LEFT.into_iter().filter(|f| host.is_dir(&format!("{path}/{f}")).unwrap_or(false) || files::ask::<Option<u64>>(host, &Files::Size { path: format!("{path}/{f}") }).is_ok_and(|s| s.is_some())).collect();
    if there.is_empty() {
        return None;
    }
    // In any case, because the disk may not tell `Node_Modules` from `node_modules`. No `--`: that would take it literally.
    let ours: Vec<String> = LEFT.iter().map(|f| format!(":(icase){f}")).collect();
    let argv: Vec<&str> = ["git", "ls-files"].into_iter().chain(ours.iter().map(String::as_str)).collect();
    Some(crate::project::must(host, path, &argv, Duration::from_secs(20)))
}
/// pnpm and Yarn run files of the project, such as `.pnpmfile.cjs`, whatever they are asked.
pub(crate) fn may_ask(host: &dyn Host, path: &str, manager: &str) -> Result<(), String> {
    if !["pnpm", "yarn"].contains(&manager) || settled(host, path) {
        return Ok(());
    }
    Err(format!("{manager} was not asked for updates: it can run code of the project, whose packages were not installed on this machine yet. Install them once, then scan again."))
}

/// Err when the `yarn` that answers in this folder is of the other generation: it would rewrite the lockfile.
pub(crate) fn fits(host: &dyn Host, p: &Project, manager: &str, lock: &str, cancel: &Cancel) -> Result<(), String> {
    if manager != "yarn" {
        return Ok(());
    }
    let out = printed(host, p, &["yarn", "--version"], cancel)?;
    let version = out.stdout.lines().map(str::trim).rfind(|l| l.starts_with(|c: char| c.is_ascii_digit())).unwrap_or_default().to_string();
    if version.is_empty() {
        let line = out.stderr.lines().chain(out.stdout.lines()).map(str::trim).find(|l| !l.is_empty()).unwrap_or("it gave no version");
        return Err(format!("yarn: {line}"));
    }
    match (berry(lock), version.starts_with("1.") || version.starts_with("0.")) {
        (true, true) => {
            let named = host.read_file(&format!("{}/package.json", p.path)).is_ok_and(|t| t.contains("\"packageManager\""));
            let how = if named { "Run `corepack enable` once to get the version a project asks for." } else { "Run `yarn set version stable` in the project, so that it names its own." };
            Err(format!("this project uses Yarn 2 or newer, but `yarn` there is {version}. {how}"))
        }
        (false, false) => Err(format!("its lockfile is from Yarn 1, but `yarn` there is {version}, which would rewrite it")),
        _ => Ok(()),
    }
}

/// What the project asks for that has a newer version.
pub(crate) fn outdated(host: &dyn Host, p: &Project, manager: &str, asks: &[Ask], lock: &str, cancel: &Cancel) -> Result<Vec<Outdated>, String> {
    let failed = |name: &str, out: &crate::host::Output| {
        let line = out.stderr.lines().chain(out.stdout.lines()).map(str::trim).find(|l| l.to_lowercase().contains("error")).unwrap_or("it failed without a reason");
        let said = serde_json::from_str::<Value>(line).ok().and_then(|v| v["data"].as_str().map(String::from));
        format!("{name}: {}", said.as_deref().unwrap_or(line))
    };
    let latest: Vec<(String, String)> = if manager == "bun" {
        let out = printed(host, p, if asks.iter().any(|a| !a.dir.is_empty()) { &["bun", "outdated", "-r"] } else { &["bun", "outdated"] }, cancel)?;
        if !out.ok() {
            return Err(failed("bun outdated", &out));
        }
        table(&out.stdout)
    } else if !berry(lock) {
        let out = printed(host, p, &["yarn", "outdated", "--json"], cancel)?;
        let lines: Vec<Value> = out.stdout.lines().chain(out.stderr.lines()).filter_map(|l| serde_json::from_str(l).ok()).collect();
        // It exits with an error merely for finding something.
        if lines.iter().any(|v| v["type"] == "error") || (!out.ok() && !lines.iter().any(|v| v["type"] == "table")) {
            return Err(failed("yarn outdated", &out));
        }
        lines.iter().filter(|v| v["type"] == "table").flat_map(|v| {
            let place = |name: &str| v["data"]["head"].as_array().and_then(|h| h.iter().position(|x| x == name));
            let (name, latest) = (place("Package"), place("Latest"));
            v["data"]["body"].as_array().into_iter().flatten().filter_map(move |r| Some((r[name?].as_str()?.to_string(), r[latest?].as_str()?.to_string())))
        }).collect()
    } else {
        // Yarn 2 and newer have no `outdated`, but tell about many packages at once.
        let names: Vec<&str> = asks.iter().filter(|a| !a.range.contains([':', '/']) && a.got.is_some()).map(|a| a.name.as_str()).collect::<BTreeSet<_>>().into_iter().collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let out = printed(host, p, &[&["yarn", "npm", "info"], &names[..], &["--fields", "name,version", "--json"]].concat(), cancel)?;
        let lines: Vec<Value> = out.stdout.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let found: Vec<(String, String)> = lines.iter().filter_map(|v| Some((v["name"].as_str()?.to_string(), v["version"].as_str()?.to_string()))).collect();
        if found.len() < names.len() {
            return Err(failed("yarn npm info", &out));
        }
        found
    };
    let mut out: Vec<Outdated> = latest.into_iter().filter(|(_, l)| l.starts_with(|c: char| c.is_ascii_digit())).filter_map(|(name, latest)| behind(&name, &latest, asks)).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    Ok(out)
}

/// What is older than the newest version, told of the package of the project that is furthest behind.
pub(crate) fn behind(name: &str, latest: &str, asks: &[Ask]) -> Option<Outdated> {
    let mine = || asks.iter().filter(|a| a.name == name);
    let current = mine().filter_map(|a| a.got.as_deref()).filter(|g| compare(latest, g).is_gt()).min_by(|a, b| compare(a, b))?;
    Some(Outdated { size: size(current, latest), dev: mine().all(|a| a.dev), current: Some(current.into()), name: name.into(), latest: latest.into() })
}

/// Bun draws a table, with `|` between the columns.
fn table(text: &str) -> Vec<(String, String)> {
    let mut place = None;
    let mut out = Vec::new();
    for l in text.lines().filter(|l| l.contains(['|', '│'])) {
        let cells: Vec<&str> = l.trim().trim_matches(['|', '│']).split(['|', '│']).map(str::trim).collect();
        if cells[0] == "Package" {
            place = cells.iter().position(|c| *c == "Latest");
        } else if cells[0].starts_with(['-', '─']) {
            continue;
        } else if let Some(latest) = place.and_then(|i| cells.get(i)).and_then(|c| c.split_whitespace().next()) {
            // `left@npm:left-pad (dev)`
            let name = cells[0].split_whitespace().next().unwrap_or_default();
            out.push((name.split_once("@npm:").map_or(name, |x| x.0).to_string(), latest.to_string()));
        }
    }
    out
}

/// The command that installs. With `frozen` it does so only if the lockfile can stay exactly as it is.
pub(crate) fn install(manager: &str, lock: &str, frozen: bool) -> Vec<String> {
    let argv: &[&str] = match (manager, berry(lock), frozen) {
        ("yarn", false, false) => &["yarn", "install", "--non-interactive"],
        ("yarn", false, true) => &["yarn", "install", "--non-interactive", "--frozen-lockfile"],
        ("yarn", true, false) => &["yarn", "install", "--no-immutable"],
        ("yarn", true, true) => &["yarn", "install", "--immutable"],
        (_, _, false) => &["bun", "install", "--no-frozen-lockfile"],
        (_, _, true) => &["bun", "install", "--frozen-lockfile"],
    };
    argv.iter().map(|a| a.to_string()).collect()
}
/// What makes it run no scripts at all.
pub(crate) fn quietly(manager: &str, lock: &str) -> &'static str {
    if manager == "yarn" && berry(lock) { "--mode=skip-build" } else { "--ignore-scripts" }
}

/// The installed packages whose own install scripts would have run. Yarn 2 and newer and Bun do not trust every package.
pub(crate) fn builds(host: &dyn Host, p: &Project, manager: &str, lock: &str, pkg: &Value) -> Result<Vec<String>, String> {
    let named: BTreeSet<String> = installed(host, &p.path)?.into_iter().filter(|x| x.2).map(|x| x.0).collect();
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let run = |argv: &[&str]| printed(host, p, argv, &Cancel::default());
    let trusted: Box<dyn Fn(&str) -> bool> = if manager == "bun" {
        let own: Option<BTreeSet<String>> = pkg["trustedDependencies"].as_array().map(|l| l.iter().filter_map(|n| n.as_str().map(String::from)).collect());
        let list = match own {
            Some(l) => l,
            None => run(&["bun", "pm", "default-trusted"])?.stdout.lines().filter_map(|l| l.trim().strip_prefix("- ")).map(String::from).collect(),
        };
        Box::new(move |n| list.contains(n))
    } else if berry(lock) {
        let every = run(&["yarn", "config", "get", "enableScripts"])?.stdout.lines().any(|l| l.trim() == "true");
        let said = pkg["dependenciesMeta"].clone();
        Box::new(move |n| said[n]["built"].as_bool().unwrap_or(every))
    } else {
        Box::new(|_| true)
    };
    Ok(named.into_iter().filter(|n| trusted(n)).collect())
}

/// How old a version has to be before Yarn takes it, in ms, and the packages this is not asked of.
pub(crate) fn wait(host: &dyn Host, p: &Project, cancel: &Cancel) -> Option<(u64, Vec<String>)> {
    let get = |what: &str| -> Option<Value> {
        let out = printed(host, p, &["yarn", "config", "get", what, "--json"], cancel).ok().filter(|o| o.ok())?;
        out.stdout.lines().rev().find_map(|l| serde_json::from_str(l).ok())
    };
    let minutes = get("npmMinimalAgeGate")?.as_f64().filter(|m| *m > 0.0)?;
    let free = get("npmPreapprovedPackages").and_then(|v| Some(v.as_array()?.iter().filter_map(|x| x.as_str().map(String::from)).collect()));
    Some(((minutes * 60_000.0) as u64, free.unwrap_or_default()))
}
pub(crate) fn free(list: &[String], name: &str) -> bool {
    list.iter().map(|l| at(l).0).any(|l| l == name || l.strip_suffix('*').is_some_and(|start| name.starts_with(start)))
}

/// Yarn finds a locked version by the text of the range, so a new range would get the newest version there is. This adds the
/// range to the entry of the version it has to stay at.
pub(crate) fn also(lock: &str, name: &str, version: &str, range: &str) -> String {
    let new = berry(lock);
    let key = if new { format!("{name}@npm:{range}") } else { format!("{name}@{range}") };
    let all = yarn(lock);
    let Some(e) = all.iter().find(|e| e.version == version && e.keys.iter().any(|k| at(k).0 == name)).filter(|_| !all.iter().any(|e| e.keys.contains(&key))) else { return lock.into() };
    let first = &e.keys[0];
    let mut done = false;
    let lines: Vec<String> = lock.lines().map(|l| {
        let head = l.trim_start_matches("? ").trim_end_matches(':');
        if done || l.starts_with([' ', '#']) || head.split(", ").next().map(|k| k.trim_matches('"')) != Some(first) {
            return l.to_string();
        }
        done = true;
        let end = if new { l.rfind('"') } else { l.rfind(':') };
        end.map_or(l.to_string(), |i| if new { format!("{}, {key}{}", &l[..i], &l[i..]) } else { format!("{}, \"{key}\"{}", &l[..i], &l[i..]) })
    }).collect();
    lines.join("\n") + "\n"
}

/// The package a key in Yarn's `resolutions` is about: `**/qs`, `express/qs`, `qs@npm:^6`.
pub(crate) fn target(key: &str) -> &str {
    let start = key.rfind('/').map_or(0, |i| {
        let before = key[..i].rfind('/').map_or(0, |j| j + 1);
        if key[before..].starts_with('@') { before } else { i + 1 }
    });
    at(&key[start..]).0
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC: &str = "# yarn lockfile v1\n\n\n\"@scope/a@^1.0.0\", \"@scope/a@^1.2.0\":\n  version \"1.2.3\"\n  resolved \"https://registry.yarnpkg.com/@scope/a/-/a-1.2.3.tgz#aa\"\n  dependencies:\n    qs \"6.7.0\"\n\n\"left@npm:left-pad@1.1.0\":\n  version \"1.1.0\"\n  resolved \"https://registry.yarnpkg.com/left-pad/-/left-pad-1.1.0.tgz#bb\"\n\nqs@6.7.0, qs@6.7.3:\n  version \"6.7.3\"\n  resolved \"https://registry.yarnpkg.com/qs/-/qs-6.7.3.tgz#cc\"\n\n\"tool@git+https://example.com/tool.git\":\n  version \"2.0.0\"\n  resolved \"git+https://example.com/tool.git#dd\"\n";
    const NEW: &str = "__metadata:\n  version: 10\n\n\"@esbuild/win@npm:0.19.0\":\n  version: 0.19.0\n  resolution: \"@esbuild/win@npm:0.19.0\"\n  conditions: os=win32\n  languageName: node\n\n\"app@workspace:.\":\n  version: 0.0.0-use.local\n  resolution: \"app@workspace:.\"\n  dependencies:\n    qs: \"npm:^6.7.0\"\n\n\"left@npm:left-pad@1.1.0\":\n  version: 1.1.0\n  resolution: \"left-pad@npm:1.1.0\"\n\n? \"qs@npm:6.7.0, qs@npm:6.7.3\"\n:\n  version: 6.7.3\n  resolution: \"qs@npm:6.7.3\"\n\n\"typescript@patch:typescript@npm%3A^5.0.0#optional!builtin<compat/typescript>\":\n  version: 5.3.3\n  resolution: \"typescript@patch:typescript@npm%3A5.3.3#optional!builtin<compat/typescript>::version=5.3.3&hash=e0\"\n";
    const BUN: &str = "{\n  \"lockfileVersion\": 1,\n  \"packages\": {\n    \"@esbuild/win\": [\"@esbuild/win@0.19.0\", \"\", { \"os\": \"win32\", \"cpu\": \"x64\" }, \"sha512-a,]\"],\n    \"app\": [\"app@workspace:packages/app\"],\n    \"left\": [\"left-pad@1.1.0\", \"\", {}, \"sha\"],\n    \"mkdirp/minimist\": [\"minimist@1.2.8\", \"\", {}, \"sha\"],\n    \"minimist\": [\"minimist@1.2.0\", \"\", {}, \"sha\"],\n    \"tool\": [\"tool@github:a/b#12\", {}, \"a-b-12\"],\n  },\n}\n";

    fn ids(lock: &str) -> Vec<String> {
        entries(lock).unwrap().iter().map(|e| format!("{}@{}{}{}", e.name, e.version, if e.picky { " picky" } else { "" }, if e.public { "" } else { " own" })).collect()
    }
    /// Looks up versions the way a package at the top finds them.
    fn asked_for(lock: &str, all: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let known = Known::new(lock);
        all.iter().filter_map(|(n, r)| Some((n.clone(), known.get("", &Ask { dir: String::new(), name: n.clone(), range: r.clone(), catalog: None, dev: false, optional: false, got: None })?))).collect()
    }
    fn asks(all: &[(&str, &str)]) -> BTreeMap<String, String> {
        all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    #[cfg(unix)]
    fn packages_that_came_with_the_repository_do_not_count_as_installed() {
        let dir = std::env::temp_dir().join(format!("uanops-settled-{}", std::process::id()));
        let sh = |line: &str| assert!(std::process::Command::new("sh").args(["-ec", line]).current_dir(&dir).status().unwrap().success(), "{line}");
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let settled = || settled(&crate::host::LocalHost::new(), &dir.join("app").display().to_string());
        assert!(!settled());
        sh("mkdir app/node_modules; echo x > app/node_modules/x");
        assert!(settled(), "no repository");
        sh("git init -q; echo node_modules > .gitignore; git add .gitignore");
        assert!(settled());
        // As on a disk that does not tell them apart: committed under one name, found under the other.
        sh("git update-index --add --cacheinfo 100644,$(git hash-object -w app/node_modules/x),app/Node_Modules/x");
        assert!(!settled());
        sh("git rm -rq --cached app; echo broken > .git/index");
        assert!(!settled(), "an error is not an answer");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_every_lockfile() {
        assert_eq!(ids(CLASSIC), ["@scope/a@1.2.3", "left-pad@1.1.0", "qs@6.7.3", "tool@2.0.0 own"]);
        assert_eq!(ids(NEW), ["@esbuild/win@0.19.0 picky", "left-pad@1.1.0", "qs@6.7.3", "typescript@5.3.3"]);
        assert_eq!(ids(BUN), ["@esbuild/win@0.19.0 picky", "left-pad@1.1.0", "mkdirp/minimist@1.2.8", "minimist@1.2.0", "tool@github:a/b#12 own"].map(|x| x.replace("mkdirp/", "")));
        let want = asks(&[("left", "npm:left-pad@1.1.0"), ("qs", "^6.7.0"), ("none", "1")]);
        for lock in [CLASSIC, NEW] {
            assert_eq!(asked_for(lock, &want), asks(&[("left", "1.1.0"), ("qs", "6.7.3")]));
        }
        assert_eq!(asked_for(BUN, &asks(&[("minimist", "^1"), ("left", "npm:left-pad@1.1.0")])), asks(&[("minimist", "1.2.0"), ("left", "1.1.0")]));
        assert_eq!(asked_for(CLASSIC, &asks(&[("@scope/a", "^1.2.0")])), asks(&[("@scope/a", "1.2.3")]));
    }

    #[test]
    fn a_new_range_keeps_the_locked_version() {
        let old = also(CLASSIC, "qs", "6.7.3", ">=6.7.3 <7");
        assert!(old.contains("\nqs@6.7.0, qs@6.7.3, \"qs@>=6.7.3 <7\":\n"), "{old}");
        assert_eq!(asked_for(&old, &asks(&[("qs", ">=6.7.3 <7")]))["qs"], "6.7.3");
        let new = also(NEW, "qs", "6.7.3", "^6.7.3");
        assert!(new.contains("\n? \"qs@npm:6.7.0, qs@npm:6.7.3, qs@npm:^6.7.3\"\n:\n"), "{new}");
        // Nothing else changes, and what is there already stays.
        assert_eq!((also(&new, "qs", "6.7.3", "^6.7.3"), also(CLASSIC, "qs", "9.9.9", "^9")), (new.clone(), CLASSIC.into()));
        assert_eq!(new.lines().count(), NEW.lines().count());
    }

    #[cfg(unix)]
    #[test]
    fn sees_what_is_not_installed_as_locked() {
        let tmp = crate::store::TempDir::new();
        let host = crate::host::LocalHost::at(tmp.0.join("host"));
        let app = tmp.0.join("app");
        let path = app.display().to_string();
        let put = |f: &str, t: &str| { std::fs::create_dir_all(app.join(f).parent().unwrap()).unwrap(); std::fs::write(app.join(f), t).unwrap() };
        let differs = |manager: &str, lock: &str| stale(&host, &path, manager, lock).unwrap().into_iter().map(|s| format!("{} {:?} {:?}", s.package, s.locked.as_deref().unwrap_or("-"), s.installed.as_deref().unwrap_or("-"))).collect::<Vec<_>>();
        put("package.json", "{}");
        assert_eq!((differs("yarn", CLASSIC).len(), differs("yarn", NEW).len(), differs("bun", BUN).len()), (3, 3, 3));

        put("node_modules/.yarn-integrity", r#"{ "lockfileEntries": { "@scope/a@^1.0.0": "https://r/@scope/a/-/a-1.2.3.tgz#aa", "left@npm:left-pad@1.1.0": "https://r/left-pad/-/left-pad-1.1.0.tgz#bb", "qs@6.7.0": "https://r/qs/-/qs-6.7.0.tgz#cc" } }"#);
        assert_eq!(differs("yarn", CLASSIC), [r#"qs "6.7.3" "6.7.0""#]);
        put("node_modules/.yarn-state.yml", "__metadata:\n  version: 1\n\n\"left-pad@npm:1.1.0\":\n  locations:\n\n\"qs@virtual:0a#npm:6.7.3\":\n  locations:\n\n\"typescript@patch:typescript@npm%3A5.3.3#x::version=5.3.3&hash=e0\":\n");
        assert_eq!(differs("yarn", NEW), [""; 0]);
        put(".pnp.cjs", "    [\"left-pad\", [\\\n      [\"npm:1.1.0\", {\\\n    [\"qs\", [\\\n      [\"npm:6.7.0\", {\\\n    [\"typescript\", [\\\n      [\"patch:typescript@npm%3A5.3.3#x::version=5.3.3&hash=e0\", {\\\n");
        assert_eq!(differs("yarn", NEW), [r#"qs "6.7.3" "6.7.0""#]);

        put("node_modules/left/package.json", r#"{ "name": "left-pad", "version": "1.1.0" }"#);
        put("node_modules/minimist/package.json", r#"{ "name": "minimist", "version": "1.2.0" }"#);
        assert_eq!(differs("bun", BUN), [r#"minimist "1.2.8" "-""#]);
        put("node_modules/mkdirp/node_modules/minimist/package.json", r#"{ "name": "minimist", "version": "1.2.8" }"#);
        assert_eq!(differs("bun", BUN), [""; 0]);
        // An install that was stopped halfway counts for nothing.
        put(&format!("node_modules/{MARK}"), "");
        assert_eq!(differs("bun", BUN).len(), 3);
    }

    #[test]
    fn reads_versions_and_names() {
        assert_eq!(version_in("https://registry.yarnpkg.com/@a/es-6-x/-/es-6-x-1.0.0-rc.1.tgz#ab"), Some("1.0.0-rc.1"));
        assert_eq!(["npm:1.2.3", "virtual:0a#npm:1.2.3", "patch:a@npm%3A1.2.3#x::version=1.2.3&hash=1", "workspace:."].map(resolved), [Some("1.2.3"), Some("1.2.3"), Some("1.2.3"), None]);
        assert_eq!(["qs", "**/qs", "express/qs", "@a/b", "@a/b/@c/d", "x/@c/d@npm:^1", "qs@npm:^6"].map(target), ["qs", "qs", "qs", "@a/b", "@c/d", "@c/d", "qs"]);
        let drawn = "bun outdated v1.5.0\n|---|\n| Package | Current | Update | Latest |\n|---|---|---|---|\n| express | 4.17.1 | 4.17.1 | 5.3.0 |\n| left@npm:left-pad (dev) | 1.1.0 | 1.1.0 | 1.3.0 |\n|---|\n";
        assert_eq!(table(drawn), [("express".into(), "5.3.0".into()), ("left".into(), "1.3.0".into())] as [(String, String); 2]);
        assert!(free(&["@mine/*".into(), "vite@^7".into()], "@mine/x") && free(&["vite@^7".into()], "vite") && !free(&["vite".into()], "vitest"));
    }
}
