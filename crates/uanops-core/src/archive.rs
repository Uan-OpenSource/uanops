//! A finished project as one checked file, with its folder gone. Nothing is deleted before the project has left the list,
//! and it leaves the list only when every file was compared with what the archive holds.
use crate::add::overlap;
use crate::backup::{self, Look, Wish, find, hold, pack, root, seen};
use crate::events::{Area, How, note};
use crate::host::Host;
use crate::host::Cancel;
use crate::host::pack::{ASIDE, Made, Pack};
use crate::hosts::Hosts;
use crate::packages::now_ms;
use crate::online::{self, Answer, Online};
use crate::registry::{HostId, Project, Registry};
use crate::store::Store;
use crate::{pages, tidy};
use serde::{Deserialize, Serialize};

/// Written down before each step is taken, so that the next start knows what a crash can have left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Going {
    /// The archive is being made. The folder is untouched.
    Saving,
    /// The folder may have its other name.
    Aside,
    /// Compared. The project is taken out of the list, or was.
    Leaving,
    /// It is out of the list, and the folder may be deleted in part. There is no way back but the archive.
    Clearing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archived {
    /// When it began, which also tells it from others.
    pub at_ms: u64,
    /// Of the project. A later one can have the same.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub host: HostId,
    /// Where the project was.
    pub folder: String,
    /// The archive. While it is being made, the folder it goes into.
    pub file: String,
    #[serde(default)]
    pub bytes: u64,
    /// What the file says about when it was made.
    #[serde(default)]
    pub made_ms: u64,
    /// None when all is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going: Option<Going>,
    /// Whether its site is, and what is known about it since. None when nobody asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<Online>,
}
impl Archived {
    /// Where the folder is until it is deleted.
    pub fn aside(&self) -> String {
        aside_of(&self.folder)
    }
}

/// What is happening, for the person who waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Saving,
    Aside,
    Comparing,
    Leaving,
    Clearing,
}
impl Step {
    pub fn text(self) -> &'static str {
        match self {
            Self::Saving => "Making the archive and reading it back",
            Self::Aside => "Setting the folder aside",
            Self::Comparing => "Comparing every file with the archive",
            Self::Leaving => "Taking the project out of the list",
            Self::Clearing => "Deleting the folder",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub zip: bool,
    /// The person knows that what links outside of the project lead to is not saved.
    pub links: bool,
    /// Whether its site is online, as far as the person says.
    pub online: Option<Answer>,
}

#[derive(Clone, Debug)]
pub struct Done {
    pub what: Archived,
    /// Why the folder that was set aside is still there, if it is. The project is archived all the same.
    pub left: Option<String>,
}

/// How an archive in the list is doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Here,
    /// Not where it was made.
    Gone,
    /// It has another size.
    Changed,
    /// Its machine or disk does not answer.
    Unknown(String),
    /// Being archived right now, here or in another UanOps.
    Working,
    /// It was cut off, and the folder can get its name back.
    PutBack,
    /// It was cut off after the project was safely archived. Only deleting the folder is left.
    Finish,
}

/// Paths that are the same place get the same text, also when one machine reaches the disk of the other.
fn plain(host: &HostId, path: &str) -> String {
    let p = path.replace('\\', "/");
    if let Some(rest) = p.strip_prefix("/mnt/") && rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && matches!(rest.as_bytes().get(1), None | Some(b'/')) {
        return format!("{}:{}", &rest[..1], &rest[1..]).to_lowercase();
    }
    if p.as_bytes().get(1) == Some(&b':') {
        return p.to_lowercase();
    }
    let low = p.to_lowercase();
    if let Some(rest) = low.strip_prefix("//wsl.localhost/").or(low.strip_prefix("//wsl$/")) {
        return format!("wsl:{rest}");
    }
    match host {
        HostId::Wsl(distro) => format!("wsl:{distro}{p}").to_lowercase(),
        _ => p,
    }
}
fn touches(a: (&HostId, &str), b: (&HostId, &str)) -> bool {
    overlap(&HostId::Local, &plain(a.0, a.1), &plain(b.0, b.1)) || a.0 == b.0 && overlap(a.0, a.1, b.1)
}

