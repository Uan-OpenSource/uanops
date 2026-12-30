//! The copy button, and what it copies. Written so that it says enough by itself: to paste into a chat, an issue or a
//! coding agent, which then knows the project, the folder and how to check the result.
use super::*;
use rune::Tx;
use uanops_core::registry::HostId;
use uanops_core::browser::Said;
use uanops_core::lint::{Level, Linted, Rule};
use uanops_core::packages::{Finding, Problem, Scan};
use uanops_core::tools::Hygiene;
use uanops_core::patch::{Check, Patch};
use uanops_core::veil::Veil;

/// How long the check mark stays.
const SHOWN: f64 = 2.0;
/// The button that was just used, and until when it says so.
pub type Copied = Option<(String, f64)>;

pub fn sync(s: &mut State, tx: &Tx) -> bool {
    let over = s.copied.as_ref().is_some_and(|c| c.1 <= tx.clock());
    if over {
        s.copied = None;
    }
    over
}

/// With a word beside it if `word` is not empty. `says` is for those who do not see the icon.
pub(super) fn copy(key: &str, s: &State, word: &str, says: &str, p: &Pal, text: impl Fn(&State) -> String + 'static) -> El {
    let done = s.copied.as_ref().is_some_and(|c| c.0 == key);
    let color = if done { p.good } else if word.is_empty() { p.muted } else { p.text };
    let icon = if done { Shape::new().stroke_with(vec![[3.2, 8.4], [6.6, 11.8], [13.0, 4.8]], false, 1.7, LineCap::Round, color) }
        else { Shape::new().stroke_svg("M6.7 5.5H12.3Q13.5 5.5 13.5 6.7V12.3Q13.5 13.5 12.3 13.5H6.7Q5.5 13.5 5.5 12.3V6.7Q5.5 5.5 6.7 5.5Z M3.3 10.5Q2.5 10.3 2.5 9.4V3.7Q2.5 2.5 3.7 2.5H9.4Q10.3 2.5 10.5 3.3", 1.3, LineCap::Round, color) };
    let id = key.to_string();
    let e = lively(row().key(key.to_string())).h(24.0).min_w(24.0).gap(6.0).center().radius(5.0).focusable(true).role("button").label(if done { "Copied".to_string() } else { says.to_string() })
        .child(canvas(icon).size(16.0, 16.0)).children((!word.is_empty()).then(|| t(if done { "Copied" } else { word }, inter(13.0, 600.0), color)));
    tip(if word.is_empty() { e } else { e.px(8.0).border(1.0, edge(p)).hover_border(p.muted) }, key).on_press(move |s: &mut State, tx: &mut Tx| {
        tx.copy(text(s));
        s.copied = Some((id.clone(), tx.clock() + SHOWN));
        tx.wake_after(std::time::Duration::from_secs_f64(SHOWN));
    })
}

/// What a program printed, to be pasted elsewhere: without the secrets that UanOps knows of. `id` is the project it is from.
pub(super) fn safe(s: &State, id: &str, text: &str) -> String {
    if let Some(v) = s.open.veil.as_ref().filter(|_| s.open.id == id) {
        return v.hide(text);
    }
    let text = Veil::known(s.apps.iter().filter(|a| a.id == id).filter_map(|a| a.project.as_ref())).hide(text);
    format!("{text}\nLook this over for secrets before you share it: it was not compared with the project's .env files.\n")
}

fn place(x: &App) -> String {
    let wsl = match x.project.as_ref().map(|p| &p.host) { Some(HostId::Wsl(d)) => format!(" (in WSL, {d})"), _ => String::new() };
    format!("Project: {}\nFolder: {}{wsl}\n", x.name, x.path)
}
fn script(s: &State, x: &App, name: &str) -> String {
    let manager = s.open.details.as_ref().filter(|_| s.open.id == x.id).and_then(|d| d.as_ref().ok()).and_then(|d| d.manager.split_whitespace().next()).unwrap_or("npm");
    format!("{manager} run {name}")
}
fn times(n: usize, one: &str, more: &str) -> String {
    super::live::count(n, one, more)
}

/// These rules, with every place that is known.
pub(super) fn lint(s: &State, x: &App, l: &Linted, which: impl Fn(&Rule) -> bool) -> String {
    let mut out = format!("Fix what Biome {} finds in this project.\n\n{}Check with: {}\n", l.version, place(x), script(s, x, "lint"));
    for r in l.rules.iter().filter(|r| which(r)) {
        let level = match r.level { Level::Error => "Error", Level::Warning => "Warning", Level::Info => "Hint" };
        out += &format!("\n{level}: {} ({}, {})\n", r.says, r.name, times(r.count, "place", "places"));
        if let Some(url) = r.url() {
            out += &format!("{url}\n");
        }
        r.places.iter().for_each(|(file, at)| out += &format!("- {file}:{at}\n"));
        if r.count > r.places.len() {
            out += &format!("- and {} more\n", r.count - r.places.len());
        }
        if r.name.ends_with("/noArrayIndexKey") {
            out += "Check that a new key is unique in the real data. Two rows can have the same name or date.\n";
        }
    }
    out
}

