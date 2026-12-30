//! What applies to UanOps as a whole. Each choice is saved as it is made.

use super::live::{count, notice};
use super::add::field;
use super::copy::copy;
use super::*;
use crate::live::{BASE, background, change_base, check_plugins, save_typed, choose, update_plugin, gate_all, install_tool, prepare_all, save_webhook, test_webhook};
use uanops_core::settings::{AGES, Change, Companion, EVERY, Editor, HOURS, REUSE, STATUS, Terminal};
use uanops_core::registry::Prepare;
use uanops_core::tools::{BASE_OLD_MS, Fared, GATES, SCANNERS};

/// A setting with its control at the end.
fn item(name: &str, note: &str, control: El, p: &Pal) -> El {
    row().px(14.0).py(11.0).gap(18.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(t(name, inter(13.5, 500.0), p.text)).child(body(note, p.muted).wrap()))
        .child(control)
}

/// One of a few.
fn pick(key: &str, name: &str, all: Vec<(String, bool, Change)>, p: &Pal) -> El {
    let mut out = row().radius(6.0).border(1.0, edge(p)).border_layout().clip_rounded(6.0).role("radiogroup").label(name.to_string());
    for (n, (label, on, change)) in all.into_iter().enumerate() {
        out = out.child(row().key(format!("{key}-{n}")).h(30.0).px(12.0).center().fill(if on { p.tint } else { p.surface }).hover_fill(if on { p.tint } else { p.muted.alpha(0.16) })
            .border_sides([0.0, 0.0, 0.0, if n > 0 { 1.0 } else { 0.0 }], p.line).focusable(true).role("radio").checked(on).label(label.clone())
            .child(t(label, if on { STRONG } else { BODY }, p.text)).on_press(move |s: &mut State| choose(s, change.clone())));
    }
    out
}

fn switch(key: &str, name: &str, on: bool, change: Change, p: &Pal) -> El {
    button(key, if on { "On" } else { "Off" }, STRONG, if on { ink() } else { p.text }, if on { lime() } else { p.surface }, 6.0)
        .border(1.0, if on { lime() } else { edge(p) }).w(60.0).role("switch").checked(on).label(name.to_string()).on_press(move |s: &mut State| choose(s, change.clone()))
}