/// Why it cannot be archived now, apart from what its files say.
fn refusals(host: &dyn Host, store: &dyn Store, r: &Registry, p: &Project) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    if host.port_open(p.port)? || host.services()?.iter().any(|s| s.id == p.id && s.alive) {
        out.push("It runs. Stop it first".into());
    }
    let archives = store.load_archives()?;
    // Also by way of a link, or in other letters on a disk that takes them for the same.
    let near: Vec<String> = r.projects.iter().filter(|o| o.host == p.host).map(|o| o.path.clone()).chain(archives.iter().filter(|a| a.host == p.host).map(|a| a.file.clone())).chain([p.path.clone()]).collect();
    let real: Vec<String> = pack(host, &Pack::Real { paths: near.clone() }, &Cancel::default())?;
    let really = |path: &str| near.iter().position(|n| n == path).map_or(path.to_string(), |n| real[n].clone());
    let here = really(&p.path);
    let shares = |at: &HostId, path: &str| touches((at, path), (&p.host, &p.path)) || *at == p.host && touches((at, &really(path)), (&p.host, &here));
    out.extend(r.projects.iter().filter(|o| o.id != p.id && shares(&o.host, &o.path)).map(|o| format!("{} is in the same folder. Remove it from the list first, or archive it by itself", o.name)));
    let aside = aside_of(&p.path);
    let mut unsettled = false;
    for a in &archives {
        // Whatever its name was: the folder it set aside would be taken for this one's.
        if a.going.is_some() && (a.id == p.id || touches((&a.host, &a.folder), (&p.host, &p.path)) || touches((&a.host, &a.aside()), (&p.host, &p.path))) {
            unsettled = true;
            out.push(format!("Archiving {} was cut off earlier. Settle that first, under Archived", if a.id == p.id { "it" } else { &a.name }));
        } else if shares(&a.host, &a.file) {
            out.push(format!("The archive of {} is in this folder. Move it elsewhere first", a.name));
        }
    }
    if !unsettled && host.is_dir(&aside)? {
        out.push(format!("There is a folder {aside}, from archiving earlier. Look what is in it, and move or delete it first"));
    }
    Ok(out)
}
fn aside_of(folder: &str) -> String {
    format!("{}{ASIDE}", folder.trim_end_matches(['/', '\\']))
}
/// Err when it is only a part of a repository, or its commits are elsewhere.
fn whole(host: &dyn Host, p: &Project) -> Result<(), String> {
    let (top, inside, _) = root(host, p, true)?;
    if inside.is_empty() { Ok(()) } else { Err(format!("it is part of the repository in {top}, which holds more than this project")) }
}
const WISH: Wish = Wish { env: true, whole: false, zip: false };

/// Changes nothing. `blocks` says why it cannot be archived, `outside` what needs the person's word.
pub fn look(hosts: &Hosts, store: &dyn Store, id: &str, to: Option<&str>, cancel: &Cancel) -> Result<Look, String> {
    let r = store.load_registry()?;
    let p = find(&r, id)?;
    let host = hosts.get(&p.host)?;
    let host = host.as_ref();
    whole(host, &p)?;
    // Vercel takes its time.
    let asks = store.load_settings()?.vercel;
    let (l, site) = std::thread::scope(|s| {
        let site = s.spawn(|| online::look(host, &p, asks));
        (seen(host, &p, &WISH, to, cancel), site.join().unwrap())
    });
    let mut l = l?;
    l.site = Some(site);
    pages::clear_if_left(host, store, &p)?;
    let mut why = refusals(host, store, &r, &p)?;
    if let Err(e) = hold(store, &r, &p.host, &p.path) {
        why.push(e);
    }
    l.blocks.splice(0..0, why);
    l.warnings.retain(|w| !l.blocks.contains(w));
    l.warnings.iter_mut().for_each(|w| *w = w.replace("The backup", "The archive").replace("the backup", "the archive").replace(". An external drive or a second copy elsewhere is safer", ""));
    Ok(l)
}

fn set(store: &dyn Store, at_ms: u64, f: &dyn Fn(&mut Archived)) -> Result<(), String> {
    store.change_archives(&mut |all| {
        f(all.iter_mut().find(|a| a.at_ms == at_ms).ok_or("it is not among the archives any more")?);
        Ok(())
    })
}
fn forget(store: &dyn Store, at_ms: u64) -> Result<(), String> {
    store.change_archives(&mut |all| { all.retain(|a| a.at_ms != at_ms); Ok(()) })
}
fn listed(r: &Registry, a: &Archived) -> bool {
    r.projects.iter().any(|p| p.id == a.id && p.host == a.host && p.path == a.folder)
}

