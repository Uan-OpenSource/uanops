//! Projects that hold several packages, each with a package.json: where those are, what each asks for, and the catalogs
//! they can share versions through.
use crate::host::Host;
use crate::host::files::{self, Files};
use crate::{managers, packages, stale};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A package.json. The one at the top comes first, and is the only one in most projects.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Member {
    /// Below the project, with forward slashes. Empty for the one at the top.
    pub dir: String,
    pub pkg: Value,
    pub text: String,
}
impl Member {
    pub fn file(&self) -> String {
        if self.dir.is_empty() { "package.json".into() } else { format!("{}/package.json", self.dir) }
    }
}

/// How a folder is shown to people.
pub fn place(dir: &str) -> &str {
    if dir.is_empty() { "the top" } else { dir }
}

/// The folders of the packages in a fingerprint.
pub(crate) fn dirs(print: &str) -> Vec<String> {
    print.lines().filter_map(|l| l.split_once(' ')?.1.strip_suffix("package.json")).map(|d| d.trim_end_matches('/').to_string()).collect()
}

pub(crate) fn members(host: &dyn Host, path: &str, print: &str) -> Result<Vec<Member>, String> {
    crate::status::parallel(&dirs(print), 6, |dir| {
        let mut m = Member { dir: dir.clone(), pkg: Value::Null, text: String::new() };
        m.text = host.read_file(&format!("{path}/{}", m.file()))?;
        m.pkg = serde_json::from_str(&m.text).map_err(|e| format!("{}: {e}", m.file()))?;
        Ok(m)
    }).into_iter().collect()
}
pub(crate) fn of(host: &dyn Host, path: &str) -> Result<Vec<Member>, String> {
    members(host, path, &packages::look(host, path)?.0)
}

/// The folder of the workspace this folder is a package of, when there is one above it.
pub(crate) fn above(host: &dyn Host, path: &str) -> Option<String> {
    let path = path.trim_end_matches(['/', '\\']);
    let mut at = path;
    for _ in 0..5 {
        at = &at[..at.rfind(['/', '\\'])?];
        if at.is_empty() || at.ends_with(':') {
            return None;
        }
        let below = path[at.len() + 1..].replace('\\', "/");
        let all: Vec<String> = files::ask(host, &Files::Members { path: at.into() }).ok()?;
        if all.contains(&below) {
            return Some(at.into());
        }
    }
    None
}

/// What one package.json asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub dir: String,
    pub name: String,
    /// The one in the catalog, when it is kept there.
    pub range: String,
    /// The default one has no name.
    pub catalog: Option<String>,
    pub dev: bool,
    pub optional: bool,
    /// The version the lockfile has for it.
    pub got: Option<String>,
}

/// The versions in a lockfile, looked up from one package.
enum Locked { None, Npm(Value), Pnpm(BTreeMap<String, BTreeMap<String, String>>), Other(managers::Known) }

/// What every package.json asks for. Packages of the project itself are left out, except in a project that is only one.
/// `lock` is the lockfile and its package manager.
pub(crate) fn asks(members: &[Member], yaml: &str, lock: Option<(&str, &str)>) -> Vec<Ask> {
    let locked = match lock {
        None => Locked::None,
        Some((lock, "npm")) => Locked::Npm(serde_json::from_str(lock).unwrap_or_default()),
        Some((lock, "pnpm")) => Locked::Pnpm(stale::importers(lock)),
        Some((lock, _)) => Locked::Other(managers::Known::new(lock)),
    };
    let name_of = |m: &Member| m.pkg["name"].as_str().unwrap_or_default().to_string();
    let ours: BTreeSet<String> = members.iter().skip(1).map(name_of).collect();
    let catalogs = members.first().map(|m| catalogs(yaml, &m.pkg)).unwrap_or_default();
    let mut out = Vec::new();
    for m in members {
        let me = name_of(m);
        let mut mine = BTreeMap::new();
        for (section, dev, optional) in [("optionalDependencies", false, true), ("devDependencies", true, false), ("dependencies", false, false)] {
            for (name, range) in m.pkg[section].as_object().into_iter().flatten() {
                let Some(range) = range.as_str().filter(|_| !ours.contains(name)) else { continue };
                let catalog = range.strip_prefix("catalog:").map(plain);
                let range = catalog.as_ref().and_then(|c| catalogs.get(&(c.clone(), name.clone()))).map_or(range, String::as_str);
                mine.insert(name.clone(), Ask { dir: m.dir.clone(), name: name.clone(), range: range.into(), catalog, dev, optional, got: None });
            }
        }
        out.extend(mine.into_values().map(|mut a| {
            a.got = match &locked {
                Locked::None => None,
                Locked::Npm(v) => npm(v, &m.dir, &a.name),
                Locked::Pnpm(all) => all.get(&m.dir).and_then(|d| d.get(&a.name)).cloned(),
                Locked::Other(k) => k.get(if m.dir.is_empty() { "" } else { &me }, &a),
            };
            a
        }));
    }
    out
}

