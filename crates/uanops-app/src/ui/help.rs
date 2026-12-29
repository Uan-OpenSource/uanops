//! The manual inside UanOps: the pages of `docs/manual`, which are also read on GitHub.
use super::project::{DEPLOYS, GIT, LINT, PACKAGES, SAFETY};
use super::*;
use rune::{Link, Span, Tx, rich};

macro_rules! pages {
    ($($file:literal, $words:literal;)*) => { &[$(Page { file: $file, words: $words, text: include_str!(concat!("../../../../docs/manual/", $file, ".md")) }),*] };
}
struct Page {
    file: &'static str,
    /// Other words it is looked for by.
    words: &'static str,
    text: &'static str,
}
const PAGES: &[Page] = pages! {
    "start", "begin first add new";
    "install", "download uninstall update remove requirements network privacy checksum";
    "dashboard", "home overview numbers";
    "projects", "server run stop start crash port environment health";
    "updates", "patches packages upgrade commit undo checks major hold";
    "lint", "biome eslint mistakes errors warnings rules code";
    "security", "vulnerabilities cve lite scan override safe chain malware";
    "git", "commit push pull branch stash pull request";
    "deploying", "vercel preview production";
    "dependencies", "packages versions find";
    "housekeeping", "clean tidy disk space cache node_modules branches free";
    "backup", "restore save archive zip tar copy disk";
    "logs", "activity alerts bell";
    "terminal", "shell console";
    "settings", "preferences schedule webhook editor theme";
    "keys", "keyboard shortcuts hotkey tooltips search";
    "commands", "cli script json";
    "assistants", "ai mcp claude agent chat";
    "trouble", "problem error broken fails support";
};

#[derive(Default)]
pub struct Help {
    at: usize,
    find: TextEdit,
    /// Where it was opened from.
    from: usize,
}

impl Page {
    fn title(&self) -> &'static str {
        self.text.lines().next().unwrap_or("").trim_start_matches("# ")
    }
}

/// The page about what is on the screen.
fn about(s: &State) -> &'static str {
    match s.page {
        _ if s.source == Source::Live && s.apps.is_empty() && s.page < TERMINAL => "start",
        ADD => "start",
        0 => "dashboard",
        PATCHES => "updates",
        SECURITY => "security",
        DEPENDENCIES => "dependencies",
        LOGS | NOTICES => "logs",
        TIDY => "housekeeping",
        TERMINAL => "terminal",
        PREFERENCES => "settings",
        DETAIL => match s.tab { GIT => "git", PACKAGES => "updates", LINT => "lint", SAFETY => "security", DEPLOYS => "deploying", _ => "projects" },
        _ => "projects",
    }
}

impl Help {
    pub fn at(&self) -> usize {
        self.at
    }
    pub fn turn(&mut self, at: usize) {
        self.at = at.min(PAGES.len() - 1);
    }
    pub fn title(&self) -> &'static str {
        PAGES[self.at.min(PAGES.len() - 1)].title()
    }
}

/// Opens the manual at the page about this screen, or closes it.
pub fn show(s: &mut State) {
    if s.page == HELP {
        s.page = s.help.from;
    } else {
        turn_to(s, about(s));
    }
}
fn turn_to(s: &mut State, file: &str) {
    let at = PAGES.iter().position(|p| p.file == file).unwrap_or(0);
    let from = if s.page == HELP { s.help.from } else { s.page };
    (s.help, s.page) = (Help { at, from, find: std::mem::take(&mut s.help.find) }, HELP);
}
/// For Ctrl K: the title of each page, and the words it is found by.
pub fn topics() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    PAGES.iter().map(|p| (p.file, p.title(), p.words))
}
pub fn open(s: &mut State, file: &str) {
    s.help.find.clear();
    turn_to(s, file);
}

// ---------------------------------------------------------------- Text

#[derive(Debug, PartialEq)]
enum Block<'a> {
    Head(&'a str),
    Text(String),
    /// A line of a list, with its number or a dot.
    Item(String, String),
    Code(String),
}

/// The pages use only a little of Markdown; a test sees to that.
fn blocks(text: &str) -> Vec<Block<'_>> {
    let (mut out, mut code) = (Vec::new(), None::<String>);
    for l in text.lines().skip(1) {
        if l.starts_with("```") {
            match code.take() {
                Some(c) => out.push(Block::Code(c.trim_end().into())),
                None => code = Some(String::new()),
            }
        } else if let Some(c) = &mut code {
            *c += l;
            c.push('\n');
        } else if let Some(h) = l.strip_prefix("## ") {
            out.push(Block::Head(h));
        } else if let Some(i) = l.strip_prefix("- ") {
            out.push(Block::Item("•".into(), i.into()));
        } else if let Some((n, i)) = l.split_once(". ").filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            out.push(Block::Item(format!("{n}."), i.into()));
        } else if !l.trim().is_empty() {
            out.push(Block::Text(l.into()));
        }
    }
    out
}

