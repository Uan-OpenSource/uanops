//! Which overrides are still needed, below what is said about them on the Security tab.
use super::live::{ago, capital, count};
use super::patch::{blocked, checkbox};
use super::project::PACKAGES;
use super::safety::foot;
use super::*;
use std::collections::BTreeSet;
use uanops_core::host::Cancel;
use uanops_core::needed::{Checked, Verdict};

#[derive(Default)]
pub struct Tried {
    /// How many of how many are done, while it is being tried.
    pub at: Option<(usize, usize)>,
    pub answer: Option<Result<Checked, String>>,
    /// To be removed. None by itself: an override can be there for another reason.
    pub ticks: BTreeSet<String>,
    pub cancel: Cancel,
}

fn small(x: String, p: &Pal) -> El {
    t(x, SMALL, p.muted).w_full().wrap()
}
/// The first few of these, and how many more.
fn few(all: Vec<String>) -> Vec<String> {
    const MOST: usize = 3;
    let more = all.len().saturating_sub(MOST);
    all.into_iter().take(MOST).chain((more > 0).then(|| format!("And {more} more."))).collect()
}

/// The answer in a few words, and why.
fn said(v: &Verdict) -> (&'static str, Vec<String>) {
    match v {
        Verdict::Needed(back) => ("Still needed", few(back.iter().map(|b| format!("{} {} would come back: {}", b.package, b.version, b.title)).collect())),
        Verdict::Spare(moved) if moved.is_empty() => ("Not for security", vec!["Nothing changes without it.".into()]),
        Verdict::Spare(moved) => ("Not for security", few(moved.iter().map(|(n, a, b)| format!("A new lockfile would take {n} {} instead of {}.", if b.is_empty() { "none" } else { b }, if a.is_empty() { "none" } else { a })).collect())),
        Verdict::CannotTell(e) => ("Cannot tell", vec![capital(e)]),
    }
}
/// The answers for in a copied text; empty when there are none.
pub(super) fn written(s: &State, x: &App) -> String {
    let Some(Ok(c)) = s.needed.get(&x.id).and_then(|t| t.answer.as_ref()) else { return String::new() };
    c.answers.iter().map(|a| { let (word, why) = said(&a.verdict); format!("- {}, forced to {}: {}. {}\n", a.key, a.to, word.to_lowercase(), why.join(" ")) }).collect()
}

pub(super) fn answers(s: &State, x: &App, p: &Pal) -> Option<El> {
    let tried = s.needed.get(&x.id)?;
    let c = match tried.answer.as_ref()? {
        Ok(c) => c,
        Err(e) if e == "Cancelled" => return None,
        Err(e) => return Some(col().px(14.0).py(9.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body("Could not find out which are needed", p.warn)).child(small(e.clone(), p))),
    };
    let head = row().px(14.0).py(8.0).gap(8.0).fill(p.page).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(t("Still needed?", inter(13.0, 600.0), p.text).grow(1.0)).child(t(ago(c.at_ms), SMALL, p.muted));
    let mut list = col().child(head);
    if !c.outdated.is_empty() {
        let these: BTreeSet<String> = c.outdated.iter().map(|b| format!("{} {}", b.package, b.version)).collect();
        list = list.child(col().px(14.0).py(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(format!("A new lockfile alone would get rid of {}, without another override.", these.into_iter().collect::<Vec<_>>().join(", ")), p.text).w_full().wrap()));
    }
    let id = &x.id;
    for a in &c.answers {
        let (word, more) = said(&a.verdict);
        let tone = match a.verdict { Verdict::Needed(_) => p.good, Verdict::Spare(_) => p.muted, Verdict::CannotTell(_) => p.warn };
        let on = tried.ticks.contains(&a.key);
        let tick = matches!(a.verdict, Verdict::Spare(_)).then(|| {
            let (id, key) = (id.clone(), a.key.clone());
            checkbox(format!("spare-{key}"), format!("Remove the override of {key}{}", if on { ", selected" } else { "" }), on.then_some(8.0), p).on_press(move |s: &mut State| {
                if let Some(x) = s.needed.get_mut(&id) && !x.ticks.remove(&key) { x.ticks.insert(key.clone()); }
            })
        });
        list = list.child(col().px(14.0).py(9.0).gap(4.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().gap(10.0).items_center().children(tick).child(t(a.key.clone(), inter(13.5, 500.0), p.text).w(0.0).grow(1.0).shrink().truncate()).child(t(word, SMALL, tone)))
            .child(small(format!("Forced to {}", a.to), p)).children(more.into_iter().map(|m| small(m, p))));
    }
    let all = match &c.together {
        Some(Verdict::Spare(_)) => Some("All that are not for security can go at once: no known vulnerability comes back.".to_string()),
        Some(Verdict::Needed(back)) => Some(format!("Not all of them can go at once: {} {} would come back.", back[0].package, back[0].version)),
        Some(Verdict::CannotTell(e)) => Some(format!("Whether all of them can go at once is not known: {e}")),
        None => None,
    };
    Some(list.children(all.map(|a| col().px(14.0).py(9.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(small(a, p)))))
}

/// Both buttons, always in the same place.
pub(super) fn bar(s: &State, x: &App, forced: usize, p: &Pal) -> Option<El> {
    if forced == 0 {
        return None;
    }
    let (i, tried) = (s.sel, s.needed.get(&x.id));
    let at = tried.and_then(|t| t.at);
    let id = x.id.clone();
    let check = steady("needed-check", "Check which are still needed", 212.0, at.is_none(), p, move |s| crate::live::try_overrides(s, i));
    let stop = at.map(|_| link("needed-stop".into(), "Stop", p).on_press(move |s: &mut State| if let Some(t) = s.needed.get(&id) { t.cancel.cancel() }));
    let spare = tried.is_some_and(|t| matches!(&t.answer, Some(Ok(c)) if c.spare().next().is_some()));
    let keys: Vec<String> = tried.map(|t| t.ticks.iter().cloned().collect()).unwrap_or_default();
    let why = blocked(s, x);
    let says = match (at, why) {
        (Some((n, all)), _) if all > 0 => format!("Trying without each: {n} of {all}"),
        (Some(_), _) => "Reading the lockfile".into(),
        (None, Some(why)) if spare => why.to_string(),
        (None, _) if !keys.is_empty() => format!("Removes {}. Your checks run before and after.", count(keys.len(), "override", "overrides")),
        (None, _) if spare => "Tick what to remove. Some may have another reason.".into(),
        _ => "Tries it on a copy. Nothing in the project changes.".into(),
    };
    let can = at.is_none() && why.is_none() && !keys.is_empty();
    let remove = steady("needed-remove", "Remove", 84.0, can, p, move |s| {
        s.tab = PACKAGES;
        crate::live::drop_overrides(s, i, keys.clone());
    });
    // As high with one line as with two, so that nothing moves.
    Some(col().child(row().h(46.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(check).children(stop)).child(foot(says, Some(remove), p).h(60.0)))
}
