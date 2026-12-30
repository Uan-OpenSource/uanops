//! Copies of the list of projects and the settings, which UanOps makes by itself: they cannot be made again from anything else.
//!
//! They are beside the data folder and not in it, so that whoever removes one still has the other. What may be a secret is left out.
use crate::archive::Archived;
use crate::events::{Area, How, note};
use crate::registry::{Project, Registry};
use crate::settings::Settings;
use crate::store::{JsonStore, Store, write_atomic};
use crate::when;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;
const KEEP: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    Day,
    Person,
    /// What was there before another copy was restored.
    Restore,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Copy {
    schema: u32,
    pub made_ms: u64,
    pub by: By,
    pub version: String,
    pub registry: Registry,
    pub settings: Settings,
    #[serde(default)]
    pub archives: Vec<Archived>,
    /// The names of environment values that were left out, by project.
    #[serde(default)]
    pub without: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    pub without_webhook: bool,
}
impl Copy {
    /// Of what is saved now.
    fn of(store: &dyn Store, by: By, made_ms: u64) -> Result<Self, String> {
        let mut c = Self { schema: SCHEMA, made_ms, by, version: crate::VERSION.into(), registry: store.load_registry()?, settings: store.load_settings()?, archives: store.load_archives()?, ..Self::default() };
        for p in &mut c.registry.projects {
            let names: BTreeSet<String> = std::mem::take(&mut p.env).into_keys().collect();
            if !names.is_empty() {
                c.without.insert(p.id.clone(), names);
            }
        }
        c.without_webhook = !std::mem::take(&mut c.settings.webhook.url).is_empty();
        // An address with a name and password in it.
        if c.settings.rules.osv.contains(['@', '?']) {
            c.settings.rules.osv.clear();
        }
        Ok(c)
    }
    fn same(&self, o: &Self) -> bool {
        let of = |c: &Self| serde_json::to_value(Self { made_ms: 0, by: By::Day, version: String::new(), ..c.clone() }).unwrap();
        of(self) == of(o)
    }
    fn has_all_of(&self, o: &Self) -> bool {
        o.registry.projects.iter().all(|p| self.registry.get(&p.id).is_some())
    }
}

/// One in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub file: String,
    pub made_ms: u64,
    pub by: By,
    pub projects: usize,
}

/// Where they are, for the data in `dir`.
pub fn folder(dir: &Path) -> Result<PathBuf, String> {
    let name = dir.file_name().ok_or("the data folder has no name")?.to_string_lossy();
    Ok(dir.with_file_name(format!("{name}-backups")))
}

fn all(dir: &Path) -> Vec<(String, Copy)> {
    let Ok(files) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, Copy)> = files.flatten().filter_map(|f| {
        let name = f.file_name().into_string().ok()?;
        // Others may keep something here too.
        (name.starts_with("uanops-") && name.ends_with(".json")).then(|| read(dir, &name).ok().map(|c| (name, c)))?
    }).collect();
    out.sort_by_key(|(_, c)| std::cmp::Reverse(c.made_ms));
    out
}
fn read(dir: &Path, name: &str) -> Result<Copy, String> {
    // Names come from outside too, and must not lead out of the folder.
    if name.contains(['/', '\\', ':']) || !name.starts_with("uanops-") {
        return Err(format!("there is no copy `{name}`"));
    }
    let bad = |e: String| format!("{}: {e}", dir.join(name).display());
    let c: Copy = serde_json::from_str(&std::fs::read_to_string(dir.join(name)).map_err(|e| bad(e.to_string()))?).map_err(|e| bad(e.to_string()))?;
    if c.schema == SCHEMA { Ok(c) } else { Err(bad("written by a different UanOps".into())) }
}

/// Newest first. One that cannot be read is not in it.
pub fn list(store: &JsonStore) -> Result<Vec<Kept>, String> {
    Ok(all(&folder(store.dir())?).into_iter().map(|(file, c)| Kept { file, made_ms: c.made_ms, by: c.by, projects: c.registry.projects.len() }).collect())
}

