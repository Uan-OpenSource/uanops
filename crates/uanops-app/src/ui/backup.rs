//! Backing a project up from its Overview, and bringing one back on Add project.
use super::add::{choice, field};
use super::patch::checkbox;
use super::project::sure;
use super::live::count;
use super::*;
use crate::live::{discard_restored, keep_restored, look_at_backup, make_backup, open_backup, read_backup, reinstall, restore_backup};
use rune::{FileDialogOptions, TextEdit, Tx};
use uanops_core::backup::{About, Look, Unlisted};
use uanops_core::host::Cancel;
use uanops_core::registry::HostId;
use uanops_core::tidy::size;

#[derive(Default)]
pub struct Backups {
    /// The project that is being backed up.
    pub form: Option<Form>,
    pub restore: Option<Restore>,
    pub back: Option<Back>,
}

/// A project that was just brought back.
pub struct Back {
    pub id: String,
    /// Links that were left out.
    pub links: Vec<String>,
    /// Its packages are not installed.
    pub bare: bool,
}

pub struct Form {
    /// The project's id.
    pub id: String,
    pub to: TextEdit,
    pub env: bool,
    pub zip: bool,
    pub free: bool,
    pub whole: bool,
    pub look: Option<Look>,
    /// Counts the looks, so that an old answer is not taken for the last one.
    pub asked: u64,
    pub stage: Stage,
    pub problem: Option<String>,
}
pub enum Stage {
    Looking,
    Ready,
    Working(Cancel),
    /// The file, its size, and what freeing space did if that was asked for.
    Done { file: String, bytes: u64, freed: Option<Result<u64, String>> },
}

