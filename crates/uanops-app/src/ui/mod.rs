//! The UanOps screens in the "Ink" look. `live` shows real projects; the other screens are the full design on invented
//! data, reached with `gui --sample` and by the scenes, and move over as each part of the core arrives.
//! Lime means action or selection, nothing else. Surfaces are flat with one-pixel borders.
//! Every status carries a word, not only a colour.

pub mod archive;
pub mod backup;
mod browser;
mod builds;
mod checks;
mod dash;
pub mod commit;
pub mod deploys;
mod detail;
pub mod finder;
pub mod help;
pub mod add;
pub mod along;
pub mod copies;
pub mod needed;
pub mod patch;
pub mod project;
pub mod deps;
mod live;
mod leaks;
mod lint;
pub mod copy;
pub mod trail;
mod logo;
mod notices;
pub mod logs;
mod needs;
pub mod safety;
mod security;
mod settings;
pub mod table;
pub mod terminal;
pub mod tidy;
pub mod tips;

use crate::gui::{Source, State};
use rune::tok::Family;
use copy::copy;
use tips::tip;
use rune::{Color, Cursor, Cx, DecorationLine, El, LineCap, LoopSpec, ScrollSpec, Shape, TextDecoration, TextEdit, TextStyle, canvas, col, el, row, text, text_input};

const SAMPLE_CATS: [&str; 4] = ["Product", "Client", "Internal", "Personal"];

fn c(rgb: u32) -> Color {
    Color::srgb(rgb)
}
fn t(s: impl Into<String>, f: TextStyle, color: Color) -> El {
    text(s.into()).font(f).color(color)
}
/// Everything that can be pressed goes through this: it gets lighter or darker under the pointer and more so while it is held.
/// The hand is set for all of them in [`view`].
fn lively(e: El) -> El {
    let over = if tips::light() { ink() } else { paper() };
    e.hover(over.alpha(0.09)).press(over.alpha(0.18))
}
/// The edge of a control, clearer than the lines between rows.
fn edge(p: &Pal) -> Color {
    p.muted.alpha(0.5)
}
fn button(key: &str, label: &str, f: TextStyle, fg: Color, bg: Color, radius: f32) -> El {
    tip(lively(row().key(key.to_string()).h(32.0).px(14.0).center().radius(radius).fill(bg))
        .focusable(true).role("button").label(label.to_string())
        .child(t(label, f, fg)), key)
}
/// Grey, and nothing happens when it is pressed.
fn gray(e: El) -> El {
    let none = Color::srgba(0);
    e.hover(none).press(none).disabled(true)
}
/// A button that keeps its place: always there and always as wide, and grey while it cannot be used.
fn steady(key: &str, label: &str, w: f32, can: bool, p: &Pal, go: impl Fn(&mut State) + 'static) -> El {
    let e = match (can, key) {
        (true, "start") => primary(key, label).on_press(go),
        (true, _) => secondary(key, label, p).on_press(go),
        _ => gray(button(key, label, inter(13.5, 500.0), p.muted.alpha(0.55), p.surface, 6.0)).border(1.0, edge(p).alpha(0.22)),
    };
    e.px(0.0).w(w).min_w(w)
}
/// A name that leads somewhere, in between text that does not.
fn underlined(s: &str, f: TextStyle, color: Color, p: &Pal) -> El {
    t(s, f, color).text_decoration(TextDecoration::new(0..s.len(), DecorationLine::Underline).color(p.muted.alpha(0.7)))
}

struct Pal {
    page: Color,
    surface: Color,
    line: Color,
    text: Color,
    muted: Color,
    /// Selected row and active filter.
    tint: Color,
    good: Color,
    warn: Color,
    bad: Color,
}

fn pal(light: bool) -> Pal {
    if light {
        Pal { page: c(0xf7f7f4), surface: c(0xffffff), line: c(0xdcddd6), text: c(0x14171c), muted: c(0x5c636e),
            tint: c(0xe9f3cd), good: c(0x2c6e36), warn: c(0x8a5300), bad: c(0xb3261e) }
    } else {
        Pal { page: c(0x14171c), surface: c(0x1b1f26), line: c(0x2e343e), text: c(0xf7f7f4), muted: c(0x9ba3af),
            tint: c(0x2e3920), good: c(0x86d08f), warn: c(0xf0b557), bad: c(0xff9087) }
    }
}
fn lime() -> Color { c(0xa6d230) }
fn ink() -> Color { c(0x14171c) }
fn paper() -> Color { c(0xf7f7f4) }

const fn inter(size: f32, w: f32) -> TextStyle {
    TextStyle::new(size, w).family(Family::Named("Inter"))
}
const BODY: TextStyle = inter(13.5, 400.0);
const STRONG: TextStyle = inter(13.5, 600.0);
const SMALL: TextStyle = inter(12.0, 500.0);

fn primary(key: &str, label: &str) -> El {
    button(key, label, STRONG, ink(), lime(), 6.0)
}
fn secondary(key: &str, label: &str, p: &Pal) -> El {
    button(key, label, inter(13.5, 500.0), p.text, p.surface, 6.0).border(1.0, edge(p)).hover_border(p.muted)
}
fn chip(label: String, color: Color) -> El {
    row().h(20.0).px(8.0).center().radius(10.0).border(1.0, color.alpha(0.55)).child(t(label, SMALL, color))
}
fn right(w: f32, e: El) -> El {
    row().w(w).min_w(w).justify_end().child(e)
}
/// The same for a column that makes room in a narrow window.
fn some(w: f32, e: El) -> Option<El> {
    (w > 0.0).then(|| right(w, e))
}

/// A list row under a panel title.
fn line(p: &Pal) -> El {
    row().h(34.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
}
fn body(s: impl Into<String>, color: Color) -> El {
    t(s, BODY, color)
}

/// Project detail: reached from a project, not from the sidebar.
pub const DETAIL: usize = 10;
use crate::live::Newer;
pub const PATCHES: usize = 2;
pub const SECURITY: usize = 3;
pub const DEPENDENCIES: usize = 4;
pub const LOGS: usize = 5;
/// Those of UanOps; a project has its own on its page.
pub const TERMINAL: usize = 6;
pub const PREFERENCES: usize = 7;
pub const NOTICES: usize = 8;
pub const HELP: usize = 9;
pub const ADD: usize = 11;
pub const TIDY: usize = 12;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = pal(s.light);
    tips::begin(s, cx);
    table::begin(cx.window_width());
    cx.press_cursor(Cursor::Pointer);
    let page = match s.page {
        HELP => help::view(s, &p),
        _ if s.source != Source::Sample => live::view(s, &p),
        1 => projects(s, &p),
        2 => patches(s, &p),
        3 => security::view(s, &p),
        DETAIL => detail::view(s, &p),
        _ => dashboard(s, &p),
    };
    // Without a key of its own, Rune takes a page for the one before it, and slides its parts from there across the buttons.
    trail::buttons(row()).w_full().fill(p.page).child(sidebar(s))
        .child(col().w(0.0).grow(1.0).shrink().h_full().children(tips::banner(s, &p)).children(live::unfit(s, &p)).children(live::silence(s, &p)).children(trail::bar(s, &p)).child(page.key(format!("page-{}", s.page)).grow(1.0).min_h(0.0).w_full()))
        .children(commit::view(s, &p)).children(finder::view(s, &p))
}