fn save(dir: &Path, c: &Copy) -> Result<(), String> {
    let (y, m, d) = when::civil(when::day(c.made_ms, 0));
    let path = dir.join(format!("uanops-{y}-{m:02}-{d:02}-{}.json", c.made_ms % 86_400_000));
    std::fs::create_dir_all(dir).and_then(|()| write_atomic(&path, &serde_json::to_vec_pretty(c).unwrap())).map_err(|e| format!("{}: {e}", path.display()))
}
/// Drops the oldest, but never the one with the most projects: that is the one to go back to when a list shrank unnoticed.
fn prune(dir: &Path) {
    let all = all(dir);
    let most = all.iter().map(|(_, c)| c.registry.projects.len()).max();
    let full = all.iter().position(|(_, c)| Some(c.registry.projects.len()) == most);
    for (_, (name, _)) in all.iter().enumerate().skip(KEEP).filter(|(i, _)| Some(*i) != full) {
        let _ = std::fs::remove_file(dir.join(name));
    }
}
/// Puts it with the others, and into the person's own folder for backups when there is one: that may be on another disk.
fn keep(dir: &Path, c: &Copy) -> Result<(), String> {
    save(dir, c)?;
    prune(dir);
    let own = c.settings.backups.trim();
    if own.is_empty() {
        return Ok(());
    }
    let own = match (own.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(own),
    };
    // Not made: a disk that is not there would leave a folder of its name behind.
    if !own.is_dir() {
        return Err(format!("the copy is made, but not in your folder for backups as well: {} is not there", own.display()));
    }
    let own = own.join("UanOps");
    save(&own, c).map_err(|e| format!("the copy is made, but not in your folder for backups as well: {e}"))?;
    prune(&own);
    Ok(())
}

/// Makes the copy of the day when something changed. Says whether it did.
pub fn daily(store: &JsonStore, now_ms: u64, offset_ms: i64) -> Result<bool, String> {
    let now = Copy::of(store, By::Day, now_ms)?;
    // An empty list is what a copy is for, not what it should hold.
    if now.registry.projects.is_empty() {
        return Ok(false);
    }
    let dir = folder(store.dir())?;
    let all = all(&dir);
    let last = all.first();
    if last.is_some_and(|(_, c)| c.same(&now)) {
        return Ok(false);
    }
    let today = last.filter(|(_, c)| when::day(c.made_ms, offset_ms) == when::day(now_ms, offset_ms));
    // Today's goes along with what is added. When a project is gone from the list, it stays as it is.
    if today.is_some_and(|(_, c)| !now.has_all_of(c)) {
        return Ok(false);
    }
    let kept = keep(&dir, &now);
    if let Some((name, _)) = today.filter(|(_, c)| c.by == By::Day) {
        let _ = std::fs::remove_file(dir.join(name));
    }
    kept.map(|()| true)
}
/// Makes one because someone asked. False when the newest one is the same already.
pub fn make(store: &JsonStore, now_ms: u64) -> Result<bool, String> {
    let now = Copy::of(store, By::Person, now_ms)?;
    if now.registry.projects.is_empty() {
        return Err("there are no projects in the list yet".into());
    }
    let dir = folder(store.dir())?;
    if all(&dir).first().is_some_and(|(_, c)| c.same(&now)) {
        return Ok(false);
    }
    keep(&dir, &now).map(|()| true)
}

/// What restoring a copy does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Changes {
    /// Projects that come back to the list.
    pub back: Vec<String>,
    /// Those whose own settings become as they were.
    pub changed: Vec<String>,
    /// Those the copy does not have. They stay.
    pub stay: Vec<String>,
    /// Whether the settings of UanOps change.
    pub settings: bool,
    pub archives: usize,
    /// What the copy does not hold, and has to be entered again.
    pub enter: Vec<String>,
}
impl Changes {
    pub fn is_none(&self) -> bool {
        self.back.is_empty() && self.changed.is_empty() && !self.settings && self.archives == 0
    }
}

/// The list as it is after that.
fn merged(now: &Registry, copy: &Copy, ch: &mut Changes) -> Registry {
    let mut out = now.clone();
    for c in &copy.registry.categories {
        if !out.categories.contains(c) {
            out.categories.push(c.clone());
        }
    }
    for c in &copy.registry.projects {
        let lacks = copy.without.get(&c.id).into_iter().flatten();
        let Some(p) = out.projects.iter_mut().find(|p| p.id == c.id || (p.host == c.host && p.path == c.path)) else {
            ch.back.push(c.name.clone());
            let lacks: Vec<&str> = lacks.map(String::as_str).collect();
            if !lacks.is_empty() {
                ch.enter.push(format!("{}: {}", c.name, lacks.join(", ")));
            }
            out.push(c.clone());
            continue;
        };
        // Another project under that name, or the same folder added anew: what is here now is right.
        if p.id != c.id || p.host != c.host || p.path != c.path {
            continue;
        }
        // Its values are not in the copy, and going back must not turn a check for malware off.
        let new = Project { env: p.env.clone(), gates: p.gates.union(&c.gates).cloned().collect(), ..c.clone() };
        if new != *p {
            ch.changed.push(p.name.clone());
            *p = new;
        }
    }
    ch.stay = out.projects.iter().filter(|p| !copy.registry.projects.iter().any(|c| c.id == p.id || (p.host == c.host && p.path == c.path))).map(|p| p.name.clone()).collect();
    out
}
fn settled(now: &Settings, copy: &Copy, ch: &mut Changes) -> Settings {
    let mut new = copy.settings.clone();
    // The system has to be told about this one, which only its own switch does.
    new.background = now.background;
    new.webhook.url = now.webhook.url.clone();
    if new.rules.osv.is_empty() {
        new.rules.osv = now.rules.osv.clone();
    }
    if copy.without_webhook && now.webhook.url.is_empty() {
        ch.enter.push("the address of the webhook".into());
    }
    ch.settings = new != *now;
    new
}
fn missing<'a>(now: &[Archived], copy: &'a Copy) -> Vec<&'a Archived> {
    copy.archives.iter().filter(|a| !now.iter().any(|n| n.at_ms == a.at_ms && n.id == a.id)).collect()
}

