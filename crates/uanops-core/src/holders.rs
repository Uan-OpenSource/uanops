//! Why a fixed version cannot simply be taken: which installed packages accept only older ones, read off the lockfile.
use crate::managers;
use crate::packages::version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A package that keeps another one at an older version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub package: String,
    pub version: String,
    /// The range it asks for.
    pub accepts: String,
    /// What the project asks for itself that brings it in; the package itself when that is so.
    pub through: String,
    pub through_version: String,
    /// The newest version of `through`; None when that is not known.
    pub newest: Option<String>,
}

type Copy = (String, String);
/// One package asking for another. pnpm's lockfile leaves out the range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Need { pub by: Copy, pub of: Copy, pub range: Option<String> }

/// Whether a range in a package.json lets a version in. None for what is not a range, such as a tag or an address.
pub(crate) fn accepts(range: &str, v: &str) -> Option<bool> {
    let r = range.strip_prefix("npm:").unwrap_or(range);
    let r = r.get(1..).and_then(|x| x.split_once('@')).map_or(r, |x| x.1);
    let v = version(v).0;
    let mut any = false;
    for part in r.split("||") {
        any |= in_part(part.trim(), v)?;
    }
    Some(any)
}
fn in_part(part: &str, v: [u64; 3]) -> Option<bool> {
    if let Some((from, to)) = part.split_once(" - ") {
        return Some(within(">=", from.trim(), v)? && within("<=", to.trim(), v)?);
    }
    let (mut all, mut op) = (true, "");
    for word in part.split_whitespace() {
        let at = word.find(|c: char| !"<>=^~".contains(c)).unwrap_or(word.len());
        if at > 0 {
            op = &word[..at];
        }
        if at < word.len() {
            all &= within(op, &word[at..], v)?;
            op = "";
        }
    }
    Some(all)
}
fn within(op: &str, word: &str, v: [u64; 3]) -> Option<bool> {
    let word = word.trim_start_matches('v').split(['+', '-']).next()?;
    let mut n = [None; 3];
    for (i, x) in word.split('.').enumerate() {
        *n.get_mut(i)? = if ["x", "X", "*"].contains(&x) { None } else { Some(x.parse::<u64>().ok()?) };
    }
    let [Some(a), b, c] = n else { return Some(true) };
    let low = [a, b.unwrap_or(0), c.unwrap_or(0)];
    // The first version after everything the word stands for: `1.2` is all of 1.2.x.
    let next = match (b, c) { (None, _) => [a + 1, 0, 0], (Some(b), None) => [a, b + 1, 0], (Some(b), Some(c)) => [a, b, c + 1] };
    let end = match (op, b, c) {
        ("^", None, _) => [a + 1, 0, 0],
        ("^", ..) if a > 0 => [a + 1, 0, 0],
        ("^", Some(b), c) if b > 0 || c.is_none() => [0, b + 1, 0],
        ("~", Some(b), _) => [a, b + 1, 0],
        _ => next,
    };
    Some(match op {
        ">=" => v >= low,
        ">" => v >= next,
        "<" => v < low,
        "<=" => v < next,
        "" | "=" | "^" | "~" => v >= low && v < end,
        _ => return None,
    })
}

/// Whether a step is one that packages do not promise to survive: a new major, or a new minor before 1.0.
pub(crate) fn leap(from: &str, to: &str) -> bool {
    let ([a, b, _], [x, y, _]) = (version(from).0, version(to).0);
    a != x || a == 0 && b != y
}

/// Who asks for whom in a lockfile. Empty when it cannot be read; the scan says so elsewhere.
pub(crate) fn needs(lock: &str, manager: &str) -> Vec<Need> {
    let mut out = match manager {
        "npm" => npm(lock),
        "pnpm" => pnpm(lock),
        _ => managers::needs(lock),
    };
    out.sort_by(|a, b| (&a.by, &a.of).cmp(&(&b.by, &b.of)));
    out.dedup();
    out
}