/// The frame is ink in both themes.
const SIDEBAR: f32 = 200.0;
/// A Mac draws the buttons of the window over its top left corner.
const UNDER_BUTTONS: f32 = 42.0;

fn sidebar(s: &State) -> El {
    let (dim, edge) = (c(0x9ba3af), c(0x2e343e));
    let mut nav = col().gap(2.0);
    let sample = s.source == Source::Sample;
    let projects = if s.apps.is_empty() { String::new() } else { s.apps.len().to_string() };
    let updates = s.apps.iter().map(|a| a.updates).sum::<u32>().to_string();
    let problems = s.problems.len().to_string();
    let shells = s.terminal.open.len().to_string();
    let count = |i: usize| match i {
        1 => projects.as_str(),
        2 if sample => "577",
        2 if !s.scans.is_empty() => updates.as_str(),
        3 if sample => "47",
        SECURITY if !s.scans.is_empty() => problems.as_str(),
        TERMINAL if !s.terminal.open.is_empty() => shells.as_str(),
        _ => "",
    };
    const PAGES: [(usize, &str); 9] = [(0, "Dashboard"), (1, "Projects"), (PATCHES, "Patches"), (SECURITY, "Security"), (DEPENDENCIES, "Dependencies"), (TIDY, "Housekeeping"), (LOGS, "Logs"), (TERMINAL, "Terminal"), (PREFERENCES, "Settings")];
    for (i, name) in PAGES.iter().map(|(i, name)| (*i, name)) {
        // Without projects, the others have nothing to show.
        let nothing = s.source == Source::Live && s.apps.is_empty();
        if nothing && ((1..TERMINAL).contains(&i) || i == TIDY) || nothing && i == TERMINAL && s.terminal.open.is_empty() {
            continue;
        }
        let name = if nothing && i == 0 { &"Get started" } else { name };
        let on = s.page == i || (i == 1 && [DETAIL, ADD].contains(&s.page)) || (nothing && i == 0 && ![TERMINAL, PREFERENCES, NOTICES].contains(&s.page));
        let mut item = row().key(format!("nav-{i}")).h(32.0).px(10.0).items_center().radius(6.0)
            .fill(if on { c(0x2e3920) } else { Color::srgba(0) })
            .child(t(*name, inter(13.5, if on { 600.0 } else { 500.0 }), if on { paper() } else { c(0xc9cdd3) }).grow(1.0))
            .child(t(count(i), SMALL, if on { lime() } else { dim }));
        if i < 4 || !sample {
            item = item.hover(Color::srgba(0xffffff14)).focusable(true).role("button").label(*name)
                .on_press(move |s: &mut State| {
                    s.page = i;
                    if i == 1 { s.only = None; }
                });
        }
        nav = nav.child(tips::beside(item, &format!("nav-{i}")));
    }
    col().w(SIDEBAR).min_w(SIDEBAR).h_full().px(16.0).pt(if cfg!(target_os = "macos") || s.mac { UNDER_BUTTONS } else { 18.0 }).pb(18.0).gap(18.0).fill(c(0x0e1014)).border_sides([0.0, 1.0, 0.0, 0.0], edge)
        .child(row().px(10.0).child(logo::wordmark(22.0)))
        .child(tips::beside(row().key("find").h(32.0).px(10.0).items_center().radius(6.0).border(1.0, edge).hover(Color::srgba(0xffffff14))
            .focusable(true).role("button").label("Search or run").shortcut_hint(tips::keys("Ctrl+K", "Cmd+K")).on_press(finder::show)
            .child(t("Search or run", BODY, dim).grow(1.0)).child(t(tips::keys("Ctrl K", "⌘K"), SMALL, dim)), "find"))
        // What is below stays in view in a low window, and the pages scroll.
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(nav))
        .children((!sample).then(|| tips::beside(version(s), "release")))
        .child(col().gap(2.0).child(tips::beside(notifications(s), "nav-8"))
            .child(tips::beside(helps("nav-9", "Help", "F1", s.page == HELP).on_press(help::show), "nav-9"))
            .child(tips::beside(helps("tooltips", "Tooltips", "F2", s.explain).role("switch").checked(s.explain).on_press(|s: &mut State| s.explain = !s.explain), "tooltips")))
        .child(tips::beside(row().key("theme").h(26.0).radius(6.0).hover(Color::srgba(0xffffff14)).items_center().px(10.0).focusable(true).role("button").label("Switch theme")
            .on_press(|s: &mut State| crate::live::choose(s, uanops_core::settings::Change::Light(!s.light)))
            .child(t(if s.light { "Use dark theme" } else { "Use light theme" }, SMALL, c(0xc9cdd3))), "theme"))
}

/// A line of the sidebar with the key that does the same.
fn helps(key: &str, name: &str, does: &str, on: bool) -> El {
    row().key(key.to_string()).h(32.0).px(10.0).items_center().radius(6.0).fill(if on { c(0x2e3920) } else { Color::srgba(0) }).hover(Color::srgba(0xffffff14))
        .focusable(true).role("button").label(name.to_string()).shortcut_hint(does.to_string())
        .child(t(name, inter(13.5, if on { 600.0 } else { 500.0 }), if on { paper() } else { c(0xc9cdd3) }).grow(1.0)).child(t(does, SMALL, if on { lime() } else { c(0x9ba3af) }))
}

/// The version running, and whether there is a newer one.
fn version(s: &State) -> El {
    let quiet = c(0x9ba3af);
    let item = row().key("release").min_h(26.0).radius(6.0).px(10.0).gap(8.0).items_center();
    match &s.release {
        Newer::Out(r) => {
            let url = r.url.clone();
            item.py(7.0).hover(Color::srgba(0xffffff14)).border(1.0, lime()).focusable(true).role("button").label(format!("Get UanOps {}", r.version))
                .on_press(move |s: &mut State| s.notice = crate::launch::page(&url).err())
                .child(t(format!("Get UanOps {}", r.version), inter(13.0, 600.0), lime()))
        }
        Newer::Checking => item.child(t("Checking for a new version", SMALL, quiet)),
        now => item.hover(Color::srgba(0xffffff14)).focusable(true).role("button").label("Check for a new version").on_press(|s: &mut State| crate::live::check_release(s, true))
            .child(t(if *now == Newer::None { "UanOps is up to date" } else { "Check for a new version" }, SMALL, c(0xc9cdd3))),
    }
}