/// Where Gitleaks sees secrets, without them.
pub(super) fn leaks(x: &App, all: &[uanops_core::leaks::Leak]) -> String {
    let mut out = format!("Gitleaks found possible secrets in commits of this project that are not pushed yet.\n\n{}\n", place(x));
    all.iter().for_each(|l| out += &format!("- {} in commit {} ({})\n", l.place(), l.commit, l.rule));
    out + "\nFind out which are real, without printing them. A real one has to leave the commit itself, not only the newest version of the file. A false alarm gets the comment gitleaks:allow on its line, or the text it is found by goes into .gitleaks.toml. Do not push.\n"
}

/// A check that fails, what was updated, and what it printed.
pub(super) fn check(x: &App, done: &Patch, c: &Check) -> String {
    let since = if c.before == Some(false) { "It failed before the last update too" } else { "It fails since the last update" };
    let mut out = format!("The check \"{}\" fails in this project. {since}.\n\n{}", c.name, place(x));
    if !done.changes.is_empty() {
        out += "\nUpdated:\n";
        for u in &done.changes {
            let to = u.now.as_ref().or(u.to.as_ref()).map_or("latest", String::as_str);
            out += &format!("- {} {}\n", u.package, u.from.as_ref().map_or(to.to_string(), |f| format!("{f} to {to}")));
        }
    }
    out + &format!("\nOutput:\n```\n{}\n```\n", c.output.trim_end())
}

/// Why the scan of this project is incomplete.
pub(super) fn incomplete(x: &App) -> String {
    format!("The scan of this project's packages is incomplete.\n\n{}\n{}\n", place(x), x.scan_problem.as_deref().unwrap_or_default())
}

/// What the browser says about a project in development.
pub(super) fn browser(x: &App, all: &[Said]) -> String {
    let mut out = format!("Fix what the browser reports about this site. It runs in development.\n\n{}", place(x));
    for b in all {
        let level = match b.level { uanops_core::browser::Level::Error => "Error", _ => "Warning" };
        out += &format!("\n{level}{}:\n```\n{}\n```\n", if b.count > 1 { format!(" ({} times)", b.count) } else { String::new() }, b.text);
    }
    out
}

