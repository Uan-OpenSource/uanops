//! What Gitleaks found in the commits to push.
use super::live::count;
use super::project::sure;
use super::*;
use crate::live::push;
use uanops_core::leaks::Leak;

const MOST: usize = 50;

/// Why nothing was pushed, and what to do about it.
pub(super) fn panel(s: &State, x: &App, p: &Pal) -> Option<El> {
    let all = s.leaks.get(&x.id).filter(|l| !l.is_empty())?;
    let (i, free) = (s.sel, !s.busy.contains_key(&x.id));
    let mut e = super::panel(&format!("Gitleaks found {}", uanops_core::leaks::count(all.len())), "", p).key("leaks");
    for l in all.iter().take(MOST) {
        e = e.child(col().px(14.0).py(8.0).gap(2.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(body(l.place(), p.text).wrap()).child(body(format!("{}, in commit {}", l.rule, l.short()), p.muted).wrap()));
    }
    if all.len() > MOST {
        e = e.child(line(p).child(body(format!("And {}.", count(all.len() - MOST, "more", "more")), p.muted)));
    }
    let block = s.settings.rules.block;
    let seen: Vec<String> = all.iter().map(|l| l.id.clone()).collect();
    Some(e.child(col().px(14.0).py(12.0).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body("Nothing was pushed. If one is real, take it out of the commit itself. Deleting it in a new commit is not enough, because the old commit still holds it. If anyone else may have seen it, replace the password or key too.", p.text).wrap())
        .children(block.then(|| body("Settings says never to push with a finding, so there is no Push anyway. To allow a false alarm, add its ID to a file named .gitleaksignore in the top folder of the repository, then press Check again.", p.text).wrap()))
        .child(row().gap(8.0).items_center().flex_wrap()
            .children(free.then(|| secondary("leaks-again", "Check again", p).on_press(move |s: &mut State| crate::live::check_leaks(s, i))))
            .child(super::copy::copy("cp-leaks", s, "Copy", "Copy where they are", p, |s| s.apps.get(s.sel).map_or(String::new(), |x| super::copy::leaks(x, s.leaks.get(&x.id).map_or(&[], |l: &Vec<Leak>| l)))))
            .children(block.then(|| super::copy::copy("cp-leak-ids", s, "Copy IDs", "Copy the IDs for .gitleaksignore", p, |s| s.apps.get(s.sel).and_then(|x| s.leaks.get(&x.id)).map_or(String::new(), |l| l.iter().map(|l| l.id.clone() + "\n").collect()))))
            .children(block.then(|| secondary("leaks-settings", "Settings", p).on_press(|s: &mut State| s.page = PREFERENCES)))
            .children((free && !block).then(|| sure(s, "leaks-push".into(), "Push anyway", "Really push them?", p, move |s| push(s, i, seen.clone())))))))
}
