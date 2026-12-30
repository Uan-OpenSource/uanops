//! Findings about overrides that are false: the evidence, and the person's word that one is.
use crate::packages::now_ms;
use crate::tools::Hygiene;
use serde::{Deserialize, Serialize};

type Version = [u64; 3];

/// A plain version. None for a pre-release, for which npm has rules of its own.
fn exact(v: &str) -> Option<Version> {
    let v = v.split('+').next()?;
    let mut n = v.split('.').map(|x| x.parse::<u64>().ok());
    let out = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(out)
}
/// From here up to, not including, there. No end when there is none.
fn bounds(word: &str) -> Option<(Version, Option<Version>)> {
    let at = word.find(|c: char| !"^~<>=".contains(c)).unwrap_or(word.len());
    let (op, v) = (&word[..at], word[at..].strip_prefix('v').unwrap_or(&word[at..]));
    let mut parts: Vec<u64> = Vec::new();
    let mut open = false;
    for x in v.split('.') {
        if ["", "x", "X", "*"].contains(&x) { open = true } else if open { return None } else { parts.push(x.parse().ok()?) }
    }
    if parts.len() > 3 || (v.is_empty() && !op.is_empty()) {
        return None;
    }
    let from = [0, 1, 2].map(|i| parts.get(i).copied().unwrap_or(0));
    // The first version after everything that shares its first `n` numbers.
    let after = |n: usize| -> Option<Version> {
        let mut to = [0; 3];
        to[..n].copy_from_slice(&from[..n]);
        *to[..n].last_mut()? += 1;
        Some(to)
    };
    let said = parts.len();
    Some(match op {
        "" | "=" => (from, after(said)),
        "^" => (from, after(from.iter().position(|x| *x > 0).map_or(said, |i| (i + 1).min(said)))),
        "~" => (from, after(said.min(2))),
        ">=" => (from, None),
        ">" => (after(said)?, None),
        "<" => ([0; 3], Some(from)),
        "<=" => ([0; 3], after(said)),
        _ => return None,
    })
}
/// Whether npm's notation for ranges allows this version. None when this does not know: that is no proof of anything.
pub fn allows(range: &str, version: &str) -> Option<bool> {
    let v = exact(version)?;
    let mut any = false;
    for part in range.split("||") {
        // `>= 1.0.0` is one word, and `1 - 2` is not read.
        let mut words: Vec<String> = Vec::new();
        for w in part.split_whitespace() {
            match words.last_mut().filter(|l| l.ends_with(['<', '>', '=', '^', '~'])) {
                Some(l) => l.push_str(w),
                None => words.push(w.into()),
            }
        }
        let mut all = true;
        for w in &words {
            let (from, to) = bounds(w)?;
            all &= v >= from && to.is_none_or(|t| v < t);
        }
        any |= all;
    }
    Some(any)
}

/// What a key of an override limits it to: `^10` for `minimatch@^10`. Nothing when it holds for every version, and None when
/// it also names a parent, about which this can prove nothing.
pub fn selector(key: &str, package: &str) -> Option<Option<String>> {
    let rest = key.strip_prefix(package)?;
    if rest.is_empty() { Some(None) } else { rest.strip_prefix('@').filter(|r| !r.is_empty()).map(|r| Some(r.to_string())) }
}

/// What speaks for and against a finding.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// The override as written: `minimatch@^10`, and what it forces.
    pub key: String,
    pub to: String,
    /// The versions of the package in the lockfile, and those the override is about.
    pub copies: Vec<String>,
    pub about: Vec<String>,
    /// As in "CVE Lite 1.50.0" and "pnpm".
    pub tool: String,
    pub manager: String,
    /// Every version the override is about is one it allows, and what the tool complains of are the others.
    pub proven: bool,
    /// From another registry than npm's, as far as the project's .npmrc says. Its name stays out of a report.
    #[serde(default)]
    pub private: bool,
}

/// Whether an .npmrc has this package come from somewhere else than npm's own registry.
pub fn private(npmrc: &str, package: &str) -> bool {
    let scope = package.split_once('/').map(|x| x.0).filter(|s| s.starts_with('@'));
    let mut from = [None, None];
    for (k, v) in npmrc.lines().filter_map(|l| l.trim().split_once('=')) {
        let (k, v) = (k.trim(), v.trim().trim_matches('"').to_string());
        if k == "registry" { from[1] = Some(v) } else if scope.is_some_and(|s| k.strip_suffix(":registry") == Some(s)) { from[0] = Some(v) }
    }
    from.into_iter().flatten().next().is_some_and(|r| !r.starts_with("https://registry.npmjs.org"))
}