/// Makes the archive in the folder `to`, then removes the project's own. On Err the folder is where it was, or the message
/// says otherwise.
pub fn run(hosts: &Hosts, store: &dyn Store, id: &str, ask: &Ask, to: &str, tell: &dyn Fn(Step), cancel: &Cancel) -> Result<Done, String> {
    let done = steps(hosts, store, id, ask, to, tell, cancel);
    if let Ok(d) = &done && matches!(d.what.online, Some(Online::Yes(_))) {
        // What is known already. Without an answer it is looked up again later, and the list says so.
        let _ = online::check(hosts, store, d.what.at_ms, &Cancel::default());
    }
    match &done {
        Ok(d) => note(store, Area::Projects, Some(id), if d.left.is_some() { How::Warn } else { How::Done }, &format!("Archived, {}", tidy::size(d.what.bytes / 1024)), &d.left.as_ref().map_or(d.what.file.clone(), |l| format!("{}\n{l}", d.what.file))),
        Err(e) if e == "cancelled" => {}
        Err(e) => note(store, Area::Projects, Some(id), How::Failed, "Could not be archived", e),
    }
    done
}
fn steps(hosts: &Hosts, store: &dyn Store, id: &str, ask: &Ask, to: &str, tell: &dyn Fn(Step), cancel: &Cancel) -> Result<Done, String> {
    let r = store.load_registry()?;
    let p = find(&r, id)?;
    let host = hosts.get(&p.host)?;
    let host = host.as_ref();
    whole(host, &p)?;
    // Held to the end: nothing starts, updates or archives it meanwhile.
    let _locks = hold(store, &r, &p.host, &p.path)?;
    pages::clear(host, &p)?;
    if let Some(why) = refusals(host, store, &r, &p)?.into_iter().next() {
        return Err(why);
    }
    let l = seen(host, &p, &WISH, None, cancel)?;
    if let Some(why) = l.blocks.first() {
        return Err(why.clone());
    }
    if !l.outside.is_empty() && !ask.links {
        return Err(format!("these links lead out of the project, and what they lead to would not be in the archive: {}", l.outside.join(", ")));
    }
    let asks = store.load_settings()?.vercel;
    online::agreed(&online::find(host, &p, asks).0, ask.online.as_ref())?;
    let to = backup::place(host, &p.host, to)?;

    let mut a = Archived { at_ms: now_ms(), id: p.id.clone(), name: p.name.clone(), host: p.host.clone(), folder: p.path.clone(), file: to.clone(), bytes: 0, made_ms: 0, going: Some(Going::Saving), online: None };
    store.change_archives(&mut |all| {
        while all.iter().any(|x| x.at_ms == a.at_ms) {
            a.at_ms += 1;
        }
        all.push(a.clone());
        Ok(())
    })?;
    tell(Step::Saving);
    let saved = match backup::save(host, store, &p, &Wish { zip: ask.zip, ..WISH }, &to, cancel) {
        Ok(s) => s,
        Err(e) => {
            let _ = forget(store, a.at_ms);
            return Err(e);
        }
    };
    (a.file, a.bytes, a.made_ms) = (saved.file.clone(), saved.made.bytes, saved.made_ms);

    let mut set_aside = false;
    let taken = (|| {
        // Again: saving can take long, and nothing may go live unseen. While the folder has its name, which Vercel's command needs.
        a.online = Some(online::remember(host, &p.path, &online::find(host, &p, asks).0, ask.online.as_ref())?);
        a.going = Some(Going::Aside);
        set(store, a.at_ms, &|x| *x = a.clone())?;
        tell(Step::Aside);
        pack::<()>(host, &Pack::Aside { folder: a.folder.clone() }, cancel)?;
        set_aside = true;
        tell(Step::Comparing);
        let other: Vec<String> = pack(host, &Pack::Differs { file: a.file.clone(), folder: a.aside(), leave: saved.left_out.clone(), all: true }, cancel)?;
        if !other.is_empty() {
            let more = if other.len() > 3 { format!(" and {} more", other.len() - 3) } else { String::new() };
            return Err(format!("files changed while it was archived: {}{more}. Stop what works on the project, then try again", other[..other.len().min(3)].join(", ")));
        }
        if cancel.is_set() {
            return Err("cancelled".into());
        }
        a.going = Some(Going::Leaving);
        set(store, a.at_ms, &|x| x.going = a.going)?;
        tell(Step::Leaving);
        store.change_registry(&mut |r| {
            let n = r.projects.iter().position(|x| x.id == p.id && x.host == p.host && x.path == p.path).ok_or("it was taken out of the list or changed meanwhile")?;
            r.projects.remove(n);
            Ok(())
        })
    })();
    if let Err(e) = taken {
        // When it could not be set aside at all there is nothing to undo.
        let undone = if !set_aside && host.is_dir(&a.folder) == Ok(true) { Ok(()) } else { back(host, &a) };
        return Err(match undone {
            Ok(()) => {
                let _ = forget(store, a.at_ms);
                if e == "cancelled" { e } else { format!("{e}. The project is as it was, and a backup of it is in {}", a.file) }
            }
            Err(why) => format!("{e}. The folder may be called {} now, and could not get its name back: {why}. Archived on Projects shows how to go on", a.aside()),
        });
    }

    // From here on it is archived, whatever happens to the folder.
    let left = clear(host, store, &mut a, tell).err().map(|e| format!("The folder could not be deleted completely, and is now called {}: {e}", a.aside()));
    Ok(Done { what: a, left })
}
fn clear(host: &dyn Host, store: &dyn Store, a: &mut Archived, tell: &dyn Fn(Step)) -> Result<(), String> {
    // Nothing is deleted before this is written: it says that the folder may not be whole any more.
    set(store, a.at_ms, &|x| x.going = Some(Going::Clearing))?;
    a.going = Some(Going::Clearing);
    tell(Step::Clearing);
    // Not to be stopped halfway, which would help nobody.
    pack::<()>(host, &Pack::Clear { folder: a.folder.clone() }, &Cancel::default())?;
    set(store, a.at_ms, &|x| x.going = None)?;
    a.going = None;
    Ok(())
}
/// Gives the folder its name back, if it has the other one.
fn back(host: &dyn Host, a: &Archived) -> Result<(), String> {
    pack(host, &Pack::Back { folder: a.folder.clone() }, &Cancel::default())
}