/// The nearest copy on the way up, as Node looks for it.
fn npm(lock: &Value, dir: &str, name: &str) -> Option<String> {
    up(dir).find_map(|d| lock["packages"].get(format!("{d}node_modules/{name}")))?["version"].as_str().map(String::from)
}
/// `apps/web/`, `apps/`, and the top.
fn up(dir: &str) -> impl Iterator<Item = String> + '_ {
    let mut at = (!dir.is_empty()).then_some(dir);
    std::iter::from_fn(move || {
        let d = at?;
        at = d.rsplit_once('/').map(|x| x.0);
        Some(format!("{d}/"))
    }).chain([String::new()])
}
/// The version a package finds when it runs.
pub(crate) fn copy(host: &dyn Host, path: &str, dir: &str, name: &str) -> Option<String> {
    up(dir).find_map(|d| packages::installed(host, &format!("{path}/{d}node_modules/{name}")))
}

// ---- catalogs ----

/// `catalog:default` is `catalog:`.
fn plain(name: &str) -> String {
    if name.trim() == "default" { String::new() } else { name.trim().into() }
}

/// Every line of pnpm-workspace.yaml that gives a version: its number, the catalog, the package and the range.
fn lines(yaml: &str) -> Vec<(usize, String, String, String)> {
    let (mut section, mut catalog, mut out) = ("", String::new(), Vec::new());
    let bare = |s: &str| s.trim().trim_matches(['"', '\'']).to_string();
    for (i, line) in yaml.lines().enumerate() {
        let word = line.trim();
        if word.is_empty() || word.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            section = word;
            catalog.clear();
        } else if section == "catalogs:" && word.ends_with(':') {
            catalog = plain(&bare(word.trim_end_matches(':')));
        } else if let Some((name, value)) = word.split_once(": ").filter(|_| ["catalog:", "catalogs:"].contains(&section)) {
            out.push((i, catalog.clone(), bare(name), bare(value.split(" #").next().unwrap_or(value))));
        }
    }
    out
}

/// By catalog and package. pnpm keeps them in pnpm-workspace.yaml, Bun in the package.json at the top.
fn catalogs(yaml: &str, top: &Value) -> BTreeMap<(String, String), String> {
    let mut out: BTreeMap<(String, String), String> = lines(yaml).into_iter().map(|(_, c, n, r)| ((c, n), r)).collect();
    for at in [top, &top["workspaces"]] {
        let one = at["catalog"].as_object().map(|o| (String::new(), o));
        for (c, all) in one.into_iter().chain(at["catalogs"].as_object().into_iter().flatten().filter_map(|(c, o)| Some((plain(c), o.as_object()?)))) {
            out.extend(all.iter().filter_map(|(n, r)| Some(((c.clone(), n.clone()), r.as_str()?.to_string()))));
        }
    }
    out
}