/// What restoring it would do. Changes nothing.
pub fn compare(store: &JsonStore, file: &str) -> Result<Changes, String> {
    let copy = read(&folder(store.dir())?, file)?;
    let mut ch = Changes::default();
    merged(&store.load_registry()?, &copy, &mut ch);
    settled(&store.load_settings()?, &copy, &mut ch);
    ch.archives = missing(&store.load_archives()?, &copy).len();
    Ok(ch)
}
/// Takes a copy back. No project leaves the list, and what is there now is kept as a copy first.
pub fn restore(store: &JsonStore, file: &str, now_ms: u64) -> Result<Changes, String> {
    let dir = folder(store.dir())?;
    let copy = read(&dir, file)?;
    let now = Copy::of(store, By::Restore, now_ms)?;
    if !now.registry.projects.is_empty() && !all(&dir).iter().any(|(_, c)| c.same(&now)) {
        // Not pruned here: that could take the very one that is asked for.
        save(&dir, &now)?;
    }
    let mut ch = Changes::default();
    store.change_registry(&mut |r| {
        ch = Changes::default();
        *r = merged(r, &copy, &mut ch);
        Ok(())
    })?;
    store.change_settings(&mut |s| {
        *s = settled(s, &copy, &mut ch);
        Ok(())
    })?;
    store.change_archives(&mut |all| {
        let more: Vec<Archived> = missing(all, &copy).into_iter().cloned().collect();
        ch.archives = more.len();
        all.extend(more);
        Ok(())
    })?;
    prune(&dir);
    note(store, Area::Projects, None, How::Done, "Restored the list and settings from a copy", &format!("{} back, {} changed", ch.back.len(), ch.changed.len()));
    Ok(ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    const DAY: u64 = 86_400_000;
    fn project(id: &str) -> Project {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id.to_uppercase(), "path": format!("/p/{id}"), "port": 3000, "category": "Shops" })).unwrap()
    }
    fn put(s: &JsonStore, ids: &[&str]) {
        s.change_registry(&mut |r| { r.projects.clear(); ids.iter().for_each(|i| r.push(project(i))); Ok(()) }).unwrap();
    }
    fn names(s: &JsonStore) -> Vec<String> {
        s.load_registry().unwrap().projects.into_iter().map(|p| p.id).collect()
    }
    fn counts(s: &JsonStore) -> Vec<usize> {
        list(s).unwrap().iter().map(|k| k.projects).collect()
    }

    #[test]
    fn one_a_day_when_something_changed_and_never_an_empty_one() {
        let t = TempDir::new();
        let s = JsonStore::new(t.0.join("data"));
        assert_eq!(daily(&s, DAY, 0), Ok(false));
        assert!(make(&s, DAY).is_err());
        put(&s, &["reef"]);
        assert_eq!((daily(&s, DAY, 0), daily(&s, DAY + 1, 0)), (Ok(true), Ok(false)));
        // What is added goes into today's.
        put(&s, &["reef", "cove"]);
        assert_eq!((daily(&s, DAY + 2, 0), counts(&s)), (Ok(true), vec![2]));
        // What is gone does not, and not before the next day into a new one.
        put(&s, &["cove"]);
        assert_eq!((daily(&s, DAY + 3, 0), counts(&s)), (Ok(false), vec![2]));
        assert_eq!((daily(&s, 2 * DAY, 0), counts(&s)), (Ok(true), vec![1, 2]));
        put(&s, &[]);
        assert_eq!((daily(&s, 3 * DAY, 0), counts(&s)), (Ok(false), vec![1, 2]));
        assert!(t.0.join("data-backups").is_dir());
    }

    #[test]
    fn the_fullest_one_outlives_the_others() {
        let t = TempDir::new();
        let s = JsonStore::new(t.0.join("data"));
        put(&s, &["a", "b", "c"]);
        daily(&s, DAY, 0).unwrap();
        for n in 2..20 {
            put(&s, &[&format!("p{n}")]);
            assert_eq!(daily(&s, n * DAY, 0), Ok(true));
        }
        let all = counts(&s);
        assert_eq!((all.len(), all[0], all[KEEP]), (KEEP + 1, 1, 3));
    }

    #[test]
    fn secrets_are_left_out_and_it_says_which() {
        let t = TempDir::new();
        let s = JsonStore::new(t.0.join("data"));
        put(&s, &["reef"]);
        s.change_registry(&mut |r| { r.projects[0].env.insert("API_KEY".into(), "hush-1".into()); Ok(()) }).unwrap();
        s.change_settings(&mut |x| { x.webhook.url = "https://example.com/hush-2".into(); x.rules.osv = "https://me:hush-3@example.com".into(); x.vercel = true; Ok(()) }).unwrap();
        assert_eq!(make(&s, DAY), Ok(true));
        let file = list(&s).unwrap()[0].file.clone();
        assert!(!std::fs::read_to_string(t.0.join("data-backups").join(&file)).unwrap().contains("hush"));
        // Here they are still, so they stay.
        assert_eq!(compare(&s, &file), Ok(Changes::default()));
        std::fs::remove_dir_all(t.0.join("data")).unwrap();
        let ch = restore(&s, &file, 2 * DAY).unwrap();
        assert_eq!((ch.back, ch.settings, ch.enter), (vec!["REEF".to_string()], true, vec!["REEF: API_KEY".to_string(), "the address of the webhook".into()]));
        assert!(s.load_settings().unwrap().vercel && s.load_registry().unwrap().projects[0].env.is_empty());
    }

    #[test]
    fn restoring_takes_nothing_away() {
        let t = TempDir::new();
        let s = JsonStore::new(t.0.join("data"));
        put(&s, &["reef", "cove"]);
        make(&s, DAY).unwrap();
        let file = list(&s).unwrap()[0].file.clone();
        put(&s, &["cove", "dune"]);
        s.change_registry(&mut |r| {
            let c = &mut r.projects[0];
            (c.port, c.gates) = (4000, ["safe-chain".to_string()].into());
            c.env.insert("KEY".into(), "mine".into());
            Ok(())
        }).unwrap();
        s.change_settings(&mut |x| { (x.background, x.light) = (true, true); Ok(()) }).unwrap();
        let ch = compare(&s, &file).unwrap();
        assert_eq!((&ch.back, &ch.changed, &ch.stay, ch.settings), (&vec!["REEF".to_string()], &vec!["COVE".to_string()], &vec!["DUNE".to_string()], true));
        assert_eq!(names(&s), ["cove", "dune"]);
        assert_eq!(restore(&s, &file, 2 * DAY), Ok(ch));
        assert_eq!(names(&s), ["cove", "dune", "reef"]);
        let c = s.load_registry().unwrap().projects[0].clone();
        assert_eq!((c.port, c.gates.len(), c.env["KEY"].as_str()), (3000, 1, "mine"));
        let x = s.load_settings().unwrap();
        assert!(x.background && !x.light);
        // What was there before can be had back too.
        let all = list(&s).unwrap();
        assert_eq!((all.len(), all[0].by), (2, By::Restore));
        assert!(restore(&s, "../data/registry.json", 3 * DAY).is_err() && restore(&s, "uanops-x.json", 3 * DAY).is_err());
    }

    #[test]
    fn the_folder_for_backups_gets_one_too() {
        let t = TempDir::new();
        let s = JsonStore::new(t.0.join("data"));
        put(&s, &["reef"]);
        let own = t.0.join("disk");
        s.change_settings(&mut |x| { x.backups = own.display().to_string(); Ok(()) }).unwrap();
        // The disk is not there: the usual copy is made all the same.
        assert!(make(&s, DAY).unwrap_err().contains("is not there") && !own.exists());
        assert_eq!(counts(&s), [1]);
        std::fs::create_dir(&own).unwrap();
        put(&s, &["reef", "cove"]);
        make(&s, DAY + 1).unwrap();
        assert_eq!((std::fs::read_dir(own.join("UanOps")).unwrap().count(), counts(&s)), (1, vec![2, 1]));
    }
}
