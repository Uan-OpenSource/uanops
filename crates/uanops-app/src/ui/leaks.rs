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
    let seen: Vec<String> = all.iter().map(|l| l.id.clone()).collect();
    Some(e.child(col().px(14.0).py(12.0).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(body("Nothing was pushed. If one is real, take it out of the commit itself. Deleting it in a new commit is not enough, because the old commit still holds it. If anyone else may have seen it, replace the password or key too.", p.text).wrap())
        .child(row().gap(8.0).items_center().flex_wrap()
            .children(free.then(|| secondary("leaks-again", "Check again", p).on_press(move |s: &mut State| crate::live::check_leaks(s, i))))
            .child(super::copy::copy("cp-leaks", s, "Copy", "Copy where they are", p, |s| s.apps.get(s.sel).map_or(String::new(), |x| super::copy::leaks(x, s.leaks.get(&x.id).map_or(&[], |l: &Vec<Leak>| l)))))
            .children(free.then(|| sure(s, "leaks-push".into(), "Push anyway", "Really push them?", p, move |s| push(s, i, seen.clone())))))))
}