/// Leads to what happened, and says how much of it is new.
fn notifications(s: &State) -> El {
    let (sample, on) = (s.source == Source::Sample, s.page == NOTICES);
    let new = if sample { 3 } else { s.bell.iter().filter(|b| b.new).count() };
    let item = row().key("nav-8").h(32.0).px(10.0).items_center().radius(6.0).fill(if on { c(0x2e3920) } else { Color::srgba(0) })
        .child(t("Notifications", inter(13.5, if on || new > 0 { 600.0 } else { 500.0 }), if on || new > 0 { paper() } else { c(0xc9cdd3) }).grow(1.0))
        .children((new > 0).then(|| t(format!("{new} new"), SMALL, if on { lime() } else { paper() })));
    if sample { return item }
    item.hover(Color::srgba(0xffffff14)).focusable(true).role("button").label(format!("Notifications, {new} new")).on_press(|s: &mut State| s.page = NOTICES)
}
fn header(title: &str, note: &str, p: &Pal) -> El {
    // What does not fit beside it goes to a line of its own.
    row().min_h(36.0).flex_wrap().items_center().gap(8.0)
        .child(row().grow(1.0).items_baseline().gap(12.0).child(t(title, inter(21.0, 600.0), p.text)).child(t(note, BODY, p.muted)))
}

/// How a server ended that nobody stopped.
#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub code: Option<i32>,
    /// How long ago it was started, such as `12m`.
    pub started: String,
}

impl Crash {
    /// Fits on one line, beside a label that says what it is about.
    pub fn short(&self) -> String {
        format!("Ended by itself{}", self.code.map_or(String::new(), |c| format!(" with code {c}")))
    }

    pub fn full(&self) -> String {
        format!("The server ended by itself{} (started {} ago)", self.code.map_or(String::new(), |c| format!(" with code {c}")), self.started)
    }
}

/// One project as the screens see it.
#[derive(Clone, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    /// Index into `State::cats`.
    pub cat: usize,
    pub path: String,
    pub host: String,
    pub scripts: Vec<(String, String)>,
    pub holds: u32,
    /// Real status has not arrived yet.
    pub checking: bool,
    /// Why the project could not be looked at.
    pub problem: Option<String>,
    pub branch: String,
    pub changed: u32,
    pub ahead: u32,
    pub behind: u32,
    pub port: u16,
    /// Running: by UanOps, or something else holding its port.
    pub on: bool,
    /// UanOps started the running server, so it can stop it.
    pub ours: bool,
    /// Running, but its port is not open yet.
    pub starting: bool,
    /// Running for a while and its port never opened.
    pub silent: bool,
    /// The build is served, not the dev server.
    pub production: bool,
    /// How it ended, when nobody stopped it.
    pub crashed: Option<Crash>,
    /// The registered project; none for sample data.
    pub project: Option<uanops_core::registry::Project>,
    pub up: String,
    pub up_ms: u64,
    pub mem: u32,
    pub pid: u32,
    pub critical: u32,
    /// The other vulnerable packages.
    pub high: u32,
    /// Packages to update, for whatever reason, without the ones on hold.
    pub updates: u32,
    /// Names of the packages with a critical or high vulnerability.
    pub risky: Vec<String>,
    /// Why the last scan is missing or incomplete.
    pub scan_problem: Option<String>,
}