fn to_finish(r: &Registry, a: &Archived) -> bool {
    match a.going {
        Some(Going::Clearing) => true,
        Some(Going::Leaving) => !listed(r, a),
        _ => false,
    }
}
fn entry(store: &dyn Store, at_ms: u64) -> Result<Archived, String> {
    store.load_archives()?.into_iter().find(|a| a.at_ms == at_ms).ok_or("it is not among the archives any more".into())
}
const BUSY: &str = "UanOps is working on it right now";

/// After archiving was cut off: the folder gets its name back, and the project stays in the list.
pub fn put_back(hosts: &Hosts, store: &dyn Store, at_ms: u64) -> Result<(), String> {
    let _lock = store.lock_patches(&entry(store, at_ms)?.id)?.ok_or(BUSY)?;
    // Read again: whoever held the lock may have settled it.
    let a = entry(store, at_ms)?;
    if a.going.is_none() || to_finish(&store.load_registry()?, &a) {
        return Err("it is archived already, and the folder may not be whole any more. Restore it from the archive".into());
    }
    if a.going != Some(Going::Saving) {
        back(hosts.get(&a.host)?.as_ref(), &a)?;
    }
    forget(store, at_ms)?;
    note(store, Area::Projects, Some(&a.id), How::Done, &format!("Archiving {} was cut off; its folder is as it was", a.name), &a.folder);
    Ok(())
}
/// After archiving was cut off at its last step: deletes what is left of the folder, once the archive was read again.
pub fn finish(hosts: &Hosts, store: &dyn Store, at_ms: u64, cancel: &Cancel) -> Result<(), String> {
    let _lock = store.lock_patches(&entry(store, at_ms)?.id)?.ok_or(BUSY)?;
    let mut a = entry(store, at_ms)?;
    let r = store.load_registry()?;
    if !to_finish(&r, &a) {
        return Err(if a.going.is_none() { "it is done already" } else { "it was cut off before the project was safely archived. Put the folder back instead" }.into());
    }
    let host = hosts.get(&a.host)?;
    let host = host.as_ref();
    let aside = a.aside();
    // It may be someone else's by now.
    if let Some(p) = r.projects.iter().find(|p| touches((&p.host, &p.path), (&a.host, &aside))) {
        return Err(format!("{aside} is the folder of {}, which is in the list. Nothing was deleted", p.name));
    }
    if store.load_archives()?.iter().any(|o| o.at_ms != a.at_ms && o.going.is_some() && touches((&o.host, &o.aside()), (&a.host, &aside))) {
        return Err(format!("another project is being archived from {}, or was cut off. Settle that first", a.folder));
    }
    let unread = |e: String| if e == "cancelled" { e } else { format!("the archive could not be compared with what is left in {aside}, so that stays: {e}") };
    if host.is_dir(&aside)? {
        // Time has passed, and somebody may have worked in it.
        let left_out = backup::read(host, &a.file).map_err(unread)?.left_out;
        let other: Vec<String> = pack(host, &Pack::Differs { file: a.file.clone(), folder: aside.clone(), leave: left_out, all: false }, cancel).map_err(unread)?;
        if !other.is_empty() {
            let more = if other.len() > 3 { format!(" and {} more", other.len() - 3) } else { String::new() };
            return Err(format!("these files in {aside} are not in the archive, or changed since: {}{more}. Move what you need elsewhere and delete that folder yourself, then try again", other[..other.len().min(3)].join(", ")));
        }
    } else {
        pack::<Made>(host, &Pack::Check { file: a.file.clone() }, cancel).map_err(unread)?;
    }
    clear(host, store, &mut a, &|_| {})?;
    note(store, Area::Projects, Some(&a.id), How::Done, &format!("Finished archiving {}", a.name), &a.file);
    Ok(())
}

