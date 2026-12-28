//! What UanOps needs from the machines projects are on: a list in Settings, beside the form for new projects, and what the
//! dashboard says when something is missing.
use super::live::count;
use super::*;
use crate::live::check_needs;
use uanops_core::needs::{Machine, Program};
use uanops_core::registry::HostId;

pub(super) fn place(host: &HostId) -> String {
    match host {
        HostId::Local => "On this computer".into(),
        HostId::Wsl(d) => format!("In {d}"),
    }
}

/// One program, with a way to get it when it is not there.
pub(super) fn program(x: &Program, at: usize, p: &Pal) -> El {
    let state = match &x.version {
        Some(v) => body(if v.is_empty() { "Installed" } else { v }, if x.too_old_for.is_empty() { p.muted } else { p.warn }),
        None => body("Not installed", p.bad),
    };
    let mut about = col().key(format!("program-{at}-{}", x.name)).px(14.0).py(10.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(row().gap(10.0).child(t(x.name, inter(13.5, 500.0), p.text).grow(1.0)).child(state));
    let used = match &x.used_by[..] { [] => String::new(), [one] => format!(" Used by {one}."), all => format!(" Used by {} projects.", all.len()) };
    about = about.child(t(format!("{}{used}", x.what_for), SMALL, p.muted).wrap());
    if let Some((who, range)) = x.too_old_for.first() {
        let more = match x.too_old_for.len() { 1 => String::new(), n => format!(" So {} {}.", if n == 2 { "does" } else { "do" }, count(n - 1, "other project", "other projects")) };
        about = about.child(body(format!("{who} asks for {range}, which is newer.{more}"), p.warn).wrap());
    }
    if x.version.is_none() || !x.too_old_for.is_empty() {
        let site = x.site;
        about = about.child(row().pt(4.0).child(link(format!("get-{at}-{}", x.name), &format!("Get {}", x.name), p).on_press(move |s: &mut State| s.notice = crate::launch::page(site).err())));
    }
    about
}

/// In Settings, for every machine with projects.
pub(super) fn settings(s: &State, p: &Pal) -> El {
    let again = if s.needs.looking { spinner(p) } else { secondary("check-needs", "Check again", p).h(26.0).on_press(|s: &mut State| check_needs(s, true)) };
    let mut out = panel_with("What UanOps needs", "", Some(again), p);
    if s.needs.all.is_empty() {
        return out.child(line(p).child(body(if s.needs.looking { "Looking for Node.js, Git and package managers" } else { "Not checked yet" }, p.muted)));
    }
    for (at, m) in s.needs.all.iter().enumerate() {
        out = out.child(row().px(14.0).pt(12.0).pb(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t(place(&m.host), STRONG, p.muted)));
        if let Some(e) = &m.problem {
            out = out.child(col().px(14.0).pb(10.0).child(body(format!("Could not look there: {e}"), p.bad).wrap()));
        }
        out = m.programs.iter().fold(out, |out, x| out.child(program(x, at, p)));
    }
    out
}

/// For the dashboard: whether it is missing or only old, what to do, and why.
pub(super) fn jobs(all: &[Machine]) -> Vec<(bool, String, String)> {
    let mut out = Vec::new();
    for m in all {
        let place = match &m.host { HostId::Local => String::new(), HostId::Wsl(d) => format!(" in {d}") };
        for x in &m.programs {
            if x.version.is_none() {
                let why = match &x.used_by[..] { [] => x.what_for.to_string(), [one] => format!("{one} uses it"), all => format!("{} projects use it", all.len()) };
                out.push((true, format!("Install {}{place}", x.name), why));
            } else if let Some((who, range)) = x.too_old_for.first() {
                let more = match x.too_old_for.len() { 1 => String::new(), n => format!(", and {} more", n - 1) };
                out.push((false, format!("Update {}{place}", x.name), format!("{who} asks for {range}{more}")));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dashboard_says_what_to_install_and_for_whom() {
        let one = |name, version: Option<&str>, used: &[&str], old: &[(&str, &str)]| Program {
            name, version: version.map(String::from), site: "", what_for: "Does things.", used_by: used.iter().map(|x| x.to_string()).collect(), too_old_for: old.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        };
        let all = [Machine { host: HostId::Wsl("Debian".into()), problem: None, programs: vec![one("Node.js", Some("18.0.0"), &[], &[("limpet", ">=22"), ("whelk", ">=20")]), one("Git", None, &[], &[]), one("Bun", None, &["a", "b"], &[]), one("curl", Some(""), &[], &[])] }];
        let got: Vec<String> = jobs(&all).into_iter().map(|(gone, what, why)| format!("{gone} {what}: {why}")).collect();
        assert_eq!(got, ["false Update Node.js in Debian: limpet asks for >=22, and 1 more", "true Install Git in Debian: Does things.", "true Install Bun in Debian: 2 projects use it"]);
    }
}