type Row = (&'static str, usize, &'static str, bool, u16, &'static str, u32, u32, u32, u32);

/// The invented fleet and its categories.
pub fn sample() -> (Vec<App>, Vec<String>) {
    let app = |&(name, cat, branch, dirty, port, up, mem, critical, high, updates): &Row| App {
        id: name.into(), name: name.into(), cat, branch: branch.into(), changed: if dirty { 4 } else { 0 }, port, on: !up.is_empty(),
        up: up.into(), mem, critical, high, updates, host: "local".into(), path: format!("/home/me/Projects/{}", name.to_lowercase().replace(' ', "-")),
        scripts: vec![("dev".into(), "pnpm dev".into()), ("build".into(), "pnpm build".into())], ..App::default()
    };
    (SAMPLE.iter().map(app).collect(), SAMPLE_CATS.map(String::from).to_vec())
}

/// Name, category, branch, edited, port, uptime, memory, critical, high or moderate, updates.
/// Invented projects whose totals match a real fleet: 34 projects, 577 updates, 5 critical, 42 high or moderate.
#[rustfmt::skip]
const SAMPLE: [Row; 34] = [
    ("Ledgerline", 0, "main", false, 3000, "6d 4h", 412, 0, 0, 13),
    ("Tidepool", 0, "main", true, 3001, "2h 10m", 688, 2, 5, 22),
    ("Quillstack Editor", 0, "editor-v2", true, 3002, "41m", 530, 0, 0, 11),
    ("Parcelport", 0, "main", false, 3003, "", 0, 0, 0, 29),
    ("Fieldnotes", 0, "main", false, 3004, "", 0, 0, 3, 21),
    ("Switchyard Console", 0, "dev", false, 3005, "", 0, 0, 0, 23),
    ("Copperline Docs", 0, "main", false, 3006, "", 0, 0, 0, 10),
    ("Northgate Dental", 1, "main", false, 3010, "", 0, 0, 0, 8),
    ("Alder and Rowe Legal", 1, "main", false, 3011, "", 0, 0, 0, 7),
    ("Brightwater Intake", 1, "intake-form", true, 3012, "", 0, 0, 0, 6),
    ("Corvid Air Charters", 1, "main", false, 3013, "", 0, 2, 4, 25),
    ("Granary Market", 1, "redesign", false, 3014, "", 0, 0, 4, 28),
    ("Timesheets", 2, "main", false, 3020, "6d 4h", 210, 0, 0, 18),
    ("Staff Handbook", 2, "main", false, 3021, "", 0, 0, 0, 7),
    ("Status Page", 2, "main", false, 3022, "", 0, 0, 0, 0),
    ("Invoicer", 2, "main", true, 3023, "", 0, 0, 1, 14),
    ("Asset Desk", 2, "main", false, 3024, "", 0, 0, 2, 25),
    ("Onboarding Portal", 2, "main", false, 3025, "", 0, 0, 0, 23),
    ("Vault Admin", 2, "main", false, 3026, "", 0, 0, 0, 19),
    ("Weeknight Recipes", 3, "main", false, 3030, "", 0, 1, 6, 27),
    ("Trailhead Maps", 3, "maps", true, 3031, "", 0, 0, 0, 12),
    ("Birdlog", 3, "main", false, 3032, "", 0, 0, 0, 12),
    ("Synthbox", 3, "main", false, 3033, "", 0, 0, 5, 21),
    ("Paperboy Reader", 3, "main", false, 3034, "", 0, 0, 3, 15),
    ("Chessclock", 3, "main", false, 3035, "", 0, 0, 0, 8),
    ("Homelab Wiki", 3, "main", false, 3036, "", 0, 0, 3, 29),
    ("Portfolio", 3, "main", false, 3037, "", 0, 0, 0, 12),
    ("Shortwave Radio Club", 3, "main", false, 3038, "", 0, 0, 0, 15),
    ("Family Tree (private)", 3, "main", false, 3039, "", 0, 0, 0, 14),
    ("Garden Planner", 3, "main", false, 3040, "", 0, 0, 0, 13),
    ("Vinyl Catalogue", 3, "main", false, 3041, "", 0, 0, 0, 16),
    ("Marathon Log", 3, "main", false, 3042, "", 0, 0, 0, 15),
    ("Film Diary", 3, "main", false, 3043, "", 0, 0, 2, 26),
    ("Harbour Webcam", 3, "main", false, 3044, "", 0, 0, 4, 33),
];

impl App {
    fn fix(&self) -> u32 {
        self.critical + self.high
    }
    fn risk(&self) -> String {
        if self.critical > 0 { format!("{} critical", self.critical) } else { format!("{} to fix", self.high) }
    }
    fn risk_color(&self, p: &Pal) -> Color {
        if self.critical > 0 { p.bad } else { p.warn }
    }
}

fn dot(on: bool, p: &Pal) -> El {
    let d = el().size(7.0, 7.0).radius(3.5);
    if on { d.fill(p.good) } else { d.border(1.0, p.muted) }
}

/// Turns while something is under way. Always beside words that say what: with reduced motion it stands still.
fn spinner(p: &Pal) -> El {
    const SIZE: f32 = 12.0;
    let arc = (0..=20).map(|i| {
        let a = i as f32 / 20.0 * std::f32::consts::TAU * 0.72;
        [SIZE / 2.0 + a.cos() * 4.8, SIZE / 2.0 + a.sin() * 4.8]
    });
    canvas(Shape::new().stroke_with(arc.collect::<Vec<_>>(), false, 1.7, LineCap::Round, p.muted)).key("spinner").size(SIZE, SIZE).looping(LoopSpec::rotation(0.9))
}

/// A small button, for in a row or below a text.
fn link(key: String, label: &str, p: &Pal) -> El {
    small(key, label, p.text, p)
}
/// The look of a small button for the end of a row that is pressed as a whole.
fn small_look(label: &str, p: &Pal) -> El {
    row().h(24.0).px(8.0).center().radius(5.0).border(1.0, edge(p)).child(t(label, inter(13.0, 600.0), p.text))
}
fn small(key: String, label: &str, color: Color, p: &Pal) -> El {
    tip(lively(row().key(key.clone()).h(24.0).px(8.0).center().radius(5.0).border(1.0, edge(p)).hover_border(p.muted))
        .focusable(true).role("button").label(label.to_string()).child(t(label, inter(13.0, 600.0), color)), &key)
}

/// A filter with how many it leaves; one of a row is on.
fn pill(key: String, label: &str, n: usize, on: bool, p: &Pal) -> El {
    choice(key, label, Some(n), on, p)
}
/// One of several views, and how much is in it if that says something.
fn choice(key: String, label: &str, n: Option<usize>, on: bool, p: &Pal) -> El {
    lively(row().key(key).h(26.0).px(11.0).gap(6.0).center().radius(13.0).fill(if on { p.tint } else { p.surface }).border(1.0, edge(p))).focusable(true).role("button").label(label.to_string())
        .child(t(label, inter(13.0, 500.0), p.text)).children(n.map(|n| t(n.to_string(), SMALL, p.muted)))
}
fn search(key: &'static str, label: &'static str, hint: &str, edit: &TextEdit, get: fn(&mut State) -> &mut TextEdit, p: &Pal) -> El {
    row().w(240.0).h(30.0).px(10.0).items_center().radius(6.0).fill(p.surface).border(1.0, p.line)
        .child(text_input(edit, BODY).key(key).label(label).color(p.text).placeholder(hint, p.muted).single_line().w(0.0).grow(1.0).shrink().on_edit(get))
}

/// A bordered panel with a one-line title.
fn panel(title: &str, note: &str, p: &Pal) -> El {
    panel_with(title, note, None, p)
}
/// With something to press at the end of its title.
fn panel_with(title: &str, note: &str, end: impl IntoIterator<Item = El>, p: &Pal) -> El {
    col().radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(36.0).px(14.0).gap(10.0).items_center().child(tip(row().child(t(title, STRONG, p.text)), &format!("panel {title}"))).child(el().grow(1.0)).child(t(note, SMALL, p.muted).shrink().truncate()).children(end))
}

// ---------------------------------------------------------------- Dashboard

fn dashboard(s: &State, p: &Pal) -> El {
    col().px(20.0).py(18.0).gap(12.0)
        .child(header("Dashboard", "Tuesday 22 December", p)
            .child(secondary("add", "Add project", p)).child(primary("scan", "Scan all")))
        .child(totals(s, p)).child(fleet(s, p, "Filled dot is running. Plain numbers are updates waiting.", |x, p| {
            if x.fix() > 0 { (x.risk(), x.risk_color(p)) } else if x.updates > 0 { (x.updates.to_string(), p.muted) } else { ("Current".into(), p.muted) }
        }))
        .child(row().gap(12.0).child(attention(p).grow(1.0).shrink()).child(running(s, p).w(470.0)))
        .child(row().grow(1.0).min_h(0.0).gap(12.0).child(machine(p).w(270.0)).child(sizes(p).w(270.0))
            .child(weekly(s, "Patches applied", &WEEKS.map(|(w, n)| (w.to_string(), n)), p).w(300.0)).child(activity(p).grow(1.0).shrink()))
}

