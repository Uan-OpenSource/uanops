//! Where one is and was: the breadcrumbs above each page, and back and forward as in a browser.
//! Pages change in many places, so [`sync`] looks at where one is before each frame instead of being told.
use super::project::TABS;
use super::*;
use rune::Tx;

const MOST: usize = 100;

#[derive(Clone, Default, PartialEq, Debug)]
struct Place {
    page: usize,
    tab: usize,
    /// The open project, or the one selected in the list.
    project: Option<String>,
    topic: usize,
    package: Option<String>,
    problem: Option<String>,
    dependency: Option<String>,
}
impl Place {
    fn here(s: &State) -> Place {
        let project = [DETAIL, 1].contains(&s.page).then(|| s.apps.get(s.sel).map(|a| a.id.clone())).flatten();
        Place { page: s.page, tab: if s.page == DETAIL { s.tab } else { 0 }, project, topic: if s.page == HELP { s.help.at() } else { 0 },
            package: s.package.clone(), problem: s.problem.clone(), dependency: s.deps.package.clone() }
    }
    /// The same step: what is selected in a list is remembered, but is no step of its own.
    fn is(&self, b: &Place) -> bool {
        (self.page, self.tab, self.topic) == (b.page, b.tab, b.topic) && (self.page != DETAIL || self.project == b.project)
    }
    fn go(&self, s: &mut State) -> bool {
        let at = self.project.as_ref().and_then(|id| s.apps.iter().position(|a| a.id == *id));
        if self.page == DETAIL && at.is_none() {
            return false;
        }
        s.sel = at.unwrap_or(s.sel);
        if self.page == DETAIL {
            s.tab = self.tab;
        }
        if self.page == HELP {
            s.help.turn(self.topic);
        }
        (s.page, s.open.sure) = (self.page, None);
        (s.package, s.problem, s.deps.package) = (self.package.clone(), self.problem.clone(), self.dependency.clone());
        true
    }
}

#[derive(Default)]
pub struct Trail {
    past: Vec<Place>,
    now: Option<Place>,
    next: Vec<Place>,
}

/// Notes a step that was just made.
pub fn sync(s: &mut State) {
    if s.source == Source::Loading {
        return;
    }
    let here = Place::here(s);
    // What a check found is about that project, or all of them, and does not go along to another.
    if s.trail.now.as_ref().is_some_and(|w| (w.page, &w.project) != (here.page, &here.project)) && let Some((text, one)) = &s.lead {
        let there = match one { Some(_) => here.page == DETAIL && here.project == *one, None => here.page == SECURITY };
        if !there && s.notice.as_ref() == Some(text) {
            (s.notice, s.said, s.lead) = (None, None, None);
        }
    }
    if let Some(was) = s.trail.now.replace(here.clone()).filter(|w| !w.is(&here)) {
        s.trail.next.clear();
        // A form that was filled in or left is nothing to return to.
        if was.page != ADD {
            s.trail.past.push(was);
        }
        if s.trail.past.len() > MOST {
            s.trail.past.remove(0);
        }
    }
}

/// Goes to the last place, or the next one after having gone back. One whose project is gone is passed by.
pub fn step(s: &mut State, back: bool) {
    if s.finder.open || s.listed.is_some() {
        return;
    }
    sync(s);
    while let Some(to) = if back { s.trail.past.pop() } else { s.trail.next.pop() } {
        if to.go(s) {
            if let Some(was) = s.trail.now.replace(to) {
                if back { s.trail.next.push(was) } else { s.trail.past.push(was) }
            }
            return;
        }
    }
}

/// The way to this page: its names, and where each leads. The last is the page itself.
fn way(s: &State) -> Vec<(String, Option<Go>)> {
    let page = |n: usize, name: &str| -> (String, Option<Go>) { (name.into(), Some(Box::new(move |s: &mut State| s.page = n))) };
    let one = |name: String| (name, None);
    match s.page {
        0 => vec![one("Dashboard".into())],
        DETAIL => {
            let mut out = vec![page(1, "Projects")];
            let Some(x) = s.apps.get(s.sel) else { return out };
            out.push((x.name.clone(), Some(Box::new(|s: &mut State| s.tab = 0))));
            out.extend(TABS.iter().find(|t| t.0 == s.tab).map(|t| one(t.1.into())));
            out
        }
        ADD => vec![page(1, "Projects"), one("Add projects".into())],
        PATCHES => std::iter::once(page(PATCHES, "Patches")).chain(s.package.clone().map(one)).collect(),
        SECURITY => {
            let open = s.problem.as_ref().and_then(|k| s.problems.iter().find(|x| x.key() == *k)).map(|x| one(x.package.clone()));
            std::iter::once(page(SECURITY, "Security")).chain(open).collect()
        }
        DEPENDENCIES => std::iter::once(page(DEPENDENCIES, "Dependencies")).chain(s.deps.package.clone().map(one)).collect(),
        HELP => vec![("Help".into(), Some(Box::new(|s: &mut State| s.help.turn(0)) as Go)), one(s.help.title().into())],
        n => vec![one(match n { LOGS => "Logs", TIDY => "Housekeeping", TERMINAL => "Terminal", PREFERENCES => "Settings", NOTICES => "Notifications", _ => "Projects" }.into())],
    }
}