/// Whether it was found there. Everything else in the file stays as it is.
pub(crate) fn set_catalog(yaml: Option<&mut String>, top: &mut Value, catalog: &str, name: &str, range: &str) -> bool {
    if let Some(yaml) = yaml
        && let Some((i, _, _, old)) = lines(yaml).into_iter().find(|l| l.1 == catalog && l.2 == name)
    {
        let all: Vec<String> = yaml.lines().enumerate().map(|(n, l)| match l.split_once(": ") {
            Some((before, after)) if n == i => format!("{before}: {}", after.replacen(&old, range, 1)),
            _ => l.to_string(),
        }).collect();
        *yaml = all.join("\n") + if yaml.ends_with('\n') { "\n" } else { "" };
        return true;
    }
    for path in ["", "/workspaces"] {
        let Some(at) = top.pointer_mut(path) else { continue };
        let one = if catalog.is_empty() && at["catalog"][name].is_string() { at.get_mut("catalog") } else {
            at.get_mut("catalogs").and_then(Value::as_object_mut).and_then(|o| o.iter_mut().find(|(c, _)| plain(c) == catalog)).map(|x| x.1)
        };
        if let Some(v) = one.and_then(|o| o.get_mut(name)) {
            *v = range.into();
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn member(dir: &str, pkg: Value) -> Member {
        Member { dir: dir.into(), text: pkg.to_string(), pkg }
    }
    fn told(all: &[Ask]) -> Vec<String> {
        all.iter().map(|a| format!("{}:{} {} {}{}", a.dir, a.name, a.range, a.got.as_deref().unwrap_or("-"), if a.dev { " dev" } else { "" })).collect()
    }
    fn shop() -> [Member; 3] {
        [
            member("", json!({ "name": "shop", "devDependencies": { "esbuild": "0.19.0" } })),
            member("apps/web", json!({ "name": "@shop/web", "dependencies": { "@shop/ui": "workspace:*", "minimist": "1.2.0" } })),
            member("packages/ui", json!({ "name": "@shop/ui", "dependencies": { "minimist": "^1.2.5" }, "devDependencies": { "minimist": "1" } })),
        ]
    }

    #[test]
    fn each_package_has_its_own_version() {
        let want = [":esbuild 0.19.0 0.19.0 dev", "apps/web:minimist 1.2.0 1.2.0", "packages/ui:minimist ^1.2.5 1.2.8"];
        let npm = r#"{"packages":{"apps/web":{"name":"@shop/web"},"node_modules/@shop/ui":{"link":true},"node_modules/esbuild":{"version":"0.19.0"},"node_modules/minimist":{"version":"1.2.0"},"packages/ui/node_modules/minimist":{"version":"1.2.8"}}}"#;
        let pnpm = "importers:\n\n  .:\n    devDependencies:\n      esbuild:\n        specifier: 0.19.0\n        version: 0.19.0\n\n  apps/web:\n    dependencies:\n      '@shop/ui':\n        specifier: workspace:*\n        version: link:../../packages/ui\n      minimist:\n        specifier: 1.2.0\n        version: 1.2.0\n\n  packages/ui:\n    dependencies:\n      minimist:\n        specifier: ^1.2.5\n        version: 1.2.8\n\npackages:\n\n  esbuild@0.19.0:\n    resolution: {integrity: x}\n";
        let yarn = "# yarn lockfile v1\n\n\nesbuild@0.19.0:\n  version \"0.19.0\"\n\nminimist@1.2.0:\n  version \"1.2.0\"\n\nminimist@^1.2.5:\n  version \"1.2.8\"\n";
        let berry = "__metadata:\n  version: 8\n\n\"@shop/ui@workspace:*, @shop/ui@workspace:packages/ui\":\n  version: 0.0.0-use.local\n  resolution: \"@shop/ui@workspace:packages/ui\"\n\n\"esbuild@npm:0.19.0\":\n  version: 0.19.0\n  resolution: \"esbuild@npm:0.19.0\"\n\n\"minimist@npm:1.2.0\":\n  version: 1.2.0\n  resolution: \"minimist@npm:1.2.0\"\n\n\"minimist@npm:^1.2.5\":\n  version: 1.2.8\n  resolution: \"minimist@npm:1.2.8\"\n";
        let bun = r#"{"packages":{"@shop/ui":["@shop/ui@workspace:packages/ui"],"esbuild":["esbuild@0.19.0","",{}],"minimist":["minimist@1.2.8","",{}],"@shop/web/minimist":["minimist@1.2.0","",{}],}}"#;
        for (lock, manager) in [(npm, "npm"), (pnpm, "pnpm"), (yarn, "yarn"), (berry, "yarn"), (bun, "bun")] {
            assert_eq!(told(&asks(&shop(), "", Some((lock, manager)))), want, "{manager}");
        }
        assert_eq!(told(&asks(&shop()[1..2], "", None)), ["apps/web:@shop/ui workspace:* -", "apps/web:minimist 1.2.0 -"], "a project of one package keeps them all");
    }

    #[test]
    fn catalogs_are_read_and_changed_in_place() {
        let yaml = "packages:\n  - apps/*\n\n# shared\ncatalog:\n  'qs': 6.7.0 # why\n  \"@x/y\": \"^1.0.0\"\ncatalogs:\n  old:\n    react: ^17.0.2\n  default:\n    zod: ~3.1.0\noverrides:\n  minimist: 1.2.6\n";
        let web = [member("", json!({})), member("apps/web", json!({ "name": "web", "dependencies": { "qs": "catalog:", "zod": "catalog:default", "react": "catalog:old", "gone": "catalog:" } }))];
        assert_eq!(told(&asks(&web, yaml, None)), ["apps/web:gone catalog: -", "apps/web:qs 6.7.0 -", "apps/web:react ^17.0.2 -", "apps/web:zod ~3.1.0 -"]);
        let mut new = yaml.to_string();
        assert!(set_catalog(Some(&mut new), &mut json!({}), "", "qs", "6.7.3") && set_catalog(Some(&mut new), &mut json!({}), "old", "react", "^17.0.9") && set_catalog(Some(&mut new), &mut json!({}), "", "@x/y", "^2.0.0"));
        assert_eq!(new, yaml.replace("6.7.0 # why", "6.7.3 # why").replace("^17.0.2", "^17.0.9").replace("\"^1.0.0\"", "\"^2.0.0\""));
        assert!(!set_catalog(Some(&mut new), &mut json!({}), "old", "qs", "1.0.0"));

        let mut top = json!({ "workspaces": { "packages": ["apps/*"], "catalog": { "qs": "6.7.0" }, "catalogs": { "old": { "react": "^17.0.2" } } } });
        assert_eq!(catalogs("", &top).len(), 2);
        assert!(set_catalog(None, &mut top, "", "qs", "6.7.3") && set_catalog(None, &mut top, "old", "react", "^17.0.9") && !set_catalog(None, &mut top, "old", "qs", "1.0.0"));
        assert_eq!((&top["workspaces"]["catalog"]["qs"], &top["workspaces"]["catalogs"]["old"]["react"]), (&json!("6.7.3"), &json!("^17.0.9")));
    }

    #[cfg(unix)]
    #[test]
    fn finds_the_workspace_above() {
        let tmp = crate::store::TempDir::new();
        for (f, text) in [("package.json", r#"{"workspaces":["apps/*"]}"#), ("apps/web/package.json", "{}"), ("other/package.json", "{}")] {
            std::fs::create_dir_all(tmp.0.join(f).parent().unwrap()).unwrap();
            std::fs::write(tmp.0.join(f), text).unwrap();
        }
        let host = crate::host::LocalHost::at(tmp.0.join("host"));
        let at = |f: &str| above(&host, &tmp.0.join(f).display().to_string());
        assert_eq!((at("apps/web"), at("other"), at("")), (Some(tmp.0.display().to_string()), None, None));
        assert_eq!(of(&host, &tmp.0.display().to_string()).unwrap().iter().map(Member::file).collect::<Vec<_>>(), ["package.json", "apps/web/package.json"]);
    }
}