/// The text without its marks, what is bold or code in it, and the links with where they lead.
type Marked = (String, Vec<(std::ops::Range<usize>, char)>, Vec<(std::ops::Range<usize>, String)>);
fn inline(raw: &str) -> Marked {
    let (mut out, mut marks, mut links) = (String::new(), Vec::new(), Vec::new());
    let mut rest = raw;
    while let Some(at) = rest.find(['*', '`', '[']) {
        out += &rest[..at];
        rest = &rest[at..];
        let begin = out.len();
        let taken = if let Some((inside, after)) = rest.strip_prefix("**").and_then(|r| r.split_once("**")) {
            out += inside;
            marks.push((begin..out.len(), '*'));
            Some(after)
        } else if let Some((inside, after)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')) {
            out += inside;
            marks.push((begin..out.len(), '`'));
            Some(after)
        } else if let Some((name, (to, after))) = rest.strip_prefix('[').and_then(|r| r.split_once("](")).and_then(|(n, r)| Some((n, r.split_once(')')?))) {
            out += name;
            links.push((begin..out.len(), to.trim_end_matches(".md").to_string()));
            Some(after)
        } else {
            None
        };
        rest = taken.unwrap_or_else(|| {
            out += &rest[..1];
            &rest[1..]
        });
    }
    (out + rest, marks, links)
}

fn prose(raw: &str, p: &Pal) -> El {
    let (text, marks, links) = inline(raw);
    let mut spans: Vec<Span> = marks.iter().map(|(r, kind)| {
        let span = Span::new(r.start, r.end);
        if *kind == '*' { span.weight(600.0) } else { Span { mono: true, size: Some(13.0), bg: Some(p.muted.alpha(0.16)), bg_pad: 1.5, ..span } }
    }).collect();
    spans.extend(links.iter().map(|(r, _)| Span { underline: Some(p.muted), ..Span::new(r.start, r.end).weight(600.0) }));
    let mut e = rich(text, spans).font(inter(14.5, 400.0).lh(22.0)).color(p.text);
    for (r, to) in links {
        e = e.link(Link::new(r, to));
    }
    e.wrap().on_link(|s: &mut State, to: &str, _: &mut Tx| turn_to(s, to))
}

// ---------------------------------------------------------------- The screen

/// The parts of the manual that have every word: the page, and the head they are under.
fn found(query: &str) -> Vec<(usize, Option<&'static str>)> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    let mut out = Vec::new();
    for (n, page) in PAGES.iter().enumerate() {
        let has = |text: &str| { let text = text.to_lowercase(); words.iter().all(|w| text.contains(w.as_str())) };
        let mut parts = page.text.split("\n## ");
        let first = parts.next().unwrap_or("");
        if has(&format!("{first} {}", page.words)) {
            out.push((n, None));
        }
        out.extend(parts.filter(|x| has(x)).map(|x| (n, x.lines().next())));
    }
    out
}