/// The newest first, each with how it is doing. Without `hosts` nobody is asked whether the files are still there.
pub fn all(hosts: Option<&Hosts>, store: &dyn Store) -> Result<Vec<(Archived, State)>, String> {
    let (r, mut all) = (store.load_registry()?, store.load_archives()?);
    all.sort_by_key(|a| std::cmp::Reverse(a.at_ms));
    all.into_iter().map(|a| {
        let state = if a.going.is_some() {
            if store.lock_patches(&a.id)?.is_none() { State::Working } else if to_finish(&r, &a) { State::Finish } else { State::PutBack }
        } else {
            let Some(hosts) = hosts else { return Ok((a, State::Unknown(String::new()))) };
            match hosts.get(&a.host).and_then(|h| pack::<Option<u64>>(h.as_ref(), &Pack::Length { file: a.file.clone() }, &Cancel::default())) {
                Ok(Some(n)) if n == a.bytes => State::Here,
                Ok(Some(_)) => State::Changed,
                Ok(None) => State::Gone,
                Err(e) => State::Unknown(e),
            }
        };
        Ok((a, state))
    }).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::backup::tests::Bench;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    fn shop(name: &str) -> (Bench, String) {
        let b = Bench::new(name);
        for (p, t) in [("shop/package.json", "{}"), ("shop/package-lock.json", "{}"), ("shop/.gitignore", "node_modules\n.env*\n"), ("shop/src/a.ts", "one")] { b.put(p, t); }
        b.git("shop", &["init", "-q", "-b", "main"]);
        b.git("shop", &["add", "."]);
        b.git("shop", &["commit", "-qm", "one"]);
        b.put("shop/.env.local", "KEY=secret");
        b.put("shop/node_modules/x/big.js", &"x".repeat(2 << 20));
        // One of its own: another test may just be listening on it.
        let id = b.add("Shop", "shop", crate::store::free_port());
        (b, id)
    }
    fn go(b: &Bench, id: &str, tell: &dyn Fn(Step)) -> Result<Done, String> {
        run(&b.hosts, &b.store, id, &Ask { online: Some(Answer::Offline), ..Default::default() }, &b.at("safe"), tell, &Cancel::default())
    }
    fn there(b: &Bench, p: &str) -> bool { b.dir.join(p).exists() }
    fn vercel_says(b: &Bench, url: &str) {
        b.put("vercel", &format!("#!/bin/sh\ncase \"$1\" in teams) echo '{{\"teams\":[{{\"id\":\"team_1\",\"slug\":\"me\"}}],\"pagination\":{{\"next\":null}}}}';; project) echo '{{\"projects\":[{{\"id\":\"prj_1\",\"name\":\"shop\",\"latestProductionUrl\":\"{url}\"}}],\"pagination\":{{\"next\":null}}}}';; *) exit 1;; esac\n"));
        std::process::Command::new("chmod").arg("+x").arg(b.at("vercel")).status().unwrap();
    }

    #[test]
    fn a_site_that_is_online_is_not_left_alone() {
        let (b, id) = shop("arch-online");
        b.put("shop/package-lock.json", r#"{"packages":{"":{"name":"shop"},"node_modules/gull":{"version":"1.0.0"},"node_modules/@me/db":{"version":"2.0.0"}}}"#);
        b.put("shop/.npmrc", "@me:registry=https://npm.example\n");
        b.put("shop/.vercel/project.json", r#"{"projectId":"prj_1","orgId":"team_1","projectName":"shop"}"#);
        vercel_says(&b, "https://shop.example");
        let look = || look(&b.hosts, &b.store, &id, None, &Cancel::default()).unwrap().site.unwrap();
        let go = |online: Option<Answer>, tell: &dyn Fn(Step)| run(&b.hosts, &b.store, &id, &Ask { online, ..Default::default() }, &b.at("safe"), tell, &Cancel::default());

        assert!(matches!(look().found, online::Found::Unknown { why } if why.contains("turned off")), "Vercel is not asked before that is wanted");
        assert!(go(None, &|_| {}).unwrap_err().contains("cannot tell"));
        assert!(!there(&b, "safe") && b.store.load_archives().unwrap().is_empty(), "nothing is begun without an answer");

        b.store.change_settings(&mut |s| { s.vercel = true; Ok(()) }).unwrap();
        let l = look();
        assert!(matches!(&l.found, online::Found::Online { url, page } if url == "https://shop.example" && page == "https://vercel.com/me/shop"), "{l:?}");
        assert!(l.packages == 1 && l.blind.unwrap().contains("@me/db"));
        assert!(go(Some(Answer::Offline), &|_| {}).unwrap_err().contains("https://shop.example"), "Vercel knows better");

        // It goes online while the archive is made.
        vercel_says(&b, "");
        assert_eq!(look().found, online::Found::Offline);
        let e = go(None, &|s| if s == Step::Saving { vercel_says(&b, "https://shop.example") }).unwrap_err();
        assert!(e.contains("https://shop.example") && e.contains("The project is as it was"), "{e}");
        assert!(there(&b, "shop/src/a.ts") && b.store.load_archives().unwrap().is_empty() && b.store.load_registry().unwrap().projects.len() == 1);

        // In a folder of its own: two files made in the same second would have the same name.
        let d = run(&b.hosts, &b.store, &id, &Ask { online: Some(Answer::Keep(String::new())), ..Default::default() }, &b.at("kept"), &|_| {}, &Cancel::default()).unwrap();
        let of = || b.store.load_archives().unwrap().remove(0).online;
        let Some(Online::Yes(w)) = of() else { panic!("{:?}", of()) };
        assert_eq!((w.url.as_str(), w.versions.keys().map(String::as_str).collect::<Vec<_>>()), ("https://shop.example", vec!["gull"]));
        assert!(!there(&b, "shop"));

        // Taken down, and then not after all: the list comes from the archive.
        online::answer(&b.hosts, &b.store, d.what.at_ms, &Answer::Offline).unwrap();
        assert!(matches!(of(), Some(Online::No { said: true, .. })));
        let _ = online::answer(&b.hosts, &b.store, d.what.at_ms, &Answer::Keep("shop.example".into()));
        let Some(Online::Yes(again)) = of() else { panic!() };
        assert_eq!((again.versions, again.blind, again.url), (w.versions, w.blind, w.url));
    }

    #[test]
    fn goes_away_and_comes_back() {
        let (b, id) = shop("arch-round");
        let port = b.store.load_registry().unwrap().projects[0].port;
        // What a link leads to is never followed, only the link goes.
        b.put("keep/precious.txt", "mine");
        std::os::unix::fs::symlink(b.at("keep"), b.dir.join("shop/node_modules/out")).unwrap();
        let locked = b.dir.join("shop/src");
        let l = look(&b.hosts, &b.store, &id, None, &Cancel::default()).unwrap();
        assert!(l.blocks.is_empty() && l.outside.is_empty(), "{l:?}");
        // Without the right to change a folder, nothing in it can be deleted at first.
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
        let d = go(&b, &id, &|_| {}).unwrap();
        assert!(d.left.is_none() && d.what.going.is_none(), "{d:?}");
        assert!(!there(&b, "shop") && !there(&b, "shop.uanops-archiving") && there(&b, "keep/precious.txt"));
        assert!(b.store.load_registry().unwrap().get(&id).is_none());
        assert_eq!(all(Some(&b.hosts), &b.store).unwrap()[0].1, State::Here);

        let u = backup::unpack(&b.hosts, &b.store, &HostId::Local, &d.what.file, &b.at("shop"), &Cancel::default()).unwrap();
        assert_eq!(backup::list(&b.store, &u).unwrap(), (id, port));
        assert_eq!(std::fs::read_to_string(b.dir.join("shop/.env.local")).unwrap(), "KEY=secret");
        assert_eq!(b.git("shop", &["status", "--porcelain"]), "");
        assert!(all(Some(&b.hosts), &b.store).unwrap().is_empty() && std::path::Path::new(&d.what.file).exists());
    }

    #[test]
    fn cut_off_after_every_step() {
        for (n, step) in [Step::Saving, Step::Aside, Step::Comparing, Step::Leaving, Step::Clearing].into_iter().enumerate() {
            let (b, id) = shop(&format!("arch-cut-{n}"));
            // As in a crash: nothing after this runs, and nothing is tidied up.
            assert!(catch_unwind(AssertUnwindSafe(|| go(&b, &id, &|s| assert!(s != step)))).is_err());
            let (a, state) = all(Some(&b.hosts), &b.store).unwrap().remove(0);
            assert!(there(&b, "shop") || there(&b, "shop.uanops-archiving"), "{step:?}");
            if step == Step::Clearing {
                assert_eq!(state, State::Finish);
                assert!(put_back(&b.hosts, &b.store, a.at_ms).is_err());
                // Not without the archive, as the folder may be all there is.
                let hidden = format!("{}.away", a.file);
                std::fs::rename(&a.file, &hidden).unwrap();
                assert!(finish(&b.hosts, &b.store, a.at_ms, &Cancel::default()).is_err() && there(&b, "shop.uanops-archiving/src/a.ts"));
                std::fs::rename(&hidden, &a.file).unwrap();
                finish(&b.hosts, &b.store, a.at_ms, &Cancel::default()).unwrap();
                assert!(!there(&b, "shop.uanops-archiving"));
                assert_eq!(all(Some(&b.hosts), &b.store).unwrap()[0].1, State::Here);
            } else {
                assert_eq!(state, State::PutBack, "{step:?}");
                assert!(finish(&b.hosts, &b.store, a.at_ms, &Cancel::default()).is_err());
                // Not a second time before the first is settled.
                if there(&b, "shop") { assert!(go(&b, &id, &|_| {}).unwrap_err().contains("cut off")); }
                put_back(&b.hosts, &b.store, a.at_ms).unwrap();
                assert!(there(&b, "shop/src/a.ts") && there(&b, "shop/node_modules/x/big.js") && !there(&b, "shop.uanops-archiving"));
                assert!(b.store.load_registry().unwrap().get(&id).is_some() && all(Some(&b.hosts), &b.store).unwrap().is_empty());
            }
        }
        // Out of the list, but not yet written down that the folder may go.
        let (b, id) = shop("arch-cut-between");
        assert!(catch_unwind(AssertUnwindSafe(|| go(&b, &id, &|s| assert!(s != Step::Leaving)))).is_err());
        crate::add::remove(&b.store, &id).unwrap();
        let (a, state) = all(Some(&b.hosts), &b.store).unwrap().remove(0);
        assert_eq!(state, State::Finish);
        finish(&b.hosts, &b.store, a.at_ms, &Cancel::default()).unwrap();
        assert!(!there(&b, "shop.uanops-archiving"));
    }

    #[test]
    fn a_change_or_a_failure_brings_the_folder_back() {
        type Spoil = fn(&Bench);
        let ways: [(Step, Spoil); 5] = [
            // The same length, so only its checksum tells.
            (Step::Comparing, |b| b.put("shop.uanops-archiving/src/a.ts", "two")),
            (Step::Comparing, |b| b.put("shop.uanops-archiving/new.ts", "new")),
            (Step::Comparing, |b| std::fs::remove_file(b.dir.join("shop.uanops-archiving/src/a.ts")).unwrap()),
            (Step::Comparing, |b| { let f = std::fs::read_dir(b.dir.join("safe")).unwrap().next().unwrap().unwrap().path(); std::fs::write(f, "broken").unwrap() }),
            // As with a full disk: the list cannot be saved.
            (Step::Leaving, |b| { let f = b.dir.join("data/registry.json"); std::fs::rename(&f, f.with_extension("kept")).unwrap(); std::fs::create_dir(f).unwrap() }),
        ];
        for (n, (at, spoil)) in ways.into_iter().enumerate() {
            let (b, id) = shop(&format!("arch-spoil-{n}"));
            let e = go(&b, &id, &|s| if s == at { spoil(&b) }).unwrap_err();
            assert!(e.contains("as it was"), "{n}: {e}");
            assert!(there(&b, "shop/package.json") && !there(&b, "shop.uanops-archiving"), "{n}");
            assert!(b.store.load_archives().unwrap().is_empty());
        }
        let (b, id) = shop("arch-cancel");
        let c = Cancel::default();
        let e = run(&b.hosts, &b.store, &id, &Ask { online: Some(Answer::Offline), ..Default::default() }, &b.at("safe"), &|s| if s == Step::Comparing { c.cancel() }, &c).unwrap_err();
        assert!(e == "cancelled" && there(&b, "shop/src/a.ts"), "{e}");
    }

    #[test]
    fn what_was_cut_off_never_costs_another_folder() {
        let cut = |name: &str, step: Step| {
            let (b, id) = shop(name);
            assert!(catch_unwind(AssertUnwindSafe(|| go(&b, &id, &|s| assert!(s != step)))).is_err());
            let a = b.store.load_archives().unwrap().remove(0);
            (b, id, a)
        };
        let end = |b: &Bench, a: &Archived| finish(&b.hosts, &b.store, a.at_ms, &Cancel::default());

        // Somebody worked in what was left, and it goes only once that is out of it.
        let (b, _, a) = cut("arch-late", Step::Clearing);
        b.put("shop.uanops-archiving/late.ts", "late");
        std::fs::remove_file(b.dir.join("shop.uanops-archiving/package.json")).unwrap();
        assert!(end(&b, &a).unwrap_err().contains("late.ts") && there(&b, "shop.uanops-archiving/late.ts"));
        std::fs::remove_file(b.dir.join("shop.uanops-archiving/late.ts")).unwrap();
        b.put("shop.uanops-archiving/src/a.ts", "two");
        assert!(end(&b, &a).unwrap_err().contains("src/a.ts"));

        // The folder is used again, under another name. Archiving that would give it the same second name.
        std::fs::rename(b.dir.join("shop.uanops-archiving"), b.dir.join("shop")).unwrap();
        let other = b.add("Other", "shop", 4393);
        assert!(go(&b, &other, &|_| {}).unwrap_err().contains("Archiving Shop was cut off") && there(&b, "shop/src/a.ts"));
        // What was left is gone by hand, so the entry can be settled, and the folder with the old name stays.
        end(&b, &a).unwrap();
        assert!(there(&b, "shop/src/a.ts"));
        go(&b, &other, &|_| {}).unwrap();

        // In the list under its second name.
        let (b, _, a) = cut("arch-listed", Step::Clearing);
        b.add("Kept", "shop.uanops-archiving", 4394);
        assert!(end(&b, &a).unwrap_err().contains("folder of Kept") && there(&b, "shop.uanops-archiving/src/a.ts"));

        // A disk that is not connected is not taken for a folder that is in its place or gone.
        for step in [Step::Comparing, Step::Clearing] {
            let (b, id) = shop(&format!("arch-disk-{}", step == Step::Clearing));
            std::fs::create_dir(b.dir.join("disk")).unwrap();
            std::fs::rename(b.dir.join("shop"), b.dir.join("disk/shop")).unwrap();
            b.store.change_registry(&mut |r| { r.projects[0].path = b.at("disk/shop"); Ok(()) }).unwrap();
            assert!(catch_unwind(AssertUnwindSafe(|| go(&b, &id, &|s| assert!(s != step)))).is_err());
            let a = b.store.load_archives().unwrap().remove(0);
            std::fs::rename(b.dir.join("disk"), b.dir.join("away")).unwrap();
            assert!(put_back(&b.hosts, &b.store, a.at_ms).is_err() && end(&b, &a).is_err());
            assert!(b.store.load_archives().unwrap()[0].going.is_some());
            std::fs::rename(b.dir.join("away"), b.dir.join("disk")).unwrap();
            if step == Step::Clearing { end(&b, &a).unwrap() } else { put_back(&b.hosts, &b.store, a.at_ms).unwrap() }
            assert_eq!(there(&b, "disk/shop/src/a.ts"), step != Step::Clearing);
        }

        // An editor made the folder again meanwhile.
        let (b, _, a) = cut("arch-again", Step::Comparing);
        b.put("shop/src/a.ts", "saved again");
        assert!(put_back(&b.hosts, &b.store, a.at_ms).unwrap_err().contains("both"));
        std::fs::remove_dir_all(b.dir.join("shop")).unwrap();
        put_back(&b.hosts, &b.store, a.at_ms).unwrap();
        assert_eq!(std::fs::read_to_string(b.dir.join("shop/src/a.ts")).unwrap(), "one");
    }

    #[test]
    fn refuses_what_would_lose_something() {
        let (b, id) = shop("arch-refuse");
        let no = |text: &str| {
            let e = go(&b, &id, &|_| {}).unwrap_err();
            assert!(e.contains(text), "{e}");
            assert!(there(&b, "shop/src/a.ts") && b.store.load_archives().unwrap().iter().all(|a| a.id != id), "{text}");
        };
        let run_to = |to: &str| run(&b.hosts, &b.store, &id, &Ask { online: Some(Answer::Offline), ..Default::default() }, &b.at(to), &|_| {}, &Cancel::default());
        assert!(run_to("shop/node_modules").unwrap_err().contains("inside the project") && there(&b, "shop/src/a.ts"));

        b.put("shop/part/package.json", "{}");
        let part = b.add("Part", "shop/part", 4392);
        no("Part is in the same folder");
        assert!(run(&b.hosts, &b.store, &part, &Ask::default(), &b.at("safe"), &|_| {}, &Cancel::default()).is_err());
        crate::add::remove(&b.store, &part).unwrap();

        let port = std::net::TcpListener::bind(("127.0.0.1", b.store.load_registry().unwrap().projects[0].port)).unwrap();
        no("Stop it first");
        crate::store::let_go(port);

        b.store.change_archives(&mut |all| { all.push(Archived { at_ms: 1, id: "old".into(), name: "Old".into(), host: HostId::Local, folder: b.at("old"), file: b.at("shop/old.zip"), bytes: 1, made_ms: 1, going: None, online: None }); Ok(()) }).unwrap();
        no("The archive of Old is in this folder");
        forget(&b.store, 1).unwrap();

        b.put("shop.uanops-archiving/old.txt", "old");
        no("There is a folder");
        assert!(there(&b, "shop.uanops-archiving/old.txt"));
        std::fs::remove_dir_all(b.dir.join("shop.uanops-archiving")).unwrap();

        // Listed by way of a link.
        b.put("shop/part/package.json", "{}");
        std::os::unix::fs::symlink(b.at("shop/part"), b.dir.join("way")).unwrap();
        let way = b.add("Way", "way", 4395);
        no("Way is in the same folder");
        crate::add::remove(&b.store, &way).unwrap();

        b.git("shop", &["worktree", "add", "-q", "../side"]);
        no("Other working folders");
        b.git("shop", &["worktree", "remove", "--force", "../side"]);

        std::os::unix::fs::symlink("../keep", b.dir.join("shop/away")).unwrap();
        no("lead out of the project");
        run(&b.hosts, &b.store, &id, &Ask { links: true, online: Some(Answer::Offline), zip: true }, &b.at("safe"), &|_| {}, &Cancel::default()).unwrap();
        assert!(!there(&b, "shop"));
    }

    #[test]
    fn knows_a_folder_by_all_its_names() {
        let (w, l) = (HostId::Wsl("Ubuntu".into()), HostId::Local);
        assert!(touches((&w, "/mnt/c/Work/shop"), (&l, r"C:\work\shop\web")));
        assert!(touches((&w, "/home/me/shop"), (&l, r"\\wsl.localhost\Ubuntu\home\me\shop")));
        assert!(!touches((&w, "/home/me/shop"), (&l, "/home/me/shop")));
        assert!(!touches((&w, "/home/me/shop"), (&w, "/home/me/shop-2")));
    }
}