pub(super) fn bar(s: &State, p: &Pal) -> Option<El> {
    if s.source != Source::Live || s.apps.is_empty() {
        return None;
    }
    let arrow = |key: &str, label: &str, keys: &str, back: bool| {
        let any = if back { !s.trail.past.is_empty() } else { !s.trail.next.is_empty() };
        let points = if back { [[9.6, 3.6], [5.2, 8.0], [9.6, 12.4]] } else { [[6.4, 3.6], [10.8, 8.0], [6.4, 12.4]] };
        let color = if any { p.text } else { p.muted.alpha(0.4) };
        let e = if any { lively(row()) } else { row() }.key(key.to_string()).size(26.0, 26.0).center().radius(6.0).role("button").label(label.to_string()).shortcut_hint(keys.to_string())
            .child(canvas(Shape::new().stroke_with(points.to_vec(), false, 1.6, LineCap::Round, color)).size(16.0, 16.0));
        tip(if any { e.focusable(true).on_press(move |s: &mut State| step(s, back)) } else { e }, key)
    };
    let mut out = row().h(38.0).px(14.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(row().gap(2.0).child(arrow("go-back", "Back", tips::keys("Alt+Left", "Option+Left"), true)).child(arrow("go-forward", "Forward", tips::keys("Alt+Right", "Option+Right"), false)));
    let way = way(s);
    let last = way.len() - 1;
    for (n, (name, go)) in way.into_iter().enumerate() {
        if n > 0 {
            out = out.child(t("/", inter(13.0, 400.0), p.muted.alpha(0.6)));
        }
        let word = t(name.clone(), inter(13.0, 500.0), if n == last { p.text } else { p.muted });
        out = out.child(match go.filter(|_| n < last) {
            Some(go) => tip(row().key(format!("crumb-{n}")).radius(3.0).hover(p.muted.alpha(0.12)).focusable(true).role("link").label(name).child(word), &format!("crumb-{n}")).on_press(move |s: &mut State| go(s)),
            None => word.shrink().truncate(),
        });
    }
    Some(out)
}

/// The extra buttons of a mouse.
pub(super) fn buttons(e: El) -> El {
    e.on_button(|s: &mut State, b: rune::PointerButton, _: &mut Tx| {
        let back = match b { rune::PointerButton::Back => true, rune::PointerButton::Forward => false, _ => return false };
        step(s, back);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_check_found_stays_with_its_project() {
        let app = |id: &str| App { id: id.into(), name: id.into(), ..App::default() };
        let mut s = State { source: Source::Live, apps: vec![app("a"), app("b")], ..State::default() };
        let checked = |s: &mut State, one: Option<&str>| {
            let text = String::from("checked");
            (s.lead, s.said, s.notice) = (Some((text.clone(), one.map(String::from))), Some(text.clone()), Some(text));
        };
        let to = |s: &mut State, page, sel| { (s.page, s.sel) = (page, sel); sync(s); s.notice.is_some() };
        to(&mut s, 1, 0);
        checked(&mut s, Some("a"));
        assert!(to(&mut s, 1, 0), "nobody went anywhere");
        assert!(to(&mut s, DETAIL, 0), "See results");
        assert!(!to(&mut s, DETAIL, 1));
        checked(&mut s, None);
        assert!(to(&mut s, SECURITY, 1));
        assert!(!to(&mut s, 0, 1));
        // Anything else that was said stays until it is closed.
        s.notice = Some("Could not push".into());
        assert!(to(&mut s, 1, 0));
    }

    #[test]
    fn goes_back_and_forward_as_in_a_browser() {
        let app = |id: &str| App { id: id.into(), name: id.into(), ..App::default() };
        let mut s = State { source: Source::Live, apps: vec![app("a"), app("b")], ..State::default() };
        let to = |s: &mut State, page, sel, tab| { (s.page, s.sel, s.tab) = (page, sel, tab); sync(s) };
        let at = |s: &State| (s.page, s.sel, s.tab);
        sync(&mut s);
        step(&mut s, true);
        assert_eq!(at(&s), (0, 0, 0), "nowhere to go");
        to(&mut s, 1, 0, 0);
        to(&mut s, 1, 1, 0);
        to(&mut s, DETAIL, 1, 0);
        to(&mut s, DETAIL, 1, 3);
        step(&mut s, true);
        assert_eq!(at(&s), (DETAIL, 1, 0));
        step(&mut s, true);
        assert_eq!((s.page, s.sel), (1, 1), "the list as it was left");
        step(&mut s, false);
        step(&mut s, false);
        assert_eq!(at(&s), (DETAIL, 1, 3));
        step(&mut s, true);
        // A new step ends the way forward.
        to(&mut s, PATCHES, 1, 0);
        assert!(s.trail.next.is_empty());
        // A project that was removed is passed by, and one that moved is found.
        s.apps.remove(1);
        s.sel = 0;
        step(&mut s, true);
        assert_eq!(s.page, 1);
        assert_eq!(way(&s).len(), 1);
    }
}
