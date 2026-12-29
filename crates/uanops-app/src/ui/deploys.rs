//! Deployments of one project on Vercel. Only there when that is turned on and the folder is linked.
use super::live::{ago, count};
use super::project::sure;
use super::*;
use crate::live::{deploy, deployments, find_sites, find_teams, link_site, set};
use uanops_core::control::Setting;
use uanops_core::vercel::{Deployment, Site, Stage, Team, log_id};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Deploys {
    /// By project id. Asked for when the tab opens.
    pub lists: HashMap<String, Result<Vec<Deployment>, String>>,
    pub loading: HashSet<String>,
    /// What is being deployed from here, and whether to production.
    pub now: HashMap<String, bool>,
    /// Choosing which project on Vercel a folder belongs to.
    pub linking: Option<Linking>,
}

#[derive(Default)]
pub struct Linking {
    /// The project's id.
    pub id: String,
    pub teams: Vec<Team>,
    pub team: usize,
    /// None while Vercel is asked.
    pub sites: Option<Vec<Site>>,
    pub problem: Option<String>,
    pub find: rune::TextEdit,
    /// It is being linked now.
    pub busy: bool,
}

/// On Overview, for a folder that is not linked. Without it, nothing would say why there is no Deploys tab.
pub(super) fn unlinked(s: &State, i: usize, p: &Pal) -> Option<El> {
    const MOST: usize = 8;
    let x = &s.apps[i];
    let project = x.project.as_ref().filter(|x| s.settings.vercel && !x.not_on_vercel)?;
    if linked(s, &project.id).is_some() {
        return None;
    }
    let out = panel("Vercel", "Not linked", p);
    let mut card = col().px(14.0).pb(14.0).gap(10.0);
    let Some(l) = s.deploys.linking.as_ref().filter(|l| l.id == x.id) else {
        return Some(out.child(card.child(body("UanOps cannot tell which project on Vercel this folder belongs to, so it has no Deploys tab.", p.muted).w(310.0).wrap())
            .child(row().gap(8.0).child(link("link-vercel".into(), "Link to Vercel", p).on_press(move |s: &mut State| find_teams(s, i)))
                .child(link("not-on-vercel".into(), "Not on Vercel", p).on_press(move |s: &mut State| set(s, i, Setting::Vercel(false)))))));
    };
    if l.teams.len() > 1 {
        let mut teams = row().gap(6.0).flex_wrap();
        for (n, team) in l.teams.iter().enumerate() {
            teams = teams.child(super::add::choice(format!("team-{n}"), &team.name, l.team == n, p).h(26.0).px(11.0).on_press(move |s: &mut State| find_sites(s, n)));
        }
        card = card.child(teams);
    }
    let mut rows = col();
    match &l.sites {
        _ if l.problem.is_some() => card = card.child(body(crate::live::capital(l.problem.as_ref()?), p.bad).w(310.0).wrap()),
        None => card = card.child(row().gap(10.0).items_center().child(spinner(p)).child(body("Asking Vercel", p.muted))),
        Some(all) if all.is_empty() => card = card.child(body("This team has no projects on Vercel.", p.muted)),
        Some(all) => {
            let want = l.find.text.trim().to_lowercase();
            let fits: Vec<&Site> = all.iter().filter(|x| x.name.to_lowercase().contains(&want)).collect();
            card = card.child(body("Which one is it?", p.text));
            if all.len() > MOST {
                card = card.child(super::add::field("find-site", "Find by name", "", &l.find, |s| &mut s.deploys.linking.get_or_insert_default().find, |_| {}, p).w(310.0));
            }
            for site in fits.iter().take(MOST) {
                let one = (*site).clone();
                rows = rows.child(line(p).child(col().w(0.0).grow(1.0).shrink().child(body(site.name.clone(), p.text).truncate())
                        .children((!site.url.is_empty()).then(|| t(site.url.trim_start_matches("https://").to_string(), SMALL, p.muted).truncate())))
                    .children((!l.busy).then(|| link(format!("site-{}", site.name), "Link", p).on_press(move |s: &mut State| link_site(s, i, one.clone())))));
            }
            if fits.len() > MOST {
                rows = rows.child(line(p).child(body(format!("{} more. Type a part of the name.", fits.len() - MOST), p.muted)));
            } else if fits.is_empty() {
                rows = rows.child(line(p).child(body("None with that name.", p.muted)));
            }
        }
    }
    let end = if l.busy { row().gap(10.0).items_center().child(spinner(p)).child(body("Linking", p.muted)) } else {
        row().gap(8.0).children(l.problem.is_some().then(|| link("link-vercel".into(), "Try again", p).on_press(move |s: &mut State| find_teams(s, i))))
            .child(link("link-cancel".into(), "Cancel", p).on_press(|s: &mut State| s.deploys.linking = None))
    };
    Some(out.child(card).child(rows).child(row().px(14.0).py(12.0).child(end)))
}