/// Compares what a finding complains of with what the override is about. `fits`: what is installed is what the lockfile says.
pub fn weigh(h: &Hygiene, key: &str, to: &str, copies: &[String], fits: bool) -> Evidence {
    let mut e = Evidence { key: key.into(), to: to.into(), copies: copies.to_vec(), ..Default::default() };
    let Some(only) = selector(key, &h.package) else { return e };
    let Some(range) = &only else {
        e.about = e.copies.clone();
        return e;
    };
    let held: Option<Vec<bool>> = copies.iter().map(|c| allows(range, c)).collect();
    let Some(held) = held else { return e };
    e.about = copies.iter().zip(&held).filter(|(_, h)| **h).map(|(c, _)| c.clone()).collect();
    // Something the lockfile does not name lies about on disk: another matter.
    let named: Vec<&str> = h.details.split(|c: char| !(c.is_ascii_alphanumeric() || ".-+".contains(c))).map(|w| w.trim_end_matches('.')).filter(|w| exact(w).is_some()).collect();
    let known = named.iter().all(|n| copies.iter().any(|c| c == n) || to.contains(n) || range.contains(n));
    let wrong: Vec<Option<bool>> = copies.iter().map(|c| allows(to, c)).collect();
    e.proven = h.rule == "OA008" && fits && known && wrong.contains(&Some(false))
        && wrong.iter().zip(&held).all(|(right, about)| *right == Some(true) || (*right == Some(false) && !about));
    e
}

/// The person's word that a finding is false, for one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub rule: String,
    pub package: String,
    pub reason: String,
    pub at_ms: u64,
    /// What it was said about. With anything else the finding counts again.
    pub key: String,
    pub to: String,
    pub about: Vec<String>,
    pub says: String,
}
impl Mark {
    /// None for a finding without evidence, such as one about a package and not an override.
    pub fn new(h: &Hygiene, reason: &str) -> Option<Mark> {
        let e = h.evidence.as_ref()?;
        Some(Mark { rule: h.rule.clone(), package: h.package.clone(), reason: reason.trim().into(), at_ms: now_ms(), key: e.key.clone(), to: e.to.clone(), about: e.about.clone(), says: h.message.clone() })
    }
    pub fn covers(&self, h: &Hygiene) -> bool {
        h.evidence.as_ref().is_some_and(|e| (&self.rule, &self.package, &self.key, &self.to, &self.about, &self.says) == (&h.rule, &h.package, &e.key, &e.to, &e.about, &h.message))
    }
}

/// The findings that count, and the ones the person called false alarms with their word on it.
pub fn sorted<'a>(all: &'a [Hygiene], marks: &'a [Mark]) -> (Vec<&'a Hygiene>, Vec<(&'a Hygiene, &'a Mark)>) {
    let (mut real, mut not) = (Vec::new(), Vec::new());
    for h in all {
        match marks.iter().find(|m| m.covers(h)) {
            Some(m) => not.push((h, m)),
            None => real.push(h),
        }
    }
    (real, not)
}

