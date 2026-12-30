//! What comes along with the ticked updates, between the list of them and its buttons.
use super::live::count;
use super::patch::chosen;
use super::*;
use uanops_core::along::{Along, about, can};
use uanops_core::host::Cancel;

#[derive(Default)]
pub struct Looked {
    pub busy: bool,
    pub answer: Option<Result<Along, String>>,
    pub cancel: Cancel,
}

/// Works with npm and pnpm only, and there is no button where it cannot work.
pub(super) fn button(s: &State, x: &App, p: &Pal) -> Option<El> {
    let manager = &s.scans.get(&x.id)?.as_ref().ok()?.manager;
    let busy = s.along.get(&x.id).is_some_and(|l| l.busy);
    let i = s.sel;
    can(manager).then(|| steady("comes-along", "What comes along", 140.0, !busy && !chosen(s, x).is_empty(), p, move |s| crate::live::comes_along(s, i)))
}

fn versions(from: &str, to: &str) -> String {
    match (from, to) {
        ("", to) => format!("new, {to}"),
        (from, "") => format!("{from}, no longer there"),
        (from, to) => format!("{from} to {to}"),
    }
}

pub(super) fn panel(s: &State, x: &App, p: &Pal) -> Option<El> {
    let looked = s.along.get(&x.id)?;
    let id = x.id.clone();
    let line = |text: String, tone: Color| row().px(14.0).py(4.0).child(body(text, tone).w(0.0).grow(1.0).shrink().wrap());
    let mut list = col();
    let mut title = "What comes along".to_string();
    match &looked.answer {
        _ if looked.busy => list = list.child(row().px(14.0).py(4.0).gap(8.0).items_center().child(spinner(p)).child(body("Trying it on a copy. Nothing in the project changes.", p.muted))),
        None => return None,
        Some(Err(e)) => list = list.child(line(e.clone(), p.warn)),
        Some(Ok(a)) if a.of != about(&chosen(s, x)) => list = list.child(line("Something else is ticked now. Press What comes along again.".into(), p.muted)),
        Some(Ok(a)) => {
            title = if a.moves.is_empty() { "Nothing else changes".into() } else { format!("{} with it", count(a.moves.len(), "other package changes", "other packages change")) };
            // What needs a person first.
            match &a.bad {
                Ok(bad) => for b in bad { list = list.child(line(format!("{} {} has a known vulnerability: {} ({})", b.package, b.version, b.title, b.severity.word()), p.warn)); },
                Err(e) => list = list.child(line(format!("Whether they have known vulnerabilities could not be looked up: {e}"), p.warn)),
            }
            for k in &a.late { list = list.child(line(k.told(), p.warn)); }
            if a.bad.as_ref().is_ok_and(|b| b.is_empty()) && !a.moves.is_empty() { list = list.child(line("No known vulnerability comes in.".into(), p.good)); }
            for (n, from, to) in &a.moves {
                list = list.child(row().px(14.0).py(4.0).gap(12.0).child(body(n.clone(), p.text).w(0.0).grow(1.0).shrink().wrap()).child(body(versions(from, to), p.muted).w(0.0).grow(1.0).shrink().wrap()));
            }
        }
    }
    let close = link("along-close".into(), if looked.busy { "Stop" } else { "Close" }, p).on_press(move |s: &mut State| if let Some(l) = s.along.remove(&id) { l.cancel.cancel() });
    Some(col().border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(row().h(34.0).px(14.0).gap(12.0).items_center().child(t(title, STRONG, p.text).grow(1.0).shrink().truncate()).child(close))
        .child(col().key("along").max_h(190.0).min_h(0.0).pb(6.0).scroll(ScrollSpec::default()).child(list)))
}