/// The name of the open project on Vercel.
pub fn linked<'a>(s: &'a State, id: &str) -> Option<&'a String> {
    s.open.details.as_ref().filter(|_| s.settings.vercel && s.open.id == id)?.as_ref().ok()?.vercel.as_ref()
}

pub(super) fn view(s: &State, i: usize, p: &Pal) -> El {
    let x = &s.apps[i];
    let now = s.deploys.now.get(&x.id);
    let wide = |e: El| e.w(0.0).grow(1.0).shrink();

    let mut list = panel("Deployments", linked(s, &x.id).map_or("", |n| n), p);
    let loading = s.deploys.loading.contains(&x.id);
    list = match s.deploys.lists.get(&x.id) {
        None => list.child(line(p).child(spinner(p)).child(body("Asking Vercel", p.muted))),
        Some(Err(e)) => list.child(row().px(14.0).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t(crate::live::capital(e), BODY, p.bad).wrap())),
        Some(Ok(all)) if all.is_empty() => list.child(line(p).child(body("None yet.", p.muted))),
        Some(Ok(all)) => {
            let mut rows = col();
            for (n, d) in all.iter().enumerate() {
                let (word, color) = match d.stage {
                    Stage::Ready => ("Ready", p.good),
                    Stage::Failed => ("Failed", p.bad),
                    Stage::Building => ("Building", p.warn),
                    Stage::Waiting => ("Waiting", p.muted),
                    Stage::Cancelled => ("Cancelled", p.muted),
                };
                let live = d.target == "production";
                let about = if d.title.is_empty() { d.url.trim_start_matches("https://").to_string() } else { d.title.clone() };
                let url = d.url.clone();
                rows = rows.child(line(p).child(row().w(86.0).child(chip(word.into(), color)))
                    .child(body(if live { "Production".into() } else { crate::live::capital(&d.target) }, if live { p.text } else { p.muted }).w(84.0).truncate())
                    .child(wide(body(about, p.text)).truncate()).child(body(d.branch.clone(), p.muted).w(120.0).truncate())
                    .child(right(80.0, body(ago(d.at_ms), p.muted)))
                    .child(link(format!("deployment-{n}"), "Open", p).on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err())));
            }
            list.child(col().max_h(330.0).min_h(0.0).scroll(ScrollSpec::default()).child(rows))
        }
    };

    let text = if s.log.0 == log_id(&x.id) { s.log.1.trim_end() } else { "" };
    let said = (!text.is_empty()).then(|| {
        let mut lines = col().px(14.0).py(10.0).gap(3.0);
        let all: Vec<&str> = text.lines().collect();
        for l in &all[all.len().saturating_sub(300)..] {
            lines = lines.child(t(if l.is_empty() { " " } else { l }, inter(12.5, 400.0), p.text).wrap());
        }
        panel("Output", if now.is_some() { "Following the end" } else { "Last deployment from here" }, p).min_h(0.0).grow(1.0)
            .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(lines))
    });

    let mut what = String::from("Sends the folder as it is now");
    if x.changed > 0 {
        what += &format!(", with {} not committed", count(x.changed as usize, "change", "changes"));
    }
    what += ". Vercel builds it.";
    let mut card = col().px(14.0).pb(14.0).gap(12.0).child(body(what, p.muted).w(310.0).wrap());
    if s.deploys.lists.get(&x.id).is_some_and(|l| l.as_ref().is_ok_and(|l| l.iter().any(|d| d.pushed))) {
        card = card.child(body("Vercel also deploys this project by itself when you push.", p.muted).w(310.0).wrap());
    }
    card = match now {
        Some(production) => card.child(row().gap(10.0).items_center().child(spinner(p)).child(body(if *production { "Deploying to production" } else { "Deploying a preview" }, p.text))),
        None if s.patching.now.contains_key(&x.id) => card.child(body("Its packages are being updated.", p.text)),
        None => card.child(row().gap(18.0).items_center().child(primary("deploy-preview", "Deploy a preview").on_press(move |s: &mut State| deploy(s, i, false)))
            .child(sure(s, "deploy-production".into(), "To production", "Really to production?", p, move |s| deploy(s, i, true)))),
    };
    let again = (!loading && now.is_none()).then(|| line(p).child(link("deployments-again".into(), "Look again", p).on_press(move |s: &mut State| deployments(s, i))));
    let side = col().w(340.0).gap(12.0).child(panel("Deploy", "", p).child(card));
    row().gap(12.0).child(wide(col().h_full().gap(12.0).child(list.children(again)).children(said))).child(side)
}
