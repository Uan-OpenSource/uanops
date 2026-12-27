//! What the browser says about a project while it runs in development.
use super::live::count;
use super::*;
use uanops_core::browser::{Level, Said};

/// Nothing while the build is served: what is known is from the dev server before it.
pub(super) fn said<'a>(s: &'a State, x: &App) -> &'a [Said] {
    if x.on && x.production { return &[] }
    s.browser.get(&x.id).map_or(&[], Vec::as_slice)
}
pub(super) fn errors(s: &State, x: &App) -> usize {
    said(s, x).iter().filter(|b| b.level == Level::Error).count()
}
/// The first error, on one line.
pub(super) fn first(s: &State, x: &App) -> Option<String> {
    said(s, x).iter().find(|b| b.level == Level::Error).map(|b| b.headline().to_string())
}

pub(super) fn panel(s: &State, x: &App, p: &Pal) -> Option<El> {
    let all = said(s, x);
    if all.is_empty() {
        return None;
    }
    let bad = errors(s, x);
    let note = [(bad, "error", "errors"), (all.len() - bad, "warning", "warnings")].into_iter().filter(|n| n.0 > 0).map(|(n, one, more)| count(n, one, more)).collect::<Vec<_>>().join(", ");
    let whole = (all.len() > 1).then(|| copy::copy("cp-browser", s, "Copy all", "Copy all of it", p, |s| s.apps.get(s.sel).map(|x| copy::safe(s, &x.id, &copy::browser(x, said(s, x)))).unwrap_or_default()));
    let mut rows = col();
    for (n, b) in all.iter().enumerate() {
        let (label, color) = match b.level { Level::Error => ("Error", p.bad), Level::Warning => ("Warning", p.warn) };
        let one = b.clone();
        rows = rows.child(row().px(14.0).py(8.0).gap(10.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().w(76.0).child(chip(label.into(), color)))
            .child(t(b.text.clone(), BODY, p.text).w(0.0).grow(1.0).shrink().wrap())
            .children((b.count > 1).then(|| t(format!("{} times", b.count), SMALL, p.muted)))
            .child(copy::copy(&format!("cp-browser-{n}"), s, "", "Copy this message", p, move |s| s.apps.get(s.sel).map(|x| copy::safe(s, &x.id, &copy::browser(x, std::slice::from_ref(&one)))).unwrap_or_default())));
    }
    Some(panel_with("In the browser", &if x.on { note } else { format!("{note}, last run") }, whole, p)
        .child(col().max_h(230.0).min_h(0.0).scroll(ScrollSpec::default()).child(rows)))
}