/// The five numbers that decide whether today needs work. Each opens the screen behind it.
fn totals(s: &State, p: &Pal) -> El {
    let apps = &s.apps;
    let on = apps.iter().filter(|x| x.on).count();
    let mem: u32 = apps.iter().map(|x| x.mem).sum();
    let (crit, high) = apps.iter().fold((0, 0), |n, x| (n.0 + x.critical, n.1 + x.high));
    let updates: u32 = apps.iter().map(|x| x.updates).sum();
    let behind = apps.iter().filter(|x| x.updates > 0).count();
    numbers(vec![
        (format!("{on} of {}", apps.len()), "running", format!("{:.1} GB of memory", mem as f32 / 1024.0), p.text, go_to(1)),
        (format!("{}", crit + high), "vulnerabilities", format!("{crit} critical, {high} high or moderate"), p.bad, go_to(3)),
        (format!("{updates}"), "updates", format!("In {behind} projects, 18 on hold"), p.text, go_to(2)),
        ("204".into(), "stale overrides", "Of 208 pinned versions".into(), p.warn, go_to(3)),
        ("12 min".into(), "since last scan", "All 34 projects reached".into(), p.text, go_to(1)),
    ], p)
}

/// For the sample screens.
pub fn show_only(s: &mut State, what: &str, all: &[usize]) {
    live::show_only(what, all)(s)
}

type Go = Box<dyn Fn(&mut State)>;
fn go_to(page: usize) -> Go {
    Box::new(move |s: &mut State| to_page(s, page))
}
/// A page as a whole: with every project, and nothing selected that has to do with where one was before.
fn to_page(s: &mut State, page: usize) {
    s.page = page;
    match page {
        1 => s.only = None,
        PATCHES => s.package = None,
        SECURITY => s.problem = None,
        _ => {}
    }
}
/// A strip of headline numbers: value, what it counts, detail, colour, and where it leads.
fn numbers(items: Vec<(String, &str, String, Color, Go)>, p: &Pal) -> El {
    let mut strip = row();
    let mut lines = col().radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0);
    // Half as many beside each other in a narrow window.
    let most = if table::narrow() || table::room(40.0) / (items.len() as f32) < 145.0 { items.len().div_ceil(2) } else { items.len() };
    for (i, (n, what, sub, color, go)) in items.into_iter().enumerate() {
        if i > 0 && i % most == 0 {
            lines = lines.child(std::mem::replace(&mut strip, row().border_sides([1.0, 0.0, 0.0, 0.0], p.line)));
        }
        strip = strip.child(col().key(format!("total-{}", what.replace(' ', "-"))).w(0.0).grow(1.0).px(14.0).py(12.0).gap(3.0)
            .border_sides([0.0, 0.0, 0.0, if i % most > 0 { 1.0 } else { 0.0 }], p.line).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(format!("{n} {what}")).on_press(go)
            .child(row().items_baseline().gap(7.0).child(t(n, inter(23.0, 600.0), color)).child(t(what, inter(13.5, 500.0), p.text)))
            .child(t(sub, SMALL, p.muted)));
    }
    lines.child(strip)
}

/// Every project, always in the same place, so a change stands out by position.
/// `state` gives the word or number at the end of a cell; muted means nothing needs doing.
fn fleet(s: &State, p: &Pal, note: &str, state: impl Fn(&App, &Pal) -> (String, Color)) -> El {
    let cell = |i: usize| {
        let x = &s.apps[i];
        let (what, color) = state(x, p);
        let loud = color != p.muted;
        row().key(format!("cell-{i}")).h(27.0).px(14.0).gap(8.0).items_center().hover(p.muted.alpha(0.10))
            .focusable(true).role("button").label(x.name.clone())
            .on_press(live::open(i, 0))
            .child(dot(x.on, p))
            .child(t(x.name.clone(), inter(13.0, if loud || x.on { 600.0 } else { 400.0 }), p.text).grow(1.0).shrink().truncate())
            .children(s.scanning_now.contains(&x.id).then(|| spinner(p)))
            .child(t(what, inter(12.5, if loud { 600.0 } else { 400.0 }), color))
    };
    // Names need some room: fewer beside each other in a narrow window.
    let most = if table::narrow() { 3 } else { usize::MAX };
    let mut lines: Vec<El> = Vec::new();
    for (n, (title, cells)) in columns(&s.apps, &s.cats).into_iter().enumerate() {
        if n % most == 0 {
            lines.push(row().pb(8.0));
        }
        let n = n % most;
        let body = lines.pop().unwrap();
        lines.push(body.child(col().w(0.0).grow(1.0).border_sides([0.0, 0.0, 0.0, if n > 0 { 1.0 } else { 0.0 }], p.line)
            .child(row().h(24.0).px(14.0).items_center().child(t(title, SMALL, p.muted)))
            .children(cells.into_iter().map(cell))));
    }
    // Those in the last line are as wide as the others.
    let left = columns(&s.apps, &s.cats).len() % most;
    if most == 3 && lines.len() > 1 && left > 0 {
        let last = lines.pop().unwrap();
        lines.push(last.children((left..most).map(|_| col().w(0.0).grow(1.0))));
    }
    panel("All projects", note, p).children(lines)
}

/// One column per category, with long ones continued in the next so the panel stays short and fits five columns.
fn columns(apps: &[App], cats: &[String]) -> Vec<(String, Vec<usize>)> {
    let groups: Vec<Vec<usize>> = (0..cats.len()).map(|c| (0..apps.len()).filter(|&i| apps[i].cat == c).collect()).collect();
    let longest = groups.iter().map(Vec::len).max().unwrap_or(0).max(8);
    let rows = (8..longest).find(|r| groups.iter().map(|g| g.len().div_ceil(*r)).sum::<usize>() <= 5).unwrap_or(longest);
    let mut out = Vec::new();
    for (name, g) in cats.iter().zip(&groups) {
        for (n, part) in g.chunks(rows).enumerate() {
            out.push((if n == 0 { format!("{name} {}", g.len()) } else { String::new() }, part.to_vec()));
        }
    }
    out
}