fn npm(lock: &str) -> Vec<Need> {
    let lock: Value = serde_json::from_str(lock).unwrap_or_default();
    let Some(all) = lock["packages"].as_object() else { return Vec::new() };
    let copy = |key: &str, v: &Value| Some((v["name"].as_str().or(key.rsplit_once("node_modules/").map(|x| x.1))?.to_string(), v["version"].as_str()?.to_string()));
    let mut out = Vec::new();
    for (key, v) in all.iter().filter(|(k, v)| k.contains("node_modules/") && v["link"] != true) {
        let Some(by) = copy(key, v) else { continue };
        for (name, range) in ["dependencies", "optionalDependencies"].iter().filter_map(|s| v[*s].as_object()).flatten() {
            // Node looks in its own folder first, then in those above.
            let mut from = key.as_str();
            let of = loop {
                let at = if from.is_empty() { format!("node_modules/{name}") } else { format!("{from}/node_modules/{name}") };
                if let Some(v) = all.get(&at) { break copy(&at, v) }
                if from.is_empty() { break None }
                from = from.rfind("node_modules/").map_or("", |i| from[..i].trim_end_matches('/'));
            };
            out.extend(of.map(|of| Need { by: by.clone(), of, range: range.as_str().map(String::from) }));
        }
    }
    out
}

fn pnpm(lock: &str) -> Vec<Need> {
    let says = if lock.lines().any(|l| l == "snapshots:") { "snapshots:" } else { "packages:" };
    // `/name@1.0.0(peer@2.0.0)`, with quotes around names that begin with an @.
    let copy = |s: &str| {
        let s = s.trim_matches('\'').trim_start_matches('/');
        s.split('(').next().unwrap_or(s).rsplit_once('@').filter(|x| !x.0.is_empty()).map(|(n, v)| (n.to_string(), v.to_string()))
    };
    let (mut section, mut group, mut by) = (false, false, None);
    let mut out = Vec::new();
    for line in lock.lines().filter(|l| !l.trim().is_empty()) {
        let (depth, word) = (line.len() - line.trim_start().len(), line.trim());
        match depth {
            0 => section = word == says,
            2 if section => (by, group) = (copy(word.trim_end_matches("{}").trim_end().trim_end_matches(':')), false),
            4 if section => group = ["dependencies:", "optionalDependencies:"].contains(&word),
            6 if section && group => {
                let (Some(by), Some((name, v))) = (&by, word.split_once(": ")) else { continue };
                let plain = v.trim_matches('\'').split('(').next().unwrap_or(v);
                let digit = |v: &str| v.starts_with(|c: char| c.is_ascii_digit());
                let of = if digit(plain) { Some((name.trim_matches('\'').to_string(), plain.to_string())) } else { copy(v).filter(|c| digit(&c.1)) };
                out.extend(of.map(|of| Need { by: by.clone(), of, range: None }));
            }
            _ => {}
        }
    }
    out
}

/// The packages that do not let `to` in the place of this copy. `asked` is what the project asks for itself. `range` finds
/// what the lockfile leaves out.
pub(crate) fn holders(needs: &[Need], asked: &BTreeSet<Copy>, copy: &Copy, to: &str, range: &dyn Fn(&Need) -> Option<String>) -> Vec<Holder> {
    let mut up: BTreeMap<&Copy, Vec<&Copy>> = BTreeMap::new();
    for n in needs {
        up.entry(&n.of).or_default().push(&n.by);
    }
    let through = |from: &Copy| {
        let (mut seen, mut queue) = (BTreeSet::from([from.clone()]), VecDeque::from([from.clone()]));
        while let Some(c) = queue.pop_front() {
            if asked.contains(&c) {
                return c;
            }
            queue.extend(up.get(&c).into_iter().flatten().filter(|b| seen.insert((**b).clone())).map(|b| (*b).clone()));
        }
        from.clone()
    };
    let mut out: Vec<Holder> = needs.iter().filter(|n| n.of == *copy).filter_map(|n| {
        let accepted = n.range.clone().or_else(|| range(n))?;
        if accepts(&accepted, to)? {
            return None;
        }
        let (name, v) = through(&n.by);
        Some(Holder { package: n.by.0.clone(), version: n.by.1.clone(), accepts: accepted, through: name, through_version: v, newest: None })
    }).collect();
    // What the project itself asks for says the most.
    out.sort_by_key(|h| (h.package != h.through, h.through.clone(), h.package.clone()));
    out.dedup();
    out
}

/// "Held back by cheerio 1.2.0".
pub fn brief(all: &[Holder]) -> Option<String> {
    let h = all.first()?;
    let more = all.iter().map(|h| &h.through).collect::<BTreeSet<_>>().len() - 1;
    Some(format!("Held back by {} {}{}", h.through, h.through_version, if more > 0 { format!(" and {more} more") } else { String::new() }))
}

