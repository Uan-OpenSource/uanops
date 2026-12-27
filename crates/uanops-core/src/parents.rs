//! Finds the update of a package the project asks for itself that brings the fix of another one along, so that nothing has
//! to be forced. npm works this out in its own audit; pnpm, Yarn and Bun do not.
use crate::holders::{accepts, leap, Need};
use crate::packages::compare;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

type Copy = (String, String);

/// The releases of a package that can be taken, and what each asks for.
pub(crate) struct About { latest: Option<String>, versions: BTreeMap<String, BTreeMap<String, String>> }

impl About {
    pub fn read(v: &Value) -> Option<About> {
        let asks = |v: &Value| ["dependencies", "optionalDependencies"].iter().filter_map(|s| v[*s].as_object()).flatten()
            .filter_map(|(n, r)| Some((n.clone(), r.as_str()?.to_string()))).collect();
        let versions = v["versions"].as_object()?.iter().filter(|(n, v)| !n.contains('-') && v["deprecated"].is_null()).map(|(n, v)| (n.clone(), asks(v))).collect();
        Some(About { latest: v["dist-tags"]["latest"].as_str().map(String::from), versions })
    }
    /// What an install would pick: the version tagged as latest if it fits, otherwise the highest that does.
    fn best(&self, fits: &dyn Fn(&str) -> bool) -> Option<&String> {
        let ok = |v: &&String| fits(v);
        self.latest.as_ref().filter(|l| self.versions.contains_key(*l)).filter(ok).or_else(|| self.versions.keys().filter(ok).max_by(|a, b| compare(a, b)))
    }
}

/// Everything above or below these copies, they themselves included.
fn spread(needs: &[Need], from: impl IntoIterator<Item = Copy>, up: bool) -> BTreeSet<Copy> {
    let mut next: BTreeMap<&Copy, Vec<&Copy>> = BTreeMap::new();
    for n in needs {
        let (a, b) = if up { (&n.of, &n.by) } else { (&n.by, &n.of) };
        next.entry(a).or_default().push(b);
    }
    let mut queue: VecDeque<Copy> = from.into_iter().collect();
    let mut seen: BTreeSet<Copy> = queue.iter().cloned().collect();
    while let Some(c) = queue.pop_front() {
        queue.extend(next.get(&c).into_iter().flatten().filter(|n| seen.insert((**n).clone())).map(|n| (*n).clone()));
    }
    seen
}
fn copies<'a>(needs: &'a [Need], name: &'a str) -> impl Iterator<Item = &'a Copy> {
    needs.iter().map(|n| &n.of).filter(move |c| c.0 == name)
}

/// The packages the project asks for that bring in a copy older than `safe`.
pub(crate) fn above(needs: &[Need], asked: &BTreeSet<Copy>, package: &str, safe: &str) -> BTreeSet<Copy> {
    let bad: BTreeSet<Copy> = copies(needs, package).filter(|c| compare(&c.1, safe).is_lt()).cloned().collect();
    spread(needs, bad, true).intersection(asked).cloned().collect()
}