fn attention(p: &Pal) -> El {
    let jobs = [
        ("Critical", p.bad, "Update next in Tidepool and 2 more", "Fixes all 5 critical vulnerabilities", "Review", 2usize),
        ("Unfinished", p.warn, "Commit Invoicer", "Patched Friday, lockfile not committed", "Commit", 1),
        ("Clean up", p.warn, "Remove 204 stale overrides", "They no longer change what gets installed", "Review", 3),
        ("Decide", p.warn, "Asset Desk", "1 vulnerability has no fixed version yet", "Decide", 3),
        ("Routine", p.muted, "Take 302 patch-level updates", "In 33 projects, no breaking changes expected", "Review", 2),
    ];
    let mut out = panel("Needs attention", "Most urgent first", p);
    for (i, (state, color, what, why, act, page)) in jobs.into_iter().enumerate() {
        out = out.child(row().h(36.0).px(14.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(row().w(82.0).child(chip(state.into(), color)))
            .child(t(what, inter(13.5, 500.0), p.text).w(236.0).truncate())
            .child(t(why, inter(13.0, 400.0), p.muted).grow(1.0).shrink().truncate())
            .child(link(format!("att-{i}"), act, p).on_press(move |s: &mut State| s.page = page)));
    }
    out
}

fn running(s: &State, p: &Pal) -> El {
    let mut out = panel("Running now", "Port, uptime, memory", p);
    for (i, x) in s.apps.iter().enumerate().filter(|(_, x)| x.on) {
        out = out.child(row().h(36.0).px(14.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(dot(true, p)).child(t(x.name.clone(), inter(13.5, 500.0), p.text).grow(1.0).shrink().truncate())
            .child(right(40.0, t(x.port.to_string(), BODY, p.muted))).child(right(56.0, t(x.up.clone(), BODY, p.muted)))
            .child(right(58.0, t(format!("{} MB", x.mem), BODY, p.muted))).child(el().w(4.0))
            .child(link(format!("run-open-{i}"), "Open", p)).child(link(format!("run-stop-{i}"), "Stop", p)));
    }
    out
}

/// A bar on a quiet track. Neutral on purpose: lime is reserved for actions.
fn bar_line(label: &str, value: String, frac: f32, p: &Pal) -> El {
    let frac = frac.clamp(0.02, 1.0);
    col().gap(6.0)
        .child(row().child(t(label, inter(13.0, 400.0), p.muted).grow(1.0)).child(t(value, inter(13.0, 500.0), p.text)))
        .child(row().h(5.0).radius(2.5).fill(p.line)
            .child(el().w(0.0).grow(frac).h(5.0).radius(2.5).fill(p.muted)).child(el().w(0.0).grow(1.0 - frac)))
}
/// Up to a handful of amounts: what, how much, and which part of the whole.
fn bars(title: &str, note: &str, rows: Vec<(&str, String, f32)>, p: &Pal) -> El {
    panel(title, note, p).child(col().px(14.0).pt(2.0).pb(14.0).gap(14.0).children(rows.into_iter().map(|(name, value, frac)| bar_line(name, value, frac, p))))
}

fn machine(p: &Pal) -> El {
    bars("This machine", "", vec![("Processor", "8%".into(), 0.08), ("Memory", "3.4 of 15.3 GB".into(), 0.22), ("Disk", "214 of 1,007 GB".into(), 0.21)], p)
}

fn sizes(p: &Pal) -> El {
    bars("Updates by size", "577 in all", [("Patch", 302u32), ("Minor", 214), ("Major, may break", 61)].map(|(name, n)| (name, n.to_string(), n as f32 / 302.0)).into(), p)
}

const WEEKS: [(&str, u32); 12] = [("5 Oct", 38), ("12 Oct", 71), ("19 Oct", 22), ("26 Oct", 45), ("2 Nov", 18), ("9 Nov", 52),
    ("16 Nov", 64), ("23 Nov", 9), ("30 Nov", 31), ("7 Dec", 83), ("14 Dec", 27), ("21 Dec", 4)];

/// One bar a week, by the day it begins with. The newest is last.
fn weekly(s: &State, title: &str, weeks: &[(String, u32)], p: &Pal) -> El {
    const H: f32 = 78.0;
    let note = match s.week.and_then(|i| weeks.get(i)) {
        Some((week, n)) => format!("Week of {week}: {n}"),
        None => format!("{} weeks", weeks.len()),
    };
    let most = weeks.iter().map(|w| w.1).max().unwrap_or(0);
    let busiest = weeks.iter().rposition(|w| w.1 == most && most > 0);
    let mut chart = row().gap(2.0).h(H + 16.0).items_end();
    for (i, (week, n)) in weeks.iter().enumerate() {
        // The busiest week carries the only printed value; the rest answer on hover.
        let mut column = col().key(format!("week-{i}")).w(0.0).grow(1.0).h_full().justify_end().items_center().label(format!("Week of {week}: {n}"))
            .on_hover_change(move |s: &mut State, on: bool, _| {
                if on { s.week = Some(i) } else if s.week == Some(i) { s.week = None }
            });
        if busiest == Some(i) {
            column = column.child(t(n.to_string(), inter(11.5, 500.0), p.text));
        }
        if *n > 0 {
            column = column.child(el().size(14.0, (*n as f32 / most as f32 * H).max(3.0)).radius(3.0).fill(if s.week == Some(i) { p.text } else { p.muted }));
        }
        chart = chart.child(column);
    }
    let ends = |i: usize| t(weeks.get(i).map_or("", |w| w.0.as_str()), inter(11.5, 400.0), p.muted);
    panel(title, &note, p).child(col().px(14.0).pb(12.0).child(chart)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(row().pt(5.0).child(ends(0).grow(1.0)).child(ends(weeks.len().saturating_sub(1)))))
}

fn activity(p: &Pal) -> El {
    let mut body = col().px(14.0).pt(1.0).gap(9.0);
    for (when, what, color) in [
        ("1:48 PM", "Scan finished, 3 new vulnerabilities", p.text),
        ("1:06 PM", "Quillstack Editor started", p.text),
        ("11:38 AM", "Tidepool restarted after a crash", p.bad),
        ("Yesterday", "Birdlog patched, 4 packages", p.text),
        ("Friday", "Invoicer patched, not committed", p.warn),
    ] {
        body = body.child(row().gap(10.0).child(t(when, inter(13.0, 400.0), p.muted).w(64.0))
            .child(t(what, inter(13.0, 400.0), color).grow(1.0).shrink().truncate()));
    }
    panel("Recent activity", "", p).child(body)
}

// ---------------------------------------------------------------- Projects

/// Category chips; `State::filter` is 0 for all, else the category plus one.
fn filters(s: &State, p: &Pal) -> El {
    let mut out = row().gap(6.0);
    if let Some((what, ids)) = &s.only {
        let n = s.apps.iter().filter(|x| ids.contains(&x.id)).count();
        out = out.child(row().key("filter-only").h(26.0).px(11.0).gap(6.0).center().radius(13.0).fill(p.tint).border(1.0, edge(p))
            .child(t(what.clone(), inter(13.0, 500.0), p.text)).child(t(n.to_string(), SMALL, p.muted)));
    }
    for k in 0..=s.cats.len() {
        let name = if k == 0 { "All" } else { s.cats[k - 1].as_str() };
        let count = s.apps.iter().filter(|x| k == 0 || x.cat + 1 == k).count();
        out = out.child(lively(row().key(format!("filter-{k}"))).h(26.0).px(11.0).gap(6.0).center().radius(13.0)
            .fill(if s.only.is_none() && s.filter == k { p.tint } else { p.surface }).border(1.0, edge(p)).focusable(true).role("button").label(name.to_string())
            .on_press(move |s: &mut State| {
                (s.filter, s.only) = (k, None);
                // The project beside the list is one of the list.
                if !s.apps.get(s.sel).is_some_and(|x| live::listed(s, x)) {
                    s.sel = s.apps.iter().position(|x| live::listed(s, x)).unwrap_or(s.sel);
                }
            })
            .child(t(name, inter(13.0, 500.0), p.text)).child(t(count.to_string(), SMALL, p.muted)));
    }
    out.children(archive::number(s).map(|n| pill("filter-archived".into(), "Archived", n, s.only.is_none() && s.filter == archive::FILTER, p).on_press(archive::show)))
}

fn projects(s: &State, p: &Pal) -> El {
    let apps = &s.apps;
    const W: [f32; 8] = [170.0, 80.0, 140.0, 40.0, 60.0, 60.0, 58.0, 92.0];
    let h = |s: &str, w: f32| t(s, SMALL, p.muted).w(w);
    let hr = |s: &str, w: f32| right(w, t(s, SMALL, p.muted));
    let head = row().h(30.0).px(14.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(h("Project", W[0])).child(h("Status", W[1])).child(h("Branch", W[2])).child(hr("Port", W[3]))
        .child(hr("Uptime", W[4])).child(hr("Memory", W[5])).child(hr("Updates", W[6])).child(el().w(6.0)).child(h("Security", W[7]));
    let mut order: Vec<usize> = (0..apps.len()).filter(|&i| s.filter == 0 || apps[i].cat + 1 == s.filter).collect();
    order.sort_by_key(|&i| {
        let x = &apps[i];
        (std::cmp::Reverse((x.critical, x.high)), !x.on, std::cmp::Reverse(x.updates))
    });
    let mut rows = col();
    for i in order {
        let x = &apps[i];
        let mut branch = row().w(W[2]).gap(6.0).child(t(x.branch.clone(), BODY, p.muted));
        if x.changed > 0 {
            branch = branch.child(t("edited", BODY, p.warn));
        }
        let num = |v: String, w: f32| right(w, t(v, BODY, p.muted));
        rows = rows.child(row().key(format!("proj-{i}")).h(28.0).px(14.0).gap(12.0).items_center()
            .fill(if s.sel == i { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("button").label(x.name.clone()).on_press(move |s: &mut State| s.sel = i)
            .child(t(x.name.clone(), STRONG, p.text).w(W[0]).truncate())
            .child(row().w(W[1]).items_center().gap(7.0).child(dot(x.on, p))
                .child(t(if x.on { "Running" } else { "Stopped" }, BODY, if x.on { p.text } else { p.muted })))
            .child(branch).child(num(x.port.to_string(), W[3])).child(num(x.up.clone(), W[4]))
            .child(num(if x.on { format!("{} MB", x.mem) } else { String::new() }, W[5]))
            .child(num(if x.updates > 0 { x.updates.to_string() } else { String::new() }, W[6])).child(el().w(6.0))
            .child(if x.fix() > 0 { t(x.risk(), STRONG, x.risk_color(p)) } else { t("Clear", BODY, p.muted) }.w(W[7])));
    }
    let table = col().grow(1.0).min_h(0.0).radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0).child(head)
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0)
        .child(header("Projects", "4 of 34 running", p).child(secondary("add", "Add project", p)).child(primary("scan", "Scan all")))
        .child(filters(s, p)).child(table);
    row().child(main).child(drawer(s, p))
}

fn facts(p: &Pal, items: Vec<(&str, String, Color)>) -> El {
    let mut out = col();
    for (k, v, color) in items {
        out = out.child(row().h(29.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
            .child(t(k, BODY, p.muted).grow(1.0)).child(t(v, inter(13.5, 500.0), color)));
    }
    out
}

fn drawer(s: &State, p: &Pal) -> El {
    let f = &s.apps[s.sel];
    let actions = if f.on {
        row().gap(8.0).child(primary("open", "Open")).child(secondary("restart", "Restart", p)).child(secondary("stop", "Stop", p))
    } else {
        row().gap(8.0).child(primary("start", "Start")).child(secondary("logs", "Logs", p))
    };
    let changes = if f.changed > 0 { ("Changes", "Uncommitted".to_string(), p.warn) } else { ("Changes", "None".into(), p.text) };
    let vulns = if f.fix() > 0 { ("Vulnerabilities", f.risk(), f.risk_color(p)) } else { ("Vulnerabilities", "None".into(), p.text) };
    let output = if f.on {
        vec!["Ready in 1.9 s", "Compiled / in 640 ms", "GET / 200 in 48 ms", "GET /api/items 200 in 12 ms"]
    } else {
        vec!["Stopped by you yesterday"]
    };
    col().w(276.0).h_full().px(20.0).py(18.0).gap(18.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(col().gap(3.0).child(t(f.name.clone(), inter(19.0, 600.0), p.text))
            .child(t(if f.on { format!("Running on port {}", f.port) } else { "Stopped".into() }, BODY, if f.on { p.good } else { p.muted })))
        .child(actions)
        .child(secondary("details", "All details", p).on_press(|s: &mut State| { s.tab = 0; s.page = DETAIL; }))
        .child(facts(p, vec![("Category", s.cats[f.cat].clone(), p.text), ("Branch", f.branch.clone(), p.text), changes,
            ("Uptime", if f.on { f.up.clone() } else { "None".into() }, p.text),
            ("Updates", if f.updates > 0 { f.updates.to_string() } else { "None".into() }, p.text), vulns]))
        .child(col().gap(8.0).child(t("Latest output", SMALL, p.muted))
            .child(col().px(12.0).py(10.0).gap(6.0).radius(6.0).fill(p.page).border(1.0, p.line)
                .children(output.into_iter().map(|l| t(l, inter(12.5, 400.0), p.text)))))
}

// ---------------------------------------------------------------- Patches

/// One package, updated everywhere it is behind.
struct Pack { name: &'static str, to: &'static str, projects: u32, fixes: &'static str, size: &'static str }
#[rustfmt::skip]
const PACKS: [Pack; 18] = [
    Pack { name: "next", to: "16.5.2", projects: 3, fixes: "5 critical", size: "Minor" },
    Pack { name: "parse5", to: "8.1.1", projects: 7, fixes: "9 high", size: "Major" },
    Pack { name: "hono", to: "4.9.9", projects: 6, fixes: "6 high", size: "Patch" },
    Pack { name: "semver", to: "7.8.6", projects: 11, fixes: "14 moderate", size: "Patch" },
    Pack { name: "vite", to: "7.3.8", projects: 8, fixes: "12 moderate", size: "Patch" },
    Pack { name: "@types/node", to: "26.6.11", projects: 31, fixes: "", size: "Patch" },
    Pack { name: "@types/react", to: "19.3.3", projects: 30, fixes: "", size: "Patch" },
    Pack { name: "react", to: "19.3.1", projects: 28, fixes: "", size: "Patch" },
    Pack { name: "react-dom", to: "19.3.1", projects: 28, fixes: "", size: "Patch" },
    Pack { name: "tailwindcss", to: "4.3.5", projects: 26, fixes: "", size: "Minor" },
    Pack { name: "lucide-react", to: "1.56.0", projects: 24, fixes: "", size: "Minor" },
    Pack { name: "typescript", to: "6.0.1", projects: 22, fixes: "", size: "Major" },
    Pack { name: "@biomejs/biome", to: "2.6.7", projects: 15, fixes: "", size: "Patch" },
    Pack { name: "zod", to: "4.6.7", projects: 14, fixes: "", size: "Patch" },
    Pack { name: "tailwind-merge", to: "3.6.0", projects: 13, fixes: "", size: "Minor" },
    Pack { name: "clsx", to: "2.2.0", projects: 12, fixes: "", size: "Minor" },
    Pack { name: "react-hook-form", to: "7.90.0", projects: 9, fixes: "", size: "Minor" },
    Pack { name: "sharp", to: "0.34.5", projects: 7, fixes: "", size: "Patch" },
];

fn patches(s: &State, p: &Pal) -> El {
    const W: [f32; 6] = [22.0, 190.0, 100.0, 170.0, 80.0, 120.0];
    let h = |s: &str, w: f32| t(s, SMALL, p.muted).w(w);
    let mut table = col().radius(8.0).fill(p.surface).border(1.0, p.line).border_layout().clip_rounded(8.0)
        .child(row().h(30.0).px(14.0).gap(14.0).items_center()
            .child(el().w(W[0])).child(h("Package", W[1])).child(h("Update to", W[2])).child(h("Projects behind", W[3]))
            .child(h("Size", W[4])).child(h("Fixes", W[5])));
    for (i, x) in PACKS.iter().enumerate() {
        if i == 0 || i == 5 {
            table = table.child(row().h(30.0).px(14.0).items_center().fill(p.page).border_sides([1.0, 0.0, 1.0, 0.0], p.line)
                .child(t(if i == 0 { "Fixes a vulnerability" } else { "Routine updates" }, STRONG, p.text)));
        }
        let on = s.picked & (1 << i) != 0;
        let tick = Shape::new().stroke_with(vec![[4.0, 8.2], [6.8, 11.0], [12.0, 5.2]], false, 1.8, LineCap::Round, ink());
        let mut check = el().size(16.0, 16.0).radius(4.0);
        check = if on { check.fill(lime()).child(canvas(tick).size(16.0, 16.0).absolute(0.0, 0.0)) } else { check.border(1.0, p.muted) };
        let fixes = if x.fixes.is_empty() { t("", BODY, p.muted) } else { chip(x.fixes.into(), if x.fixes.contains("moderate") { p.warn } else { p.bad }) };
        table = table.child(row().key(format!("pack-{i}")).h(31.0).px(14.0).gap(14.0).items_center()
            .fill(if on { p.tint } else { p.surface }).hover(p.muted.alpha(0.14))
            .focusable(true).role("checkbox").checked(on).label(format!("{} in {} projects", x.name, x.projects))
            .on_press(move |s: &mut State| s.picked ^= 1 << i)
            .child(row().w(W[0]).child(check)).child(t(x.name, STRONG, p.text).w(W[1])).child(t(x.to, BODY, p.text).w(W[2]))
            .child(row().w(W[3]).items_center().gap(9.0).child(right(18.0, t(x.projects.to_string(), BODY, p.text)))
                .child(el().size(x.projects as f32 / 34.0 * 130.0, 5.0).radius(2.5).fill(p.muted)))
            .child(t(x.size, BODY, if x.size == "Major" { p.warn } else { p.muted }).w(W[4])).child(fixes));
    }

    let picked: Vec<&Pack> = PACKS.iter().enumerate().filter(|(i, _)| s.picked & (1 << i) != 0).map(|(_, x)| x).collect();
    let total: u32 = picked.iter().map(|x| x.projects).sum();
    let mut plan = col().w(276.0).h_full().px(20.0).py(18.0).gap(16.0).fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.line);
    if picked.is_empty() {
        plan = plan.child(t("Nothing selected", inter(19.0, 600.0), p.text))
            .child(t("Select packages to see what updating them will do.", BODY, p.muted).w(236.0).wrap());
    } else {
        let noun = if picked.len() == 1 { "package" } else { "packages" };
        plan = plan.child(t(format!("{} {noun} selected", picked.len()), inter(19.0, 600.0), p.text))
            .child(facts(p, picked.iter().map(|x| (x.name, format!("{} projects", x.projects), p.text)).collect()));
        if picked.iter().any(|x| x.size == "Major") {
            plan = plan.child(t("Includes a major version, which may need code changes.", BODY, p.warn).w(236.0).wrap());
        }
        plan = plan.child(t("Each project is installed, audited again and checked on disk. Running dev servers restart. Nothing is committed until you say so.", BODY, p.muted).w(236.0).wrap())
            .child(el().grow(1.0)).child(primary("apply", &format!("Apply {total} updates")).h(38.0));
    }
    let main = col().grow(1.0).shrink().h_full().px(20.0).py(18.0).gap(12.0)
        .child(header("Patches", "577 updates in 33 projects", p)
            .child(secondary("byproject", "Group by project", p)).child(secondary("history", "History", p)).child(secondary("rescan", "Scan again", p)))
        .child(table).child(t(format!("Showing {} packages of 148", PACKS.len()), BODY, p.muted));
    row().child(main).child(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_project_gets_one_cell_in_at_most_five_columns() {
        let (mut apps, cats) = sample();
        for extra in [0, 30] {
            apps.extend((0..extra).map(|_| App { cat: 1, ..App::default() }));
            let all = columns(&apps, &cats);
            assert!(all.len() <= 5);
            let mut seen: Vec<usize> = all.into_iter().flat_map(|(_, c)| c).collect();
            seen.sort();
            assert_eq!(seen, (0..apps.len()).collect::<Vec<_>>());
        }
        assert!(columns(&[], &[]).is_empty());
    }
}