/// The report for the makers of the tool, as its title and text. Nothing in it says which project it is from, and the name of
/// a package from another registry is left out.
pub fn report(h: &Hygiene, reason: &str) -> Option<(String, String)> {
    let e = h.evidence.as_ref()?;
    let hide = |t: &str| if e.private { t.replace(&h.package, "a-private-package") } else { t.to_string() };
    let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
    let title = format!("{}: false positive for the override `{}`", h.rule, hide(&e.key));
    let mut out = format!("**Override:** `\"{}\": \"{}\"`\n**In the lockfile:** {}\n**The override is about:** {}\n**Tool:** {}\n**Package manager:** {}\n\n**It says:** {}\n", hide(&e.key), hide(&e.to), list(&e.copies), list(&e.about), e.tool, e.manager, hide(&h.message));
    if !h.details.is_empty() {
        out += &format!("\n> {}\n", hide(&h.details).replace('\n', "\n> "));
    }
    if e.proven {
        out += "\nEvery version the override is about is one it allows. The other versions are outside the part after the `@`, so the override does not hold for them.\n";
    }
    if !reason.trim().is_empty() {
        out += &format!("\n{}\n", hide(reason.trim()));
    }
    Some((title, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::Severity;

    #[test]
    fn reads_ranges_as_npm_does_or_not_at_all() {
        for (range, yes, no) in [
            ("^10", "10.9.0", "11.0.0"), ("^1.2.3", "1.9.0", "1.2.2"), ("^0.2.3", "0.2.9", "0.3.0"), ("^0.0.3", "0.0.3", "0.0.4"), ("^0", "0.9.0", "1.0.0"), ("^0.0", "0.0.9", "0.1.0"),
            ("~1.2.3", "1.2.9", "1.3.0"), ("~1", "1.9.0", "2.0.0"), ("1.x", "1.4.0", "2.0.0"), ("1.2", "1.2.7", "1.3.0"), ("=1.2.3", "1.2.3", "1.2.4"),
            ("<6.3.2", "6.3.1", "6.3.2"), ("<=6.3", "6.3.9", "6.4.0"), (">6", "7.0.0", "6.9.9"), (">=1.1.21 <2", "1.1.21", "5.0.12"), (">= 1.0.0 < 2.0.0", "1.5.0", "2.0.0"), ("^3 || ^5", "5.1.0", "4.0.0"),
        ] {
            assert_eq!((allows(range, yes), allows(range, no)), (Some(true), Some(false)), "{range}");
        }
        assert_eq!((allows("*", "3.0.0"), allows("", "3.0.0")), (Some(true), Some(true)));
        for range in ["1 - 2", "latest", "npm:other@1", "^1.0.0-rc.1", "workspace:*", ">=", "1.x.3"] {
            assert_eq!(allows(range, "1.0.0"), None, "{range}");
        }
        assert_eq!(allows("^1", "1.0.0-rc.1"), None);
    }

    fn found(package: &str, details: &str) -> Hygiene {
        Hygiene { rule: "OA008".into(), severity: Severity::Critical, package: package.into(), message: "Override floor not applied - vulnerable copy still on disk".into(), details: details.into(), url: None, mend: None, reinstall: false, evidence: None }
    }
    fn v(all: &[&str]) -> Vec<String> {
        all.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_mark_holds_for_what_it_was_said_about() {
        let with = |key: &str, copies: &[&str], message: &str, private: bool| {
            let mut h = Hygiene { message: message.into(), ..found("@reef/net", "@reef/net 3.1.5 is below the floor.") };
            h.evidence = Some(Evidence { tool: "CVE Lite 1.50.0".into(), manager: "pnpm".into(), private, ..weigh(&h, key, "11.0.10", &v(copies), true) });
            h
        };
        let h = with("@reef/net@>=10", &["3.1.5", "11.0.10"], "Not applied", true);
        let m = Mark::new(&h, " It is not about 3.x ").unwrap();
        assert!(m.covers(&h) && m.reason == "It is not about 3.x");
        assert!(m.covers(&with("@reef/net@>=10", &["3.2.0", "11.0.10"], "Not applied", true)), "a version it is not about");
        for other in [with("@reef/net@>=9", &["3.1.5", "11.0.10"], "Not applied", true), with("@reef/net@>=10", &["3.1.5", "10.0.0", "11.0.10"], "Not applied", true), with("@reef/net@>=10", &["3.1.5", "11.0.10"], "Something else", true)] {
            assert!(!m.covers(&other), "{other:?}");
        }
        assert!(Mark::new(&found("x", ""), "").is_none());
        let all = [h.clone(), with("@reef/net@>=9", &["3.1.5"], "Not applied", true)];
        let marks = [m];
        let (real, not) = sorted(&all, &marks);
        assert_eq!((real.len(), not.len()), (1, 1));

        let (title, text) = report(&h, "Seen with @reef/net").unwrap();
        assert!(!title.contains("reef") && !text.contains("reef") && title.contains("a-private-package@>=10") && text.contains("outside the part after the `@`"), "{title}\n{text}");
        assert!(report(&with("@reef/net@>=10", &["3.1.5"], "", false), "").unwrap().0.contains("@reef/net@>=10"));
        let rc = "registry=https://registry.npmjs.org/\n@reef:registry = https://npm.pkg.example.com\n";
        assert!(private(rc, "@reef/net") && !private(rc, "net") && !private("", "@reef/net") && private("registry=http://10.0.0.1/", "net"));
    }

    #[test]
    fn proves_only_what_is_certain() {
        let proven = |key: &str, to: &str, copies: &[&str]| weigh(&found("minimatch", "minimatch 3.1.5 is below the floor."), key, to, &v(copies), true).proven;
        let h = found("minimatch", "minimatch 3.1.5 is below the floor.");
        let e = weigh(&h, "minimatch@^10", "11.0.10", &v(&["3.1.5", "11.0.10"]), true);
        assert_eq!((e.about, e.proven), (v(&[]), true), "every 10 became 11.0.10, and 3.1.5 is none of its business");
        assert!(proven("minimatch@>=10", "11.0.10", &["3.1.5", "11.0.10"]));
        assert!(!proven("minimatch@>=10", "11.0.10", &["3.1.5", "10.0.1", "11.0.10"]), "one it is about was left");
        assert!(!proven("minimatch", "11.0.10", &["3.1.5", "11.0.10"]), "it is about every version");
        assert!(!proven("glob>minimatch@>=10", "11.0.10", &["3.1.5", "11.0.10"]) && !proven("minimatch@next", "11.0.10", &["3.1.5", "11.0.10"]));
        assert!(!weigh(&h, "minimatch@>=10", "11.0.10", &v(&["3.1.5", "11.0.10"]), false).proven, "what is installed is something else");
        assert!(!weigh(&found("minimatch", "10.0.2 is on disk"), "minimatch@>=10", "11.0.10", &v(&["3.1.5", "11.0.10"]), true).proven, "not in the lockfile");
    }
}