pub(super) fn view(s: &State, p: &Pal) -> El {
    let query = s.help.find.text.trim();
    let mut list = col().gap(2.0);
    let entry = |key: String, name: &str, under: Option<&str>, on: bool| col().key(key).px(12.0).py(7.0).gap(1.0).radius(6.0).fill(if on { p.tint } else { p.page }).hover(p.muted.alpha(0.14))
        .focusable(true).role("button").label(name.to_string()).child(t(name, if on { STRONG } else { BODY }, p.text)).children(under.map(|u| t(u.to_string(), SMALL, p.muted)));
    if query.is_empty() {
        for (n, page) in PAGES.iter().enumerate() {
            list = list.child(entry(format!("topic-{n}"), page.title(), None, n == s.help.at).on_press(move |s: &mut State| s.help.at = n));
        }
    } else {
        let all = found(query);
        if all.is_empty() {
            list = list.child(body("Nothing about that. Try one other word.", p.muted).wrap());
        }
        for (n, head) in all {
            let title = PAGES[n].title();
            let at = head.map_or("top".to_string(), |h| format!("head {h}"));
            list = list.child(entry(format!("topic-{n}-{at}"), head.unwrap_or(title), head.map(|_| title), n == s.help.at && head.is_none())
                .on_press(move |s: &mut State, tx: &mut Tx| { s.help.at = n; tx.scroll_key_to(at.clone(), 0.0); }));
        }
    }

    let page = &PAGES[s.help.at.min(PAGES.len() - 1)];
    let mut text = col().w_full().max_w(660.0).gap(10.0).pb(60.0).child(t(page.title(), inter(24.0, 600.0), p.text).key("top"));
    for (n, b) in blocks(page.text).into_iter().enumerate() {
        text = text.child(match b {
            Block::Head(h) => row().key(format!("head {h}")).pt(14.0).child(t(h, inter(17.0, 600.0), p.text)),
            Block::Text(x) => prose(&x, p),
            Block::Item(mark, x) => row().gap(10.0).items_start().child(t(mark, inter(14.5, 400.0).lh(22.0), p.muted).w(18.0)).child(prose(&x, p).w(0.0).grow(1.0).shrink()),
            Block::Code(x) => row().items_start().gap(10.0).px(14.0).py(11.0).radius(8.0).fill(p.surface).border(1.0, p.line)
                .child(t(x.clone(), TextStyle::new(13.0, 400.0).family(Family::Mono).lh(20.0), p.text).selectable(true).w(0.0).grow(1.0))
                .child(copy(&format!("cp-code-{n}"), s, "", "Copy this", p, move |_| x.clone())),
        });
    }
    let last = s.help.at + 1 == PAGES.len();
    text = text.children((!last).then(|| row().pt(18.0).child(link("next-topic".into(), &format!("Next: {}", PAGES[s.help.at + 1].title()), p)
        .on_press(|s: &mut State, tx: &mut Tx| { s.help.at += 1; tx.scroll_key_to("top", 0.0); }))));

    col().px(20.0).py(18.0).gap(14.0)
        .child(header("Help", &format!("{} {}", uanops_core::EDITION, uanops_core::VERSION), p)
            .child(search("find-help", "Find in the manual", "Find in the manual", &s.help.find, |s| &mut s.help.find, p))
            .child(secondary("leave-help", "Close", p).on_press(show)))
        .child(row().grow(1.0).min_h(0.0).gap(28.0).items_stretch()
            .child(col().key("topics").w(230.0).h_full().scroll(ScrollSpec::default()).child(list))
            .child(col().key(format!("manual-{}", s.help.at)).w(0.0).grow(1.0).h_full().scroll(ScrollSpec::default()).child(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_use_only_what_is_shown_and_link_to_what_exists() {
        let index = include_str!("../../../../docs/manual/README.md");
        let there = std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manual")).unwrap().count();
        assert_eq!(there, PAGES.len() + 1, "a page is missing from PAGES");
        for page in PAGES {
            assert!(index.contains(&format!("- [{}]({}.md)", page.title(), page.file)), "{} is not in README.md", page.file);
            assert!(page.text.starts_with("# "), "{}", page.file);
            assert_eq!(page.text.matches("```").count() % 2, 0, "{}", page.file);
            for b in blocks(page.text) {
                let (Block::Text(x) | Block::Item(_, x)) = b else { continue };
                assert!(!x.starts_with(['#', '|', '>', ' ', '*']) || x.starts_with("**"), "{}: {x}", page.file);
                let (text, _, links) = inline(&x);
                assert!(!text.contains(['*', '`', '[', ']']), "{}: {text}", page.file);
                for (_, to) in links {
                    assert!(PAGES.iter().any(|p| p.file == to), "{} links to {to}", page.file);
                }
            }
        }
    }

    #[test]
    fn marks_become_places_in_the_text() {
        let (text, marks, links) = inline("Press **Go**, `a*b` or see [Git](git.md). 2 * 3");
        assert_eq!(text, "Press Go, a*b or see Git. 2 * 3");
        assert_eq!(marks, [(6..8, '*'), (10..13, '`')]);
        assert_eq!(links, [(21..24, "git".to_string())]);
    }

    #[test]
    fn help_opens_at_what_is_on_the_screen_and_goes_back() {
        let mut s = State { source: Source::Live, apps: vec![App::default()], page: DETAIL, tab: SAFETY, ..State::default() };
        show(&mut s);
        assert_eq!((s.page, PAGES[s.help.at].file), (HELP, "security"));
        turn_to(&mut s, "git");
        show(&mut s);
        assert_eq!((s.page, s.tab), (DETAIL, SAFETY));
        assert!(found("safe chain").iter().any(|(n, head)| PAGES[*n].file == "security" && *head == Some("Safe Chain")));
        assert!(found("zzzz").is_empty());
    }
}