#[derive(Default)]
pub struct Restore {
    pub file: TextEdit,
    pub to: TextEdit,
    /// Set once the file has been read.
    pub about: Option<About>,
    pub busy: Option<(&'static str, Cancel)>,
    /// It is there, and starts programs that the person has to agree to first.
    pub asks: Option<Unlisted>,
    pub trust: bool,
    pub problem: Option<String>,
}

fn form(s: &mut State) -> Option<&mut Form> {
    s.backup.form.as_mut()
}
/// The fields want something to edit also in the moment in which the form goes away.
fn to(s: &mut State) -> &mut TextEdit {
    match &mut s.backup.form {
        Some(f) => &mut f.to,
        None => &mut s.backup.restore.get_or_insert_default().to,
    }
}

/// Where Windows' or the system's own window begins.
fn begin(host: &HostId) -> Option<std::path::PathBuf> {
    match host {
        HostId::Local => None,
        HostId::Wsl(d) => Some(format!(r"\\wsl.localhost\{d}\home").into()),
    }
}
/// Lets the person choose a folder, and gives its path or why the window did not open.
pub(super) fn pick_folder(tx: &mut Tx, title: &str, directory: Option<std::path::PathBuf>, then: fn(&mut State, Result<String, String>)) {
    tx.open_folder(FileDialogOptions { title: title.into(), directory, ..FileDialogOptions::new() }, move |s: &mut State, picked, _| match picked {
        Ok(Some(path)) => then(s, Ok(path.to_string_lossy().into_owned())),
        Ok(None) => {}
        Err(e) => then(s, Err(format!("The folder window did not open ({}). Type the path instead.", e.0))),
    });
}

/// Beside the Overview: where a backup begins.
pub(super) fn side(s: &State, i: usize, p: &Pal) -> Option<El> {
    if s.backup.form.as_ref().is_some_and(|f| f.id == s.apps[i].id) {
        return None;
    }
    let other = s.backup.form.as_ref().is_some_and(|f| matches!(f.stage, Stage::Working(_)));
    Some(panel("Backup", "", p).child(col().px(14.0).pb(14.0).gap(10.0).items_start()
        .child(body("One file with everything, also what is not committed or pushed.", p.muted).w(310.0).wrap())
        .child(if other { body("Another project is being backed up.", p.muted) } else { link("back-up".into(), "Back up", p).on_press(move |s: &mut State| open_backup(s, i)) })))
}

fn tick(key: &str, label: &str, on: bool, p: &Pal, go: fn(&mut State)) -> El {
    row().gap(10.0).items_center().child(checkbox(key.into(), label.into(), on.then_some(8.0), p).on_press(move |s: &mut State| go(s))).child(body(label, p.text))
}
fn fact(name: &str, value: String, color: Color, p: &Pal) -> El {
    row().gap(12.0).items_start().child(body(name, p.muted).w(130.0)).child(body(value, color).w(0.0).grow(1.0).shrink().wrap())
}
/// The first few, and how many more.
fn some(all: &[String]) -> String {
    const MOST: usize = 6;
    let more = if all.len() > MOST { format!(" and {} more", all.len() - MOST) } else { String::new() };
    format!("{}{more}", all[..all.len().min(MOST)].join(", "))
}
fn wait(what: &str, p: &Pal) -> El {
    row().gap(10.0).items_center().child(spinner(p)).child(body(what, p.text))
}

/// Above the rest of the Overview, while this project is backed up or has just been brought back.
pub(super) fn view(s: &State, i: usize, p: &Pal) -> Option<El> {
    let x = &s.apps[i];
    if let Some(b) = s.backup.back.as_ref().filter(|b| b.id == x.id) {
        return Some(brought_back(s, i, b, p));
    }
    let f = s.backup.form.as_ref().filter(|f| f.id == x.id)?;
    let out = panel("Back up", "", p).key("backup");
    let mut card = col().px(14.0).pb(14.0).gap(12.0);
    let problem = f.problem.as_ref().map(|e| body(crate::live::capital(e), p.bad).wrap());
    let cancel = |label: &str| secondary("backup-cancel", label, p).on_press(|s: &mut State| s.backup.form = None);
    match &f.stage {
        Stage::Looking => return Some(out.child(card.child(row().gap(16.0).items_center().child(wait("Looking at what is in it", p)).child(cancel("Cancel"))))),
        Stage::Working(c) => {
            let c = c.clone();
            let stopping = c.is_set();
            return Some(out.child(card.child(wait(if stopping { "Stopping" } else { "Saving, and reading the file back to compare it" }, p))
                .child(body("You can go on working elsewhere in UanOps. Do not change this project's files meanwhile.", p.muted).wrap())
                .children((!stopping).then(|| row().child(secondary("backup-stop", "Stop", p).on_press(move |_: &mut State| c.cancel()))))));
        }
        Stage::Done { file, bytes, freed } => {
            card = card.child(t(format!("Saved, {}", size(bytes / 1024)), STRONG, p.good)).child(body(file.clone(), p.text).wrap())
                .child(body("Every file in it was read back and is the same as in the project.", p.muted).wrap());
            card = match freed {
                Some(Ok(kb)) => card.child(body(format!("Freed {}. Install its packages before you start it again.", size(*kb)), p.text).wrap()),
                Some(Err(e)) => card.child(body(format!("Space was not freed: {e}"), p.warn).wrap()),
                None => card,
            };
            return Some(out.child(card.child(row().gap(8.0).child({ let file = file.clone(); super::copy::copy("copy-backup", s, "Copy path", "Copy the path of the backup", p, move |_| file.clone()) }).child(secondary("backup-done", "Done", p).on_press(|s: &mut State| s.backup.form = None)))));
        }
        Stage::Ready => {}
    }
    let Some(l) = &f.look else {
        return Some(out.child(card.children(problem).child(row().gap(8.0).child(secondary("backup-again", "Try again", p).on_press(look_at_backup)).child(cancel("Cancel")))));
    };
    if let Some(top) = &l.around {
        return Some(out.child(card.child(body(format!("This project is a folder in the repository in {top}, which has its commits. So only all of that can be backed up, with the other projects in it."), p.text).wrap())
            .children(problem).child(row().gap(8.0).child(primary("backup-whole", "Look at all of it").on_press(|s: &mut State| {
                if let Some(f) = form(s) { f.whole = true; }
                look_at_backup(s);
            })).child(cancel("Cancel")))));
    }
    card = card.child(col().gap(6.0)
        .child(fact("Only here", if l.only_here.is_empty() { "Nothing that Git knows of. All commits are pushed, and no file is changed. Files that Git ignores are not looked at.".into() } else { crate::live::capital(&l.only_here.join(", ")) }, if l.only_here.is_empty() { p.text } else { p.warn }, p))
        .child(fact("In the backup", format!("{}, {} before it is packed", count(l.files as usize, "file", "files"), size(l.bytes / 1024)), p.text, p))
        .children((!l.left_out.is_empty()).then(|| fact("Left out", format!("{}, which can be made again: {}", size(l.left_kb), some(&l.left_out)), p.text, p)))
        .children(f.whole.then(|| fact("Folder", l.folder.clone(), p.text, p))));
    card = card.child(row().gap(8.0).items_end()
        .child(field("backup-to", "Folder for the backup", if cfg!(windows) { r"D:\Backups" } else { "~/Backups" }, &f.to, to, look_at_backup, p).w(0.0).grow(1.0).shrink())
        .child(secondary("backup-browse", "Browse", p).h(34.0).on_press(|_: &mut State, tx: &mut Tx| pick_folder(tx, "Choose the folder for the backup", None, |s, r| {
            let Some(f) = form(s) else { return };
            match r {
                Ok(path) => { f.to = TextEdit::new(path); look_at_backup(s); }
                Err(e) => f.problem = Some(e),
            }
        }))));
    if s.settings.backups.is_empty() {
        card = card.child(body("UanOps remembers it for the next backup. You can change it in Settings.", p.muted).wrap());
    }
    let mut kind = row().gap(8.0).role("radiogroup").label("Format");
    for (key, name, zip) in [("backup-tar", ".tar.gz", false), ("backup-zip", ".zip", true)] {
        kind = kind.child(choice(key.into(), name, f.zip == zip, p).h(28.0).on_press(move |s: &mut State| if let Some(f) = form(s) { f.zip = zip }));
    }
    let mut ticks = col().gap(8.0);
    let secret: Vec<String> = l.env.iter().cloned().chain((!l.vars.is_empty()).then(|| format!("{} set in UanOps", some(&l.vars)))).collect();
    if !secret.is_empty() {
        ticks = ticks.child(tick("backup-env", &format!("With variables: {}", some(&secret)), f.env, p, |s| if let Some(f) = form(s) { f.env = !f.env }));
        if f.env {
            ticks = ticks.child(body("They are often passwords. The backup is not encrypted, so keep it where only you can read it.", p.muted).pl(26.0).wrap());
        }
    }
    if !l.left_out.is_empty() && !f.whole {
        ticks = ticks.child(if x.on { body("Stop the project first if you also want to free up space.", p.muted) } else {
            tick("backup-free", &format!("Free up space too: afterwards, delete the {} that is left out", size(l.left_kb)), f.free, p, |s| if let Some(f) = form(s) { f.free = !f.free })
        });
    }
    let warnings = l.warnings.iter().map(|w| body(format!("{w}."), p.warn).wrap());
    Some(out.child(card.child(kind).child(ticks).children(warnings).children(problem)
        .child(row().gap(8.0).child(primary("backup-go", "Back up").on_press(make_backup)).child(cancel("Cancel")))))
}

fn brought_back(s: &State, i: usize, b: &Back, p: &Pal) -> El {
    let x = &s.apps[i];
    let mut card = col().px(14.0).pb(14.0).gap(12.0)
        .child(body(format!("Its files are as they were in the backup. {}It does not start or prepare updates by itself until you turn that on again in its Settings.", if b.bare { "Its packages are not in a backup, so install them before you start it. " } else { "" }), p.text).wrap());
    if !b.links.is_empty() {
        card = card.child(body(format!("Left out, because they lead out of the project or this system refused them: {}", some(&b.links)), p.warn).wrap());
    }
    let done = secondary("back-done", "Done", p).on_press(|s: &mut State| s.backup.back = None);
    let end = match s.busy.get(&x.id) {
        Some(doing) => row().child(wait(doing, p)),
        None if !b.bare => row().child(done),
        None => row().gap(8.0).child(primary("back-install", "Install its packages").on_press(move |s: &mut State| { s.backup.back = None; s.tab = super::project::PACKAGES; reinstall(s, i); })).child(done),
    };
    panel("Restored", "", p).key("restored").child(card.child(end))
}

/// On Add project, below where the project is to be.
pub(super) fn restoring(s: &State, r: &Restore, p: &Pal) -> El {
    let mut out = col().key("restoring").gap(18.0);
    let problem = r.problem.as_ref().map(|e| t(crate::live::capital(e), BODY, p.bad).wrap());
    if let Some(u) = &r.asks {
        let ok = r.trust;
        return out.child(col().key("trust").gap(8.0).px(14.0).py(12.0).radius(6.0).border(1.0, p.warn)
            .child(t("This backup decides which programs are started", STRONG, p.warn))
            .child(body("These run when Git or UanOps works with the project, or when you start it. That is normal if you set them up yourself. Do not keep it if the backup came from someone else and you do not know them.", p.text).wrap())
            .children(u.starts.iter().map(|x| t(x.clone(), inter(12.5, 400.0), p.muted).wrap()))
            .child(tick("trust-backup", "I trust this backup", ok, p, |s| if let Some(r) = &mut s.backup.restore { r.trust = !r.trust })))
            .children(problem)
            .child(match &r.busy {
                Some((doing, _)) => wait(doing, p),
                None => row().gap(8.0).child(primary("restore-keep", "Add project").on_press(keep_restored)).child(sure(s, "restore-discard".into(), "Delete what was restored", "Really delete it?", p, discard_restored)),
            });
    }
    let half = |e: El| e.w(0.0).grow(1.0).shrink();
    out = out.child(row().gap(8.0).items_end()
        .child(half(field("backup-file", "Backup, a .tar.gz or .zip that UanOps made", if cfg!(windows) { r"D:\Backups\shop-2026-12-28-101500.tar.gz" } else { "~/Backups/shop-2026-12-28-101500.tar.gz" }, &r.file,
            |s| { let r = s.backup.restore.get_or_insert_default(); r.about = None; &mut r.file }, read_backup, p)))
        .child(secondary("backup-file-browse", "Browse", p).h(34.0).on_press(|s: &mut State, tx: &mut Tx| {
            let directory = Some(s.settings.backups.clone()).filter(|b| !b.is_empty() && !b.starts_with('~')).map(Into::into);
            let filters = vec![("Backups".to_string(), vec!["gz".to_string(), "zip".to_string()])];
            tx.open_file(FileDialogOptions { title: "Choose the backup".into(), directory, filters, ..FileDialogOptions::new() }, |s: &mut State, picked, _| {
                let Some(r) = &mut s.backup.restore else { return };
                match picked {
                    Ok(Some(path)) => { (r.file, r.about) = (TextEdit::new(path.to_string_lossy()), None); read_backup(s); }
                    Ok(None) => {}
                    Err(e) => r.problem = Some(format!("The window did not open ({}). Type the path instead.", e.0)),
                }
            });
        })));
    let stop = || secondary("restore-cancel", "Cancel", p).on_press(|s: &mut State| match s.backup.restore.as_ref().and_then(|r| r.busy.as_ref()) {
        Some((_, c)) => c.cancel(),
        None => s.backup.restore = None,
    });
    let Some(a) = &r.about else {
        return out.children(problem).child(row().gap(12.0).items_center().child(match &r.busy { Some((doing, _)) => wait(doing, p), None => primary("restore-read", "Look at it").on_press(read_backup) }).child(stop()));
    };
    out = out.child(col().key("about-backup").gap(6.0).px(14.0).py(12.0).radius(6.0).border(1.0, p.line)
        .child(t(a.project.name.clone(), STRONG, p.text))
        .child(fact("Made", format!("{}, by UanOps {}", super::live::ago(a.made_ms), a.uanops), p.text, p))
        .child(fact("Holds", format!("{}, {}", count(a.files as usize, "file", "files"), size(a.bytes / 1024)), p.text, p))
        .child(fact("Variables", if a.env { "With files such as .env" } else { "Left out when it was made" }.into(), p.text, p))
        .children((!a.programs.is_empty()).then(|| fact("Used with", a.programs.join(", "), p.text, p)))
        .children((!a.inside.is_empty()).then(|| fact("Project", format!("In {} of the repository, which is restored as a whole", a.inside), p.text, p))))
        .child(row().gap(8.0).items_end().child(half(field("restore-to", "Folder for the project, new or empty", if cfg!(windows) && s.add.host == HostId::Local { r"C:\Projects\shop" } else { "~/Projects/shop" }, &r.to,
            |s| &mut s.backup.restore.get_or_insert_default().to, restore_backup, p)))
            .child(secondary("restore-browse", "Browse", p).h(34.0).on_press(|s: &mut State, tx: &mut Tx| pick_folder(tx, "Choose a new or empty folder", begin(&s.add.host), |s, picked| if let Some(r) = &mut s.backup.restore {
                match picked { Ok(path) => r.to = TextEdit::new(path), Err(e) => r.problem = Some(e) }
            }))));
    out.children(problem).child(row().gap(12.0).items_center().child(match &r.busy { Some((doing, _)) => wait(doing, p), None => primary("restore-go", "Restore").on_press(restore_backup) }).child(stop()))
        .child(t("Nothing outside that folder is changed. Only restore backups you trust.", SMALL, p.muted).wrap())
}