/// The newest version of `parent` that its users can take without a new major version, and which of the packages in `bad`,
/// each with its lowest safe version, are then fine, with the lowest version there will be of them. `look` asks the registry.
///
/// What is in the lockfile already stays there as long as it fits, so a parent that merely allows the fix does not count.
pub(crate) fn raise(needs: &[Need], parent: &Copy, bad: &BTreeMap<String, String>, look: &dyn Fn(&str) -> Option<Arc<About>>) -> Option<(String, BTreeMap<String, Option<String>>)> {
    let old = spread(needs, bad.iter().flat_map(|(n, safe)| copies(needs, n).filter(|c| compare(&c.1, safe).is_lt()).cloned()), true);
    let between: BTreeSet<String> = spread(needs, [parent.clone()], false).intersection(&old).map(|c| c.0.clone()).collect();
    // More than that is a lot to ask for one fix.
    if between.len() > 40 {
        return None;
    }
    let to = look(&parent.0)?.best(&|v| compare(v, &parent.1).is_gt() && !leap(&parent.1, v))?.clone();
    let locked: BTreeSet<&Copy> = needs.iter().flat_map(|n| [&n.by, &n.of]).collect();
    let mut queue = VecDeque::from([(parent.0.clone(), to.clone())]);
    let mut there: BTreeSet<Copy> = queue.iter().cloned().collect();
    while let Some(c) = queue.pop_front() {
        let mut below = Vec::new();
        if locked.contains(&c) {
            below.extend(needs.iter().filter(|n| n.by == c).map(|n| n.of.clone()));
        } else {
            for (name, range) in look(&c.0)?.versions.get(&c.1)?.iter().filter(|(n, _)| between.contains(*n)) {
                accepts(range, "0.0.0")?;
                let fits = |v: &str| accepts(range, v) == Some(true);
                let kept = locked.iter().filter(|l| l.0 == *name && fits(&l.1)).map(|l| &l.1).min_by(|a, b| compare(a, b)).cloned();
                let v = match kept { Some(v) => v, None => look(name)?.best(&fits)?.clone() };
                below.push((name.clone(), v));
            }
        }
        queue.extend(below.into_iter().filter(|b| there.insert(b.clone())));
    }
    let fine = bad.iter().filter_map(|(name, safe)| {
        let lowest = there.iter().filter(|c| c.0 == *name).map(|c| &c.1).min_by(|a, b| compare(a, b)).cloned();
        lowest.as_ref().is_none_or(|v| compare(v, safe).is_ge()).then(|| (name.clone(), lowest))
    }).collect();
    Some((to, fine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn copy(s: &str) -> Copy {
        let (n, v) = s.split_once('@').unwrap();
        (n.into(), v.into())
    }

    #[test]
    fn a_newer_parent_brings_the_fix_along() {
        let needs: Vec<Need> = [("web@4.0.0", "body@1.0.0"), ("web@4.0.0", "static@1.0.0"), ("static@1.0.0", "send@0.17.0"), ("web@4.0.0", "loose@1.0.0"), ("other@1.0.0", "shared@1.0.0"), ("web@4.0.0", "shared@1.0.0")]
            .map(|(by, of)| Need { by: copy(by), of: copy(of), range: None }).into();
        let asked = BTreeSet::from([copy("web@4.0.0"), copy("other@1.0.0")]);
        assert_eq!(above(&needs, &asked, "send", "0.19.0"), [copy("web@4.0.0")].into());
        assert_eq!(above(&needs, &asked, "shared", "1.1.0").len(), 2);
        assert_eq!(above(&needs, &asked, "send", "0.17.0").len(), 0, "a copy that is safe needs nothing");

        let look = |name: &str| About::read(&match name {
            "web" => json!({ "dist-tags": { "latest": "5.0.0" }, "versions": {
                "4.1.0": { "dependencies": { "body": "~1.0.0" } },
                "4.2.0": { "dependencies": { "body": "~1.2.0", "static": "~1.1.0", "loose": "^1.0.0", "brand-new": "*" } },
                "4.3.0": { "deprecated": "broken" }, "4.4.0-rc.1": {}, "5.0.0": {} } }),
            "body" => json!({ "versions": { "1.2.0": {}, "1.2.5": {}, "1.3.0": {} } }),
            "static" => json!({ "versions": { "1.1.3": { "dependencies": { "send": "0.19.1" } } } }),
            "send" => json!({ "versions": { "0.19.1": {}, "1.0.0": {} } }),
            _ => return None,
        }).map(Arc::new);
        let bad = |all: &[(&str, &str)]| all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let (to, fine) = raise(&needs, &copy("web@4.0.0"), &bad(&[("body", "1.2.1"), ("send", "0.19.0"), ("loose", "1.0.5")]), &look).unwrap();
        assert_eq!(to, "4.2.0", "no new major version, nothing deprecated, no release candidate");
        assert_eq!(fine, [("body".to_string(), Some("1.2.5".to_string())), ("send".into(), Some("0.19.1".into()))].into(), "loose still fits, so the lockfile keeps it");
        assert!(raise(&needs, &copy("web@4.0.0"), &bad(&[("send", "0.20.0")]), &look).unwrap().1.is_empty());
        assert!(raise(&needs, &copy("other@1.0.0"), &bad(&[("shared", "1.1.0")]), &look).is_none(), "nothing is known about it");
    }
}