/// The whole reason, and what can be done.
pub fn reason(all: &[Holder], package: &str, to: &str) -> Option<String> {
    let h = all.first()?;
    let own = h.package == h.through;
    let mut out = format!("{} {} accepts only {package} {}, so {to} does not fit. ", h.package, h.version, h.accepts);
    out += &match &h.newest {
        Some(n) if crate::packages::compare(n, &h.through_version).is_gt() => format!("{}{} {n} is out and may accept it: try that update first. ", if own { String::new() } else { format!("It comes with {} {}. ", h.through, h.through_version) }, h.through),
        Some(_) if own => format!("There is no newer {}. ", h.package),
        Some(_) => format!("It comes with {} {}, the newest there is. ", h.through, h.through_version),
        None if own => String::new(),
        None => format!("It comes with {} {}. ", h.through, h.through_version),
    };
    let others: BTreeSet<&str> = all.iter().map(|x| x.through.as_str()).filter(|t| *t != h.through).collect();
    if !others.is_empty() {
        out += &format!("Also held back by {}. ", others.into_iter().collect::<Vec<_>>().join(", "));
    }
    Some(out + &format!("Forcing {to} with an override may break {}.", h.package))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(n: &str, v: &str) -> Copy { (n.into(), v.into()) }

    #[test]
    fn ranges_of_package_json() {
        for (range, yes, no) in [
            ("^3.2.2", "3.9.0", "4.1.0"), ("^3.2.2", "3.2.2", "3.2.1"), ("^0.2.3", "0.2.9", "0.3.0"), ("^0.0.3", "0.0.3", "0.0.4"), ("^0", "0.9.0", "1.0.0"), ("^0.0", "0.0.9", "0.1.0"),
            ("~1.2.3", "1.2.9", "1.3.0"), ("~1", "1.9.0", "2.0.0"), ("1.2.3", "1.2.3", "1.2.4"), ("=1.2.3", "1.2.3", "1.2.2"), ("1.x", "1.9.9", "2.0.0"), ("1.2", "1.2.7", "1.3.0"),
            (">=1.0.0 <2", "1.5.0", "2.0.0"), (">= 1.0.0 < 2.0.0", "1.0.0", "2.0.0"), (">1.2", "1.3.0", "1.2.9"), ("<=1.2", "1.2.9", "1.3.0"), ("1.2.3 - 2.3", "2.3.9", "2.4.0"),
            ("^1.0.0 || ^3.0.0", "3.1.0", "2.0.0"), ("npm:^4.0.2", "4.1.2", "3.0.0"), ("npm:@x/real@^2.0.0", "2.1.0", "3.0.0"), ("^2.0.0-rc.1", "2.1.0", "3.0.0"),
        ] {
            assert_eq!((accepts(range, yes), accepts(range, no)), (Some(true), Some(false)), "{range}");
        }
        assert!(["*", "", "x"].iter().all(|r| accepts(r, "9.0.0") == Some(true)));
        assert!(["latest", "workspace:*", "github:a/b", "https://x/y.tgz", "file:../x"].iter().all(|r| accepts(r, "1.0.0").is_none()));
        assert!(leap("3.2.2", "4.1.0") && leap("0.2.0", "0.3.0") && !leap("8.4.31", "8.5.10"));
    }

    const NPM: &str = r#"{"packages":{"":{"dependencies":{"cheerio":"^1"}},
        "node_modules/cheerio":{"version":"1.2.0","dependencies":{"domutils":"^3.2.2","htmlparser2":"^10"}},
        "node_modules/htmlparser2":{"version":"10.1.0","dependencies":{"domutils":"^3.2.2"}},
        "node_modules/domutils":{"version":"3.2.2"},
        "node_modules/clean":{"version":"2.0.0","dependencies":{"new-parser":"^12"}},
        "node_modules/new-parser":{"version":"12.0.0","dependencies":{"domutils":"^4.0.2"}},
        "node_modules/new-parser/node_modules/domutils":{"version":"4.0.2"}}}"#;

    #[test]
    fn who_holds_a_package_back() {
        let asked = BTreeSet::from([c("cheerio", "1.2.0"), c("clean", "2.0.0")]);
        let all = needs(NPM, "npm");
        let mut held = holders(&all, &asked, &c("domutils", "3.2.2"), "4.1.0", &|_| None);
        assert_eq!(held.iter().map(|h| (h.package.as_str(), h.through.as_str())).collect::<Vec<_>>(), [("cheerio", "cheerio"), ("htmlparser2", "cheerio")]);
        assert!(holders(&all, &asked, &c("domutils", "4.0.2"), "4.1.0", &|_| None).is_empty(), "the copy that can be updated");
        assert_eq!(brief(&held).unwrap(), "Held back by cheerio 1.2.0");
        held[0].newest = Some("1.2.0".into());
        assert_eq!(reason(&held, "domutils", "4.1.0").unwrap(), "cheerio 1.2.0 accepts only domutils ^3.2.2, so 4.1.0 does not fit. There is no newer cheerio. Forcing 4.1.0 with an override may break cheerio.");
        held[0].newest = Some("1.3.0".into());
        assert!(reason(&held, "domutils", "4.1.0").unwrap().contains("cheerio 1.3.0 is out and may accept it"));
        assert!(reason(&held[1..], "domutils", "4.1.0").unwrap().contains("It comes with cheerio 1.2.0. "));
        assert_eq!((brief(&[]), needs("", "npm").len(), needs("junk", "pnpm").len()), (None, 0, 0));
    }

    #[test]
    fn who_needs_whom_in_other_lockfiles() {
        let of = |n: &Need| format!("{}@{} {}@{} {}", n.by.0, n.by.1, n.of.0, n.of.1, n.range.as_deref().unwrap_or("-"));
        let told = |lock: &str, m: &str| needs(lock, m).iter().map(of).collect::<Vec<_>>();
        let nine = "lockfileVersion: '9.0'\n\npackages:\n\n  a@1.0.0:\n    resolution: {integrity: x}\n\nsnapshots:\n\n  '@x/a@1.0.0(b@2.0.0)':\n    dependencies:\n      '@x/c': 3.0.0\n      b: 2.0.0(@x/c@3.0.0)\n      alias: '@y/real@3.1.0'\n      near: link:../near\n    optionalDependencies:\n      d: 4.0.0\n    transitivePeerDependencies:\n      - e\n\n  b@2.0.0(@x/c@3.0.0): {}\n";
        assert_eq!(told(nine, "pnpm"), ["@x/a@1.0.0 @x/c@3.0.0 -", "@x/a@1.0.0 @y/real@3.1.0 -", "@x/a@1.0.0 b@2.0.0 -", "@x/a@1.0.0 d@4.0.0 -"]);
        let six = "lockfileVersion: '6.0'\n\npackages:\n\n  /a@1.0.0:\n    resolution: {integrity: x}\n    dependencies:\n      b: 2.0.0\n    dev: false\n";
        assert_eq!(told(six, "pnpm"), ["a@1.0.0 b@2.0.0 -"]);
        let classic = "a@^1.0.0:\n  version \"1.0.0\"\n  resolved \"https://r/a/-/a-1.0.0.tgz\"\n  dependencies:\n    \"@x/b\" \"^2.0.0\"\n    c \"~3.0.0\"\n\n\"@x/b@^2.0.0\":\n  version \"2.1.0\"\n  resolved \"https://r/b/-/b-2.1.0.tgz\"\n\nc@^3, c@~3.0.0:\n  version \"3.0.4\"\n  resolved \"https://r/c/-/c-3.0.4.tgz\"\n";
        assert_eq!(told(classic, "yarn"), ["a@1.0.0 @x/b@2.1.0 ^2.0.0", "a@1.0.0 c@3.0.4 ~3.0.0"]);
        let berry = "__metadata:\n  version: 8\n\n\"a@npm:^1.0.0\":\n  version: 1.0.0\n  resolution: \"a@npm:1.0.0\"\n  dependencies:\n    \"@x/b\": \"npm:^2.0.0\"\n  peerDependencies:\n    z: \"*\"\n  languageName: node\n\n\"@x/b@npm:^2.0.0\":\n  version: 2.1.0\n  resolution: \"@x/b@npm:2.1.0\"\n";
        assert_eq!(told(berry, "yarn"), ["a@1.0.0 @x/b@2.1.0 npm:^2.0.0"]);
        let bun = r#"{"packages":{"a":["a@1.0.0","",{"dependencies":{"@x/b":"^2.0.0","c":"^3"}},"h"],"@x/b":["@x/b@1.0.0","",{},"h"],"a/@x/b":["@x/b@2.1.0","",{"dependencies":{"c":"^3"}},"h"],"c":["c@3.0.0","",{},"h"],}}"#;
        assert_eq!(told(bun, "bun"), ["@x/b@2.1.0 c@3.0.0 ^3", "a@1.0.0 @x/b@2.1.0 ^2.0.0", "a@1.0.0 c@3.0.0 ^3"]);
    }
}