type Get = fn(&mut State) -> &mut TextEdit;
/// Some addresses or names that were typed, each with a way to take it out, and a field for more.
fn names(s: &State, n: usize, key: &'static str, [name, note, label, hint]: [&str; 4], have: Vec<(String, Change)>, p: &Pal) -> El {
    // The field takes plain functions, one for each.
    let (get, go): (Get, fn(&mut State)) = match n {
        0 => (|s| &mut s.typed[0], |s| save_typed(s, 0)),
        1 => (|s| &mut s.typed[1], |s| save_typed(s, 1)),
        2 => (|s| &mut s.typed[2], |s| save_typed(s, 2)),
        3 => (|s| &mut s.typed[3], |s| save_typed(s, 3)),
        _ => (|s| &mut s.typed[4], |s| save_typed(s, 4)),
    };
    col().px(14.0).py(11.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(t(name, inter(13.5, 500.0), p.text)).child(body(note, p.muted).wrap())
        .children(have.into_iter().enumerate().map(|(i, (x, without))| row().gap(14.0).items_center().child(body(x, p.text).w(0.0).grow(1.0).shrink().truncate())
            .child(link(format!("without-{key}-{i}"), "Remove", p).on_press(move |s: &mut State| choose(s, without.clone())))))
        .child(row().gap(8.0).items_end().child(field(key, label, hint, &s.typed[n], get, go, p).w(0.0).grow(1.0).shrink()).child(secondary(&format!("save-{key}"), "Save", p).h(34.0).on_press(go)))
}
/// How the security tools do their work.
fn options(s: &State, p: &Pal) -> El {
    let (now, r) = (&s.settings, &s.settings.rules);
    let part = |name: &str| row().px(14.0).pt(14.0).pb(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t(name, STRONG, p.muted));
    let mut out = panel("Tool options", "Optional", p);
    if !now.off.contains("cve-lite") {
        let at = s.plugins.base.flatten();
        let old = at.is_some_and(|t| uanops_core::packages::now_ms().saturating_sub(t) > BASE_OLD_MS);
        let busy = s.busy.get(BASE);
        let state = match (busy, s.plugins.base) {
            (Some(&"Removing"), _) => "Removing it.".to_string(),
            (Some(_), _) => "Downloading it, which can take a few minutes.".into(),
            (_, None) => "Looking for it.".into(),
            (_, Some(None)) => "Not downloaded. It is a download of about 230 MB, takes 550 MB of disk space, and needs 2 GB of memory while it is put together.".into(),
            (_, Some(Some(t))) => format!("Updated {}.{}", super::live::ago(t), if old { " That is more than a week, so it misses what was found since." } else { "" }),
        };
        let free = busy.is_none() && s.plugins.base.is_some();
        let can = free && at.is_some() && !r.offline;
        out = out.child(part("CVE Lite"))
            .child(row().px(14.0).pb(11.0).gap(18.0).items_center()
                .child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(t("Vulnerability database", inter(13.5, 500.0), p.text)).child(body(format!("All known vulnerabilities in npm packages, kept where your projects are. {state}"), if old && r.offline { p.warn } else { p.muted }).wrap()))
                .child(steady("base-remove", "Remove", 84.0, can, p, |s| change_base(s, true)))
                .child(steady("base-update", if at.is_some() { "Update database" } else { "Download database" }, 160.0, free, p, |s| change_base(s, false))))
            .child(item("Scan with that database", if at.is_none() && !r.offline { "Asks it instead of osv.dev, so scans work without that site. Download the database first." }
                else { "Asks it instead of osv.dev, so CVE Lite sends no package names. It is only as new as its last update. Not checked then: packages that are no longer supported, and overrides against npm." },
                if at.is_some() || r.offline { switch("base-use", "Scan with that database", r.offline, Change::Offline(!r.offline), p) } else {
                    gray(button("base-use", "Off", STRONG, p.muted.alpha(0.55), p.surface, 6.0)).border(1.0, edge(p).alpha(0.22)).w(60.0).role("switch").checked(false).label("Scan with that database") }, p))
            .child(names(s, 0, "osv", ["Your own advisory server", if r.offline { "Not used while CVE Lite goes by the database." } else { "Asked instead of osv.dev, if your company runs a copy that answers in the same way." }, "Address", "https://"],
                (!r.osv.is_empty()).then(|| (r.osv.clone(), Change::Osv(String::new()))).into_iter().collect(), p));
    }
    let days = |h: u64| match h { 24 => "1 day".to_string(), h => format!("{} days", h / 24) };
    let without = |all: &std::collections::BTreeSet<String>, x: &String| all.iter().filter(|y| *y != x).cloned().collect();
    out = out.child(part("Safe Chain"))
        // Below its text: there are too many to stand beside it.
        .child(col().px(14.0).py(11.0).gap(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t("New versions wait", inter(13.5, 500.0), p.text))
            .child(body("How old a version has to be before Safe Chain lets it in. Most malware is found within days. Its own setting is 2 days unless you changed it.", p.muted).wrap())
            .child(row().child(pick("age", "New versions wait", std::iter::once(("Its own".to_string(), r.age_hours.is_none(), Change::Age(None))).chain(AGES.iter().map(|&h| (days(h), r.age_hours == Some(h), Change::Age(Some(h))))).collect(), p))))
        .child(names(s, 1, "free", ["Packages that need not wait", "Such as your own. They are still checked for malware. Use commas between more. @company/* stands for all packages of @company.", "Packages", "@company/*"],
            r.free.iter().map(|x| (x.clone(), Change::Free(without(&r.free, x)))).collect(), p))
        .child(names(s, 2, "registries", ["Your own npm registries", "Safe Chain watches downloads from npm. Name others here to have it watch those too.", "Registries", "npm.company.com"],
            r.registries.iter().map(|x| (x.clone(), Change::Registries(without(&r.registries, x)))).collect(), p));
    if now.gitleaks {
        out = out.child(part("Gitleaks"))
            .child(item("Look inside encoded text", "Finds keys hidden in Base64 and the like. It takes longer and can bring more false alarms.", switch("encoded", "Look inside encoded text", r.encoded, Change::Encoded(!r.encoded), p), p))
            .child(item("Report allowed lines too", "Lines marked gitleaks:allow are skipped unless this is on.", switch("strict", "Report allowed lines too", r.strict, Change::Strict(!r.strict), p), p))
            .child(item("Never push with a finding", "Takes away Push anyway. A false alarm then has to be allowed in the project itself.", switch("block", "Never push with a finding", r.block, Change::Block(!r.block), p), p));
    }
    out
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let now = &s.settings;
    let hours = |h: u64| match h { 0 => "Never".to_string(), 1 => "1 hour".into(), h => format!("{h} hours") };
    let every = |n: u64| if n < 60 { format!("{n}s") } else { format!("{}m", n / 60) };

    let checking = panel("Checking", "", p)
        .child(item("Project status", "How often ports and Git are looked at. A crash is noticed within seconds whatever you choose.",
            pick("status", "Project status", STATUS.iter().map(|&n| (every(n), now.status_secs == n, Change::Status(n))).collect(), p), p))
        .child(item("Reuse a scan for", "A project is scanned again sooner when its packages change, or when part of its last scan failed.",
            pick("reuse", "Reuse a scan for", REUSE.iter().map(|&n| (hours(n), now.reuse_hours == n, Change::Reuse(n))).collect(), p), p));
    let preparing = s.apps.iter().filter(|x| x.project.as_ref().is_some_and(|q| q.prepare != Prepare::Off)).count();
    let all = |key: &str, label: &str, what: Prepare| link(key.into(), label, p).on_press(move |s: &mut State| prepare_all(s, what));
    let system = if cfg!(windows) { "Windows Task Scheduler" } else if cfg!(target_os = "macos") { "launchd" } else { "systemd" };
    let schedule = panel("Schedule", "UanOps never commits or pushes by itself", p)
        .child(item("Scan every", "So newly published vulnerabilities turn up without asking.",
            pick("every", "Scan every", EVERY.iter().map(|&n| (hours(n), now.scan_hours == n, Change::Scan(n))).collect(), p), p))
        .child(item("Prepare updates", &format!("On for {preparing} of {}. Once a day, installs updates, runs the checks and leaves them for you to try. Each project's own Settings say which.", count(s.apps.len(), "project", "projects")),
            row().gap(14.0).items_center().child(all("prepare-all", "Security fixes for all", Prepare::Security)).children((preparing > 0).then(|| all("prepare-none", "Off for all", Prepare::Off))), p))
        .child(item("Prepare from", "Local time. If the computer is off then, soon after it is on again. The weekly summary goes by this too.",
            pick("hour", "Prepare from", HOURS.iter().map(|&n| (format!("{n}:00"), now.hour == n, Change::Hour(n))).collect(), p), p))
        .child(item("Also while UanOps is closed", &format!("Adds a task to {system} that looks every hour whether something is due, while you are signed in.{}",
            if cfg!(windows) { " It starts WSL when a project there is due." } else if s.windows { " In WSL that works only while WSL runs; the Windows app can start it." } else { "" }),
            button("background", if now.background { "On" } else { "Off" }, STRONG, if now.background { ink() } else { p.text }, if now.background { lime() } else { p.surface }, 6.0)
                .border(1.0, if now.background { lime() } else { edge(p) }).w(60.0).role("switch").checked(now.background).label("Also while UanOps is closed").on_press(|s: &mut State| background(s, !s.settings.background)), p));

    let mut opening = panel("Opening projects", "", p)
        .child(item("Editor", "Opens the project's folder, inside WSL when it lives there.",
            pick("editor", "Editor", Editor::ALL.iter().map(|&e| (e.name().to_string(), now.editor == e, Change::Editor(e))).collect(), p), p));
    opening = opening.child(item("Terminal", "Opens in the project's folder.",
        pick("terminal", "Terminal", Terminal::ALL.iter().filter(|&&x| s.windows || x != Terminal::WindowsTerminal).map(|&x| (x.name().to_string(), now.terminal == x, Change::Terminal(x))).collect(), p), p));
    let adding = panel("New projects", "", p).child(names(s, 3, "ports", ["Port ranges", "New projects get a free port from these. One that names its own port keeps it. Without a range, it is the next free port above your other projects.", "Range", "4100-4199"],
        now.ports.iter().map(|x| (format!("{}-{}", x.0, x.1), Change::Ports(now.ports.iter().filter(|y| *y != x).copied().collect()))).collect(), p));
    let backups = panel("Backups", "", p).child(names(s, 4, "backups", ["Folder", "Where backups go unless you choose another folder for one. A disk other than the one with your projects is best.", "Folder", if cfg!(windows) { r"D:\Backups" } else { "~/Backups" }],
        (!now.backups.is_empty()).then(|| (now.backups.clone(), Change::Backups(String::new()))).into_iter().collect(), p))
        .child(row().px(14.0).pb(11.0).child(secondary("browse-backups", "Browse", p).on_press(|_: &mut State, tx: &mut rune::Tx| super::backup::pick_folder(tx, "Choose the folder for backups", None, |s, r| match r {
            Ok(path) => choose(s, Change::Backups(path)),
            Err(e) => s.notice = Some(e),
        }))))
        .child(item("Format", "Both hold the same. Every system opens a .zip by itself.",
            pick("backup-format", "Format", [(".tar.gz", false), (".zip", true)].into_iter().map(|(n, zip)| (n.to_string(), now.zip == zip, Change::Zip(zip))).collect(), p), p));
    let mut also = panel("More buttons for opening projects", "Turn on the ones you use", p);
    for x in Companion::ALL {
        let on = now.has(x);
        also = also.child(item(x.name(), x.does(), switch(&format!("with-{}", x.id()), &format!("Open projects in {}", x.name()), on, Change::Companion(x, !on), p), p));
    }
    let deploying = panel("Deploying", "", p).child(item("Vercel", "Adds a Deploys tab to projects that are linked to Vercel. Uses your own vercel command, signed in where the project lives.",
        switch("vercel", "Deployments on Vercel", now.vercel, Change::Vercel(!now.vercel), p), p));
    let program = uanops_core::program().map_or("uanops".into(), |f| f.display().to_string());
    let mut helping = panel("Assistants", "They can look, not change", p);
    let mut give = |key: &str, name: &str, note: &str, command: String| {
        let c = command.clone();
        helping = std::mem::replace(&mut helping, el()).child(col().px(14.0).py(11.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().gap(14.0).items_center().child(t(name, inter(13.5, 500.0), p.text).w(0.0).grow(1.0)).child(copy(key, s, "Copy", "Copy the command", p, move |_| c.clone())))
            .child(body(note, p.muted).wrap()).child(t(command, TextStyle::new(12.0, 400.0).family(Family::Mono).lh(18.0), p.text).wrap()));
    };
    let does = "Lets Claude Code see your projects, updates, errors and logs. Run this once in a terminal";
    if cfg!(windows) {
        give("connect", "Claude Code in Windows", &format!("{does} in Windows."), uanops_core::mcp::command(&program, false));
        if s.apps.iter().any(|x| x.project.as_ref().is_some_and(|q| q.host != uanops_core::registry::HostId::Local)) {
            give("connect-wsl", "Claude Code in WSL", &format!("{does} in WSL."), uanops_core::mcp::command(&program, true));
        }
    } else {
        give("connect", "Claude Code", &format!("{does}."), uanops_core::mcp::command(&program, false));
    }
    let look = panel("Appearance", "", p).child(item("Theme", "The sidebar stays dark in both.",
        pick("theme", "Theme", vec![("Dark".into(), !s.light, Change::Light(false)), ("Light".into(), s.light, Change::Light(true))], p), p));

    let scans = || s.scans.values().flatten();
    // A scan knows best, also about a copy of the person's own. Before the first one, the look for newer versions does.
    let lacks = |id: &str| {
        let mut seen = scans().filter_map(|c| c.tools.get(id)).filter(|f| **f != Fared::Off).peekable();
        if seen.peek().is_some() { seen.any(|f| *f == Fared::NotInstalled) } else { !s.apps.is_empty() && s.plugins.checked && !s.plugins.checking && !s.plugins.known.contains_key(id) }
    };
    let install = |tool: &'static uanops_core::tools::About| match s.busy.get(tool.id) {
        Some(doing) => Some(body(*doing, p.muted)),
        None if let Some(x) = s.plugins.known.get(tool.id).filter(|x| x.to.is_some() || x.soon.is_some()) => {
            let to = x.to.clone().map(|to| secondary(&format!("update-{}", tool.id), &format!("Update to {to}"), p).on_press(move |s: &mut State| update_plugin(s, tool, to.clone())));
            // As wide in both states, so that the second press lands on it too.
            let soon = x.soon.as_ref().map(|x| {
                let (key, v) = (format!("early-{}", tool.id), x.version.clone());
                let armed = s.open.sure.as_ref() == Some(&key);
                steady(&key.clone(), &if armed { "Really install?".to_string() } else { format!("Install {v} now") }, 156.0, true, p, move |s: &mut State| {
                    if s.open.sure.take().as_ref() == Some(&key) { update_plugin(s, tool, v.clone()) } else { s.open.sure = Some(key.clone()) }
                })
            });
            Some(col().gap(6.0).items_end().children(to).children(soon))
        }
        None if lacks(tool.id) && s.scanning.is_none() =>
            Some(link(format!("install-{}", tool.id), "Install", p).on_press(move |s: &mut State| install_tool(s, tool))),
        None => None,
    };
    let has = |id: &str| s.plugins.known.get(id).map_or(String::new(), |x| {
        let soon = x.soon.as_ref().map(|n| if s.open.sure.as_ref() == Some(&format!("early-{id}")) {
            format!(" {} came out {}. Bad versions are usually found within two days.", n.version, super::live::ago(n.out_ms))
        } else { format!(" {} is out, offered from {}.", n.version, super::dash::date(s, n.from_ms())) });
        format!(" You have version {}.{}", x.now, soon.unwrap_or_default())
    });
    let soon = s.plugins.known.values().filter(|x| x.soon.is_some()).count();
    let newer = s.plugins.known.values().filter(|x| x.to.is_some()).count();
    let says = if s.plugins.checking { "Checking for newer versions.".into() } else if newer > 0 { format!("{} to update.", count(newer, "tool", "tools")) }
        else if s.plugins.known.is_empty() { "UanOps has not installed any of them yet.".into() } else if soon > 0 { format!("{} with a version that is not two days old yet.", count(soon, "tool", "tools")) } else if s.plugins.checked { "They are up to date.".into() } else { "Not checked yet.".to_string() };
    // Its text gets longer when the button asks once more, which would move a button in the middle.
    let pinned = |id: &str, e: El| if s.plugins.known.get(id).is_some_and(|x| x.soon.is_some()) { e.items_start() } else { e };
    let mut tools = panel("Security tools", "", p)
        .child(item("Updates for these tools", &format!("{says} An update is installed only when you press it."),
            if s.plugins.checking { spinner(p) } else { secondary("check-plugins", "Check for updates", p).on_press(|s: &mut State| check_plugins(s, true)) }, p))
        .child(item("npm's advisories", "The vulnerabilities the npm registry knows of. Part of every scan, so there is nothing to turn on.", body("Always on", p.text), p));
    for tool in SCANNERS.iter().map(|x| x.about()) {
        let on = !now.off.contains(tool.id);
        let note = if on { format!("{}. {}.{}", tool.does, if now.rules.offline { "Goes by the database on this computer and sends no package names" } else if now.rules.osv.is_empty() { tool.network } else { "Sends package names to your own server and npm" }, has(tool.id)) } else { "Off: what only it finds is missing from Security, including the rules about overrides.".into() };
        let end = row().gap(14.0).items_center().children(install(tool).filter(|_| on)).child(switch(tool.id, tool.name, on, Change::Tool(tool.id.into(), !on), p));
        tools = tools.child(pinned(tool.id, item(tool.name, &note, end, p)));
    }
    for tool in GATES.iter().map(|x| x.about()) {
        let through = s.apps.iter().filter(|x| x.project.as_ref().is_some_and(|q| q.gates.contains(tool.id))).count();
        let none = format!("none-{}", tool.id);
        let armed = through > 0 && s.open.sure.as_ref() == Some(&none);
        let all = col().gap(6.0).child(steady(&format!("all-{}", tool.id), "Turn on for all", 126.0, through < s.apps.len(), p, move |s: &mut State| gate_all(s, tool.id, true)))
            .child(steady(&none.clone(), if armed { "Really turn off?" } else { "Turn off for all" }, 126.0, through > 0, p, move |s: &mut State| {
                if s.open.sure.take().as_ref() == Some(&none) { gate_all(s, tool.id, false) } else { s.open.sure = Some(none.clone()) }
            }));
        let state = if through == s.apps.len() { "On for all of them".to_string() } else { format!("On for {through} of {}", count(s.apps.len(), "project", "projects")) };
        let note = if armed { format!("This turns it off in {}. What UanOps installs there is then no longer checked for malware.", count(through, "project", "projects")) }
            else { format!("Checks what UanOps installs for malware. {state}. To turn it off for one, use that project's own Settings.{}", has(tool.id)) };
        tools = tools.child(pinned(tool.id, item(tool.name, &note, row().gap(14.0).items_center().children(install(tool)).child(all), p)));
        let on = now.new_gates.contains(tool.id);
        tools = tools.child(item(&format!("{} for new projects", tool.name), "Turns it on for the projects you add from now on. Until Safe Chain itself is installed, nothing can be installed in them.",
            switch(&format!("new-{}", tool.id), &format!("{} for new projects", tool.name), on, Change::NewGate(tool.id.into(), !on), p), p));
    }
    let leaks: &'static uanops_core::tools::About = &uanops_core::leaks::GITLEAKS;
    // Unlike the others it has no say in a scan, so whether it is there is known from the look for newer versions.
    let end = row().gap(14.0).items_center()
        .children(install(leaks).filter(|_| now.gitleaks || s.plugins.known.contains_key(leaks.id)))
        .child(tip(switch(leaks.id, "Look for secrets with Gitleaks", now.gitleaks, Change::Leaks(!now.gitleaks), p), leaks.id));
    let note = if now.gitleaks { format!("Looks for passwords and keys in your commits before every push from UanOps, and holds the push back if it finds one. It sends nothing.{}", has(leaks.id)) }
        else { "Off. Turn it on to look for passwords and keys in your commits before every push from UanOps. That downloads it from GitHub.".into() };
    tools = tools.child(pinned(leaks.id, item(leaks.name, &note, end, p)));
    let options = options(s, p);
    let hook = &now.webhook;
    let set = !hook.url.is_empty();
    let mut alerts = panel("Alerts", "", p).child(col().px(14.0).py(11.0).gap(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(row().gap(14.0).items_center().child(t("Webhook", inter(13.5, 500.0), p.text).grow(1.0))
            .children(set.then(|| link("test-webhook".into(), if s.testing { "Sending" } else { "Send a test" }, p).on_press(test_webhook)))
            .children(set.then(|| link("remove-webhook".into(), "Remove", p).on_press(|s: &mut State| choose(s, Change::Webhook(String::new()))))))
        .child(body(if set { format!("Alerts go to {}. The rest of its address is kept out of sight.", hook.host()) } else {
            "Sends alerts to Slack, Discord or any address that takes JSON, while UanOps is open or its schedule runs. They name the project and what happened.".into() }, p.muted).wrap())
        .children(s.tested.as_ref().map(|r| match r {
            Ok(()) => body("The test was sent.", p.good),
            Err(e) => body(format!("The test did not arrive: {e}"), p.bad).wrap(),
        }))
        .child(row().gap(8.0).items_end().child(field("webhook", if set { "Another address" } else { "Address" }, "https://", &s.webhook, |s| &mut s.webhook, save_webhook, p).w(0.0).grow(1.0).shrink())
            .child(secondary("save-webhook", "Save", p).h(34.0).on_press(save_webhook))));
    if set {
        alerts = alerts.child(item("Crashes", "A server ended by itself or did not start.", switch("alert-crashes", "Alerts about crashes", hook.crashes, Change::AlertCrashes(!hook.crashes), p), p))
            .child(item("Critical vulnerabilities", "A scan found one that the last scan did not have.", switch("alert-critical", "Alerts about critical vulnerabilities", hook.critical, Change::AlertCritical(!hook.critical), p), p))
            .child(item("Weekly summary", "On Mondays: vulnerabilities, updates, what is ready to try and what went wrong.", switch("weekly", "Weekly summary", now.summary, Change::Summary(!now.summary), p), p));
    }
    let about = panel(uanops_core::EDITION, &format!("Version {}", uanops_core::VERSION), p)
        .child(item("Data folder", &s.data_dir, el(), p))
        .child(item("Licence", "Copyright (C) 2026 Uan Software. Free software under the GNU Affero General Public License, version 3. It comes with no warranty.",
            link("licence".into(), "Read it", p).on_press(|s: &mut State| s.notice = crate::launch::page("https://www.gnu.org/licenses/agpl-3.0.html").err()), p));

    let half = || if table::narrow() { col().gap(12.0) } else { col().w(0.0).grow(1.0).gap(12.0) };
    col().px(20.0).py(18.0).gap(12.0)
        .child(row().gap(12.0).items_baseline().child(t("Settings", inter(21.0, 600.0), p.text)).child(body("For all projects. Saved as you choose.", p.muted)))
        .children(s.notice.iter().map(|_| notice(s, p)))
        .child(col().key("choices").grow(1.0).h(0.0).scroll(ScrollSpec::default()).child(if table::narrow() { col().gap(12.0) } else { row().gap(12.0).items_start() }.child(half().child(needs::settings(s, p)).child(schedule).child(builds::main(s, p)).child(checking).child(adding).child(backups).child(super::copies::settings(s, p)).child(opening).child(helping).child(deploying)).child(half().child(tools).child(options).child(alerts).child(also).child(look).child(about))))
}