/// What is said about the overrides of a project, and `tried`, which of them are still needed.
pub(super) fn overrides(x: &App, scan: Option<&Scan>, all: &[&Hygiene], tried: &str) -> String {
    let mut out = format!("About the overrides of this project.\n\n{}", place(x));
    for h in all {
        out += &format!("\n{}: {} ({})\nPackage: {}\n", super::live::capital(h.severity.word()), h.message, h.rule, h.package);
        if let Some(e) = &h.evidence {
            out += &format!("Override: {} is forced to {}\nIn the lockfile: {}\n", e.key, e.to, if e.copies.is_empty() { "none".into() } else { e.copies.join(", ") });
        } else {
            scan.iter().flat_map(|c| &c.overrides).filter(|o| o.package == h.package).for_each(|o| out += &format!("Override: {} is forced to {}\n", o.package, o.version));
        }
        if !h.details.is_empty() {
            out += &format!("{}\n", h.details);
        }
        out.extend(h.mend.iter().map(|m| format!("Fix: {m}\n")));
        out.extend(h.url.iter().map(|u| format!("{u}\n")));
    }
    if !tried.is_empty() {
        out += &format!("\nStill needed for security, tried by leaving each out on a copy:\n{tried}");
    }
    out
}
/// A vulnerable package of one project. `how` is what UanOps says about fixing it.
pub(super) fn finding(x: &App, f: &Finding, how: &str) -> String {
    let mut out = format!("Vulnerable package: {} {}\n\n{}", f.package, f.current.as_deref().unwrap_or(""), place(x));
    let via: Vec<&str> = f.via.iter().filter(|v| **v != f.package).map(String::as_str).collect();
    out += &if f.direct || via.is_empty() { "Comes in: asked for by this project\n".to_string() } else { format!("Comes in: through {}\n", via.join(", then ")) };
    if !how.is_empty() {
        out += &format!("Fix: {how}\n");
    }
    for a in &f.advisories {
        out += &format!("\n{}: {}\n", super::live::capital(a.severity.word()), a.title);
        if !a.cves.is_empty() {
            out += &format!("{}\n", a.cves.join(", "));
        }
        if a.early {
            out += "New: published as a CVE, but not in the OSV database yet. Other tools may not know it.\n";
        }
        out.extend(a.url.iter().map(|u| format!("{u}\n")));
    }
    out
}
/// A vulnerability and the projects that have it, each with what fixes it.
pub(super) fn problem(x: &Problem, projects: &[(String, String)]) -> String {
    let a = &x.advisory;
    let mut out = format!("{}: {}\nPackage: {}\n", super::live::capital(a.severity.word()), x.title(), x.package);
    if !a.cves.is_empty() {
        out += &format!("Known as: {}\n", a.cves.join(", "));
    }
    if a.early {
        out += "New: published as a CVE, but not in the OSV database yet. Other tools may not know it.\n";
    }
    out.extend(a.url.iter().map(|u| format!("{u}\n")));
    out += "\nAffected projects:\n";
    projects.iter().for_each(|(name, how)| out += &if how.is_empty() { format!("- {name}\n") } else { format!("- {name}: {how}\n") });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_programs_printed_is_copied_without_secrets() {
        let mut s = State::default();
        s.open.id = "a".into();
        let text = "failed for postgres://me:pw12345@db/x with GH_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        let loose = safe(&s, "a", text);
        assert!(!loose.contains("pw12345") && !loose.contains("ghp_abc") && loose.contains("Look this over"), "{loose}");
        s.open.veil = Some(Veil::default());
        let known = safe(&s, "a", text);
        assert!(!known.contains("pw12345") && !known.contains("Look this over"), "{known}");
        assert!(safe(&s, "b", text).contains("Look this over"), "the values of one project say nothing about another");
    }

    #[test]
    fn an_override_is_copied_with_what_it_is_now_and_the_fix() {
        let x = App { name: "Tidepool".into(), path: "/home/me/tidepool".into(), ..App::default() };
        let h = Hygiene { rule: "OA011".into(), severity: uanops_core::packages::Severity::Moderate, package: "kelp".into(), message: "Lets in a new major version".into(), details: "Lower it.".into(),
            url: Some("https://example.com/OA011".into()), mend: Some("limited to >=1.0.0 <2".into()), reinstall: false, evidence: Some(uanops_core::alarms::Evidence { key: "kelp".into(), to: ">=1.0.0".into(), copies: vec!["2.0.0".into()], ..Default::default() }) };
        assert_eq!(overrides(&x, None, &[&h], "- kelp, forced to >=1.0.0: still needed. Why.\n"), "About the overrides of this project.\n\nProject: Tidepool\nFolder: /home/me/tidepool\n\n\
            Moderate: Lets in a new major version (OA011)\nPackage: kelp\nOverride: kelp is forced to >=1.0.0\nIn the lockfile: 2.0.0\nLower it.\nFix: limited to >=1.0.0 <2\nhttps://example.com/OA011\n\n\
            Still needed for security, tried by leaving each out on a copy:\n- kelp, forced to >=1.0.0: still needed. Why.\n");
    }

    #[test]
    fn an_incomplete_scan_says_which_project_and_why() {
        let x = App { name: "Tidepool".into(), path: "/home/me/tidepool".into(), scan_problem: Some("pnpm outdated: no ${TOKEN}; pnpm audit: 401".into()), ..App::default() };
        assert_eq!(incomplete(&x), "The scan of this project's packages is incomplete.\n\nProject: Tidepool\nFolder: /home/me/tidepool\n\npnpm outdated: no ${TOKEN}; pnpm audit: 401\n");
    }

    #[test]
    fn lint_says_all_an_agent_needs() {
        let x = App { name: "Tidepool".into(), path: "/home/me/tidepool".into(), ..App::default() };
        let rule = |name: &str, level, count| Rule { name: name.into(), level, says: "Not so.".into(), count, places: vec![("app/a.tsx".into(), 4)] };
        let l = Linted { version: "2.6.11".into(), rules: vec![rule("a11y/useValidAnchor", Level::Error, 3), rule("style/useImportType", Level::Warning, 1)], ..Default::default() };
        let text = lint(&State::default(), &x, &l, |r| r.level == Level::Error);
        assert_eq!(text, "Fix what Biome 2.6.11 finds in this project.\n\nProject: Tidepool\nFolder: /home/me/tidepool\nCheck with: npm run lint\n\nError: Not so. (a11y/useValidAnchor, 3 places)\nhttps://biomejs.dev/linter/rules/use-valid-anchor/\n- app/a.tsx:4\n- and 2 more\n");
        assert!(!text.contains("unique"));
        let keys = Linted { rules: vec![rule("suspicious/noArrayIndexKey", Level::Error, 1)], ..Default::default() };
        assert!(lint(&State::default(), &x, &keys, |_| true).contains("- app/a.tsx:4\nCheck that a new key is unique in the real data."));
        assert!(lint(&State::default(), &x, &l, |_| true).contains("Warning: Not so. (style/useImportType, 1 place)"));
    }
}
