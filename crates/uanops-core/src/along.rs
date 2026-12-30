//! What an update brings along: it is made on a copy first, where only the lockfile is worked out. Nothing is installed.
use crate::host::files::{self, Files};
use crate::host::{Cancel, Host};
use crate::needed::{self, Back, Copy, Versions};
use crate::packages::{self, Update};
use crate::patch::{self, Skipped};
use crate::registry::Project;
use crate::tools::{self, Gate};
use crate::{refused, stale, status};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Along {
    /// Of the files it went by, to know when it is out of date.
    pub fingerprint: String,
    /// The updates this is about: package and version.
    pub of: Vec<(String, Option<String>)>,
    /// Other packages with the versions before and after. Empty before for a new one, and after for one that goes.
    pub moves: Vec<(String, String, String)>,
    /// Known vulnerabilities of versions that would come in, or why that could not be looked up.
    pub bad: Result<Vec<Back>, String>,
    /// What cannot be made yet, or goes to an older version, because something is too new.
    pub late: Vec<Skipped>,
}
/// What [`Along::of`] is for these updates.
pub fn about(updates: &[Update]) -> Vec<(String, Option<String>)> {
    updates.iter().map(|u| (u.package.clone(), u.to.clone())).collect()
}
/// Yarn and Bun cannot be asked this way yet.
pub fn can(manager: &str) -> bool {
    ["npm", "pnpm"].contains(&manager)
}

/// The versions there would be after these updates. None when that takes one that is too new, and `limit` forbids those.
fn trial(host: &dyn Host, p: &Project, manager: &'static str, gate: Option<&dyn Gate>, updates: &[Update], limit: bool, cancel: &Cancel) -> Result<Option<Versions>, String> {
    let copy = Copy::of(host, p, manager)?;
    let folder: String = files::ask(host, &Files::Temp)?;
    let r = (|| {
        copy.lay(host, &folder, &[], true)?;
        let forced = patch::put_down(host, &Project { path: folder.clone(), ..p.clone() }, manager, updates)?;
        let more = gate.filter(|_| limit).and_then(|g| patch::only_older(host, p, manager, g.hours(&p.rules), cancel)).map(|l| l.0).unwrap_or_default();
        let run = |argv: &[&str]| -> Result<bool, String> {
            let argv: Vec<String> = argv.iter().map(|a| a.to_string()).chain(more.iter().cloned()).collect();
            let out = needed::settle(host, p, manager, &folder, argv, cancel)?;
            if !more.is_empty() && patch::too_strict(&out) {
                return Ok(false);
            }
            needed::failed(host, p, manager, &out).map_or(Ok(true), Err)
        };
        if !run(needed::command(manager))? {
            return Ok(None);
        }
        // As in the update itself: npm keeps what the lockfile says, whatever a new override asks for.
        if manager == "npm" && !forced.is_empty() && !run(&["npm", "update", "--package-lock-only", "--ignore-scripts", "--no-audit", "--no-fund"].into_iter().chain(forced.iter().map(String::as_str)).collect::<Vec<_>>())? {
            return Ok(None);
        }
        Ok(Some(needed::versions(stale::locked(host, &folder, manager)?)))
    })();
    let _ = files::remove(host, &folder);
    r
}

/// Takes out the updates that bring along something too new for which nothing older fits, so that the others can be made.
/// Also gives the versions there would be with what is left.
pub(crate) fn sift(host: &dyn Host, p: &Project, manager: &'static str, gate: Option<&dyn Gate>, updates: Vec<Update>, cancel: &Cancel) -> Result<(Vec<Update>, Vec<Skipped>, Versions), String> {
    let of = |u: &[Update], limit: bool| trial(host, p, manager, gate, u, limit, cancel);
    if let Some(now) = of(&updates, true)? {
        return Ok((updates, Vec::new(), now));
    }
    let was = needed::versions(stale::locked(host, &p.path, manager)?);
    let gate = gate.ok_or("no gate")?;
    // Which one it is shows when each is tried by itself.
    let alone = status::parallel(&updates, 3, |u| -> Result<Option<Skipped>, String> {
        let one = std::slice::from_ref(u);
        if of(one, true)?.is_some() {
            return Ok(None);
        }
        let more = needed::added(&was, &of(one, false)?.unwrap_or_default());
        let names: Vec<&String> = more.keys().collect();
        let dated: Vec<(String, String, String)> = status::parallel(&names, 6, |n| patch::dates(host, p, n, cancel).map(|d| (n.to_string(), d))).into_iter().flatten()
            .flat_map(|(n, d)| more[&n].iter().filter_map(|v| Some((n.clone(), v.clone(), d.get(v)?.clone()))).collect::<Vec<_>>()).collect();
        let young = if dated.is_empty() { Vec::new() } else { gate.young(host, &p.rules, &dated, cancel)? };
        // None when the gate lets it through all the same, such as an urgent fix.
        Ok(young.into_iter().max_by_key(|y| y.2).map(|(needs, version, until_ms)| Skipped { package: u.package.clone(), needs, version, until_ms, took: None }))
    });
    let (mut keep, mut late) = (Vec::new(), Vec::new());
    for (u, a) in updates.into_iter().zip(alone) {
        match a? {
            Some(k) => late.push(k),
            None => keep.push(u),
        }
    }
    let now = if keep.is_empty() { was } else { match of(&keep, true)? { Some(v) => v, None => of(&keep, false)?.unwrap_or_default() } };
    Ok((keep, late, now))
}

/// What these updates would change besides themselves.
pub fn look(host: &dyn Host, p: &Project, updates: &[Update], cancel: &Cancel) -> Result<Along, String> {
    let (fingerprint, manager) = packages::look(host, &p.path)?;
    let manager = manager.ok_or("it has no lockfile yet")?;
    if !can(manager) {
        return Err(format!("this works with npm and pnpm, not yet with {manager}"));
    }
    let locked = stale::locked(host, &p.path, manager)?;
    refused::before(host, p, locked.iter().map(|x| x.0.clone()))?;
    let was = needed::versions(locked);
    let gate = tools::gate(host, p)?;
    let (keep, mut late) = if gate.is_some() { patch::hold_back(host, p, gate, None, updates, cancel)? } else { (updates.to_vec(), Vec::new()) };
    let now = if keep.is_empty() { was.clone() } else {
        let (_, more, now) = sift(host, p, manager, gate, keep, cancel)?;
        late.extend(more);
        now
    };
    if cancel.is_set() {
        return Err("cancelled".into());
    }
    let new = needed::added(&was, &now);
    let bad = if new.is_empty() { Ok(Vec::new()) } else { needed::known(host, p, &new, cancel) };
    if packages::look(host, &p.path)?.0 != fingerprint {
        return Err("package.json or the lockfile changed meanwhile: look again".into());
    }
    let own: BTreeSet<&str> = updates.iter().map(|u| u.package.as_str()).collect();
    let moves = needed::moved(&was, &now).into_iter().filter(|m| !own.contains(m.0.as_str())).collect();
    Ok(Along { fingerprint, of: about(updates), moves, bad, late })
}

/// The dates by version, as `npm view` prints them.
pub(crate) fn times(said: &str) -> Option<BTreeMap<String, String>> {
    let v: serde_json::Value = serde_json::from_str(said).ok()?;
    let all = v.get("time").unwrap_or(&v).as_object()?;
    Some(all.iter().filter_map(|(k, d)| Some((k.clone(), d.as_str()?.to_string()))).collect())
}
