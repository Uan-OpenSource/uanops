//! Opens a site's main pages before and after an update. Types and a build can pass while a page is broken; this looks at
//! what a visitor would see. Only what is new counts: a site can have had errors for years.
use crate::host::files::{Files, ask, remove, write};
use crate::host::{Cancel, End, Host, Run};
use crate::hosts::Hosts;
use crate::registry::{HostId, Project};
use crate::status::{GRACE, dev_server};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NAME: &str = "Pages";
/// What stands for its command where checks are listed.
pub const MARK: &str = "uanops pages";
pub const DOES: &str = "Starts the project and opens up to 8 of its pages in a hidden browser";
const MOST: usize = 8;
const START: Duration = Duration::from_secs(90);
const VISIT: Duration = Duration::from_secs(300);
/// Tools whose dev server shows a site.
const SITES: [&str; 11] = ["next", "vite", "astro", "nuxt", "nuxi", "remix", "react-router", "gatsby", "webpack", "svelte-kit", "vinxi"];
/// Next.js writes these for itself, and a check should leave nothing behind. A person may be editing them too: see [`by_next`].
const ITS_OWN: [&str; 4] = ["next-env.d.ts", "tsconfig.json", "AGENTS.md", "CLAUDE.md"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub path: String,
    pub status: Option<u16>,
    /// Why it did not open at all.
    #[serde(default)]
    pub error: Option<String>,
    pub problems: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// None: no browser there, so it is only known whether the pages answer.
    pub browser: Option<String>,
    /// Why the browser that is there was not used.
    #[serde(default)]
    pub why: Option<String>,
    pub pages: Vec<Page>,
}

impl Page {
    /// Each with what it is compared by: numbers in a message differ from one time to the next.
    fn wrong(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Some(e) = &self.error {
            out.push(("does not open".into(), format!("Does not open: {e}")));
        }
        if let Some(s) = self.status.filter(|s| *s >= 400) {
            out.push((format!("answers {s}"), format!("Answers {s}")));
        }
        out.extend(self.problems.iter().map(|p| (alike(p), p.clone())));
        out
    }
}
/// The first line without numbers, hashes and what follows a `?`, which a new version of a package changes too.
fn alike(text: &str) -> String {
    let words = text.lines().next().unwrap_or("").split_whitespace().map(|w| {
        let w = w.split('?').next().unwrap_or(w);
        // The name of a bundled file says nothing: it has a hash in it.
        if w.contains("/_next/static/") || w.contains("/node_modules/") || w.contains("/@fs/") { "file".to_string() } else { w.chars().filter(|c| !c.is_ascii_digit()).collect() }
    });
    words.collect::<Vec<_>>().join(" ")
}

impl Seen {
    /// What is wrong now and was not before, by page.
    pub fn new_since(&self, before: &Seen) -> Vec<(String, String)> {
        // Only a browser sees errors in a page. With one on one side only, whether a page opens is all there is to compare.
        let alike = before.pages.is_empty() || self.browser.is_some() == before.browser.is_some();
        let opens = |key: &str| key.starts_with("answers ") || key == "does not open";
        let known: BTreeSet<(&str, String)> = before.pages.iter().flat_map(|p| p.wrong().into_iter().map(|w| (p.path.as_str(), w.0))).collect();
        // One that is on every page, such as in the layout, is known wherever it shows.
        let anywhere: BTreeSet<&String> = known.iter().map(|k| &k.1).filter(|k| !opens(k)).collect();
        self.pages.iter().flat_map(|p| p.wrong().into_iter().map(move |w| (p, w))).filter(|(p, (key, _))| (alike || opens(key)) && !known.contains(&(p.path.as_str(), key.clone())) && !anywhere.contains(key)).map(|(p, (_, text))| (p.path.clone(), text)).collect()
    }
    /// Each problem once, with the pages it is on.
    pub fn all(&self) -> Vec<(String, Vec<&str>)> {
        let mut out: Vec<(String, String, Vec<&str>)> = Vec::new();
        for p in &self.pages {
            for (key, text) in p.wrong() {
                match out.iter_mut().find(|o| o.0 == key) {
                    Some(o) => o.2.push(&p.path),
                    None => out.push((key, text, vec![&p.path])),
                }
            }
        }
        out.into_iter().map(|(_, text, on)| (text, on)).collect()
    }
    /// What was opened, and what was wrong already.
    pub fn told(&self) -> Vec<String> {
        const MOST: usize = 5;
        let n = self.pages.len();
        let with = match (&self.browser, &self.why) {
            (Some(b), _) => format!("in {b}"),
            (None, Some(why)) => format!("without a browser ({why})"),
            (None, None) => "without a browser, so errors in the pages are not seen".into(),
        };
        let mut out = vec![format!("{n} {} opened {with}", if n == 1 { "page" } else { "pages" })];
        let all = self.all();
        out.extend(all.iter().take(MOST).map(|(text, on)| {
            let on = match on[..] { [one] => one.to_string(), _ if on.len() == n => "every page".into(), _ => format!("{} pages", on.len()) };
            format!("Wrong before the update, on {on}: {}", short(text))
        }));
        if all.len() > MOST {
            out.push(format!("{} more were wrong before the update", all.len() - MOST));
        }
        out
    }
}

/// Its first sentence. An error in a console can be a page long.
fn short(text: &str) -> String {
    const MOST: usize = 160;
    let line = text.lines().next().unwrap_or("");
    let first = line.find(". ").map_or(line, |i| &line[..=i]);
    if first.chars().count() > MOST { first.chars().take(MOST).chain("...".chars()).collect() } else { first.into() }
}

/// Whether a dev script shows a site, as far as can be told. `known` are its steps.
pub(crate) fn shows(known: &[String]) -> bool {
    known.iter().any(|k| k.split_whitespace().any(|w| SITES.contains(&w)))
}

/// The server that is only there for this. Its own id keeps it apart from the one a person starts.
fn id(p: &Project) -> String {
    format!("{}.pages", p.id)
}
/// Ends one that was left when UanOps was closed in the middle of it.
pub(crate) fn clear(host: &dyn Host, p: &Project) -> Result<(), String> {
    if there(host, p)? {
        host.stop(&id(p), GRACE)?;
    }
    Ok(())
}

/// Ends all that were left on these projects' machines, but none of an update that is under way.
pub fn clear_left(hosts: &Hosts, store: &dyn Store, projects: &[Project]) {
    let mut machines: Vec<&HostId> = projects.iter().map(|p| &p.host).collect();
    machines.sort();
    machines.dedup();
    for m in machines {
        let Ok(host) = hosts.get(m) else { continue };
        let all = host.services().unwrap_or_default();
        for p in projects.iter().filter(|p| p.host == *m && all.iter().any(|s| s.alive && s.id == id(p))) {
            let _ = clear_if_left(host.as_ref(), store, p);
        }
    }
}
/// Whether none is there any more. One in use belongs to who holds the project's lock.
pub(crate) fn clear_if_left(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<bool, String> {
    if !there(host, p)? {
        return Ok(true);
    }
    let Some(_lock) = store.lock_patches(&p.id)? else { return Ok(false) };
    clear(host, p).map(|()| true)
}
fn there(host: &dyn Host, p: &Project) -> Result<bool, String> {
    let id = id(p);
    Ok(host.services()?.iter().any(|s| s.id == id && s.alive))
}

/// The project's server while its pages are looked at. Ends with it.
struct Up<'a> {
    host: &'a dyn Host,
    p: &'a Project,
    was: Vec<(String, Option<String>)>,
}
impl<'a> Up<'a> {
    fn start(host: &'a dyn Host, p: &'a Project, cancel: &Cancel) -> Result<Self, String> {
        clear(host, p)?;
        let mut s = dev_server(p)?;
        s.id = id(p);
        let there: Vec<(String, u64, String)> = ask(host, &Files::Look { folder: p.path.clone(), names: ITS_OWN.map(String::from).into() })?;
        let was = ITS_OWN.iter().map(|f| {
            let path = format!("{}/{f}", p.path);
            Ok(if there.iter().any(|t| t.0 == *f) { (path.clone(), Some(host.read_file(&path)?)) } else { (path, None) })
        }).collect::<Result<_, String>>()?;
        host.start(&s).map_err(|e| format!("The dev server did not start: {e}"))?;
        let up = Up { host, p, was };
        let end = Instant::now() + START;
        while !host.port_open(p.port)? {
            if cancel.is_set() {
                return Err("cancelled".into());
            }
            if !host.services()?.iter().any(|x| x.id == s.id && x.alive) {
                return Err(format!("The dev server stopped.\n{}", up.said()));
            }
            if Instant::now() > end {
                return Err(format!("The dev server did not open port {} in {} seconds.\n{}", p.port, START.as_secs(), up.said()));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(up)
    }
    /// The end of what the server printed.
    fn said(&self) -> String {
        let log = self.host.log(&id(self.p), 16 << 10).unwrap_or_default();
        let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("at ")).collect();
        lines[lines.len().saturating_sub(30)..].join("\n")
    }
    fn visit(&self, paths: Option<Vec<&str>>, cancel: &Cancel) -> Result<Seen, String> {
        let about = serde_json::json!({ "base": format!("http://localhost:{}", self.p.port), "paths": paths, "most": MOST, "browsers": true });
        let run = self.p.env.iter().fold(Run::new(["node", "-e", include_str!("pages.js")]), |r, (k, v)| r.env(k, v.clone())).env("UANOPS_PAGES", about.to_string()).timeout(VISIT);
        let out = self.host.run(&run, cancel)?;
        if out.end == End::Cancelled {
            return Err("cancelled".into());
        }
        let line = out.stdout.lines().find_map(|l| l.strip_prefix("PAGES:")).ok_or_else(|| {
            if out.end == End::TimedOut { format!("The pages were not open after {} minutes.", VISIT.as_secs() / 60) } else { format!("The pages could not be opened: {}", out.stderr.lines().next_back().unwrap_or("no answer")) }
        })?;
        serde_json::from_str(line).map_err(|e| format!("The pages could not be opened: {e}"))
    }
}
impl Drop for Up<'_> {
    fn drop(&mut self) {
        let _ = self.host.stop(&id(self.p), GRACE);
        for (path, was) in &self.was {
            let name = path.rsplit('/').next().unwrap_or_default();
            if !self.host.read_file(path).is_ok_and(|now| by_next(name, was.as_deref(), &now)) {
                continue;
            }
            let _ = match was {
                Some(t) => write(self.host, path, t),
                None => remove(self.host, path),
            };
        }
    }
}

/// Whether all that changed in one of these files is what Next.js changes in it. Anything else is somebody's work, and stays.
fn by_next(name: &str, was: Option<&str>, now: &str) -> bool {
    if was == Some(now) {
        return false;
    }
    match name {
        "next-env.d.ts" => true,
        "tsconfig.json" => settings_by_next(was.unwrap_or("{}"), now).unwrap_or(false),
        // An older version made this one.
        "CLAUDE.md" if was.is_none() && now.trim() == "@AGENTS.md" => true,
        _ => {
            let ((rest, blocks), (new, now)) = (blocks(was.unwrap_or_default()), blocks(now));
            let lines = |t: &str| t.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
            blocks != now && lines(&rest) == lines(&new)
        }
    }
}
/// A text without the parts that Next.js marks as its own, and those parts.
fn blocks(text: &str) -> (String, Vec<&str>) {
    let (mut rest, mut out, mut own) = (text, String::new(), Vec::new());
    for (begin, end) in [("<!-- BEGIN:nextjs-", "<!-- END:nextjs-"), ("<!-- NEXT-AGENTS-MD-START", "<!-- NEXT-AGENTS-MD-END")] {
        while let Some(from) = rest.find(begin) {
            let Some(to) = rest[from..].find(end).and_then(|e| rest[from + e..].find("-->").map(|x| from + e + x + 3)) else { break };
            out += &rest[..from];
            out.push('\n');
            own.push(&rest[from..to]);
            rest = &rest[to..];
        }
    }
    (out + rest, own)
}
/// See `writeConfigurationDefaults` in Next.js. None when one of them cannot be read.
fn settings_by_next(was: &str, now: &str) -> Option<bool> {
    let ((was, said), (now, says)) = (settings(was)?, settings(now)?);
    if was == now || said != says {
        return Some(false);
    }
    let empty = serde_json::Map::new();
    let options = |v: &Value| v.get("compilerOptions").and_then(Value::as_object).unwrap_or(&empty).clone();
    let (a, b) = (options(&was), options(&now));
    let list = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    // What was there, and then only some that pass.
    let longer = |a: Option<&Value>, b: Option<&Value>, own: &dyn Fn(&Value) -> bool| { let (a, b) = (list(a), list(b)); b.starts_with(&a) && b[a.len()..].iter().all(own) };
    let types = |v: &Value| v.as_str().is_some_and(|s| s.ends_with("/types/**/*.ts"));
    let first = |v: &Value| types(v) || ["next-env.d.ts", "**/*.mts", "**/*.ts", "**/*.tsx"].iter().any(|x| v == x);
    let option = |k: &str| {
        let (a, b) = (a.get(k), b.get(k));
        a == b || match (k, b) {
            ("plugins", _) => longer(a, b, &|v| *v == json!({ "name": "next" })),
            (_, None) => false,
            ("module", Some(b)) => *b == "esnext",
            ("moduleResolution", Some(b)) => *b == "bundler" || *b == "node",
            ("jsx", Some(b)) => *b == "react-jsx" || *b == "preserve",
            ("esModuleInterop" | "resolveJsonModule" | "isolatedModules", Some(b)) => *b == true,
            ("target", Some(b)) => a.is_none() && *b == "ES2017",
            ("lib", Some(b)) => a.is_none() && *b == json!(["dom", "dom.iterable", "esnext"]),
            ("strict", Some(b)) => a.is_none() && *b == false,
            ("allowJs" | "skipLibCheck" | "noEmit" | "incremental" | "strictNullChecks", Some(b)) => a.is_none() && *b == true,
            _ => false,
        }
    };
    let top = |k: &str| {
        let (a, b) = (was.get(k), now.get(k));
        a == b || match k {
            "compilerOptions" => true,
            "include" => longer(a, b, if a.is_none() { &first } else { &types }),
            "exclude" => a.is_none() && b == Some(&json!(["node_modules"])),
            _ => false,
        }
    };
    let keys = was.as_object()?.keys().chain(now.as_object()?.keys());
    Some(keys.into_iter().all(|k| top(k)) && a.keys().chain(b.keys()).all(|k| option(k)))
}
/// A tsconfig.json, which may have comments and a comma after the last item, and those comments.
fn settings(text: &str) -> Option<(Value, Vec<&str>)> {
    let (mut plain, mut said, mut rest) = (String::new(), Vec::new(), text.trim_start_matches('\u{feff}'));
    while let Some(c) = rest.chars().next() {
        let comment = if rest.starts_with("//") { Some(rest.find('\n').unwrap_or(rest.len())) } else if rest.starts_with("/*") { Some(rest.find("*/")? + 2) } else { None };
        let n = if let Some(n) = comment {
            said.push(rest[..n].trim_end());
            rest = &rest[n..];
            continue;
        } else if c == '"' {
            let mut escaped = false;
            1 + rest[1..].find(|c| { let end = c == '"' && !escaped; escaped = c == '\\' && !escaped; end })? + 1
        } else {
            c.len_utf8()
        };
        if c == '}' || c == ']' {
            let end = plain.trim_end();
            plain.truncate(end.strip_suffix(',').unwrap_or(end).len());
        }
        plain += &rest[..n];
        rest = &rest[n..];
    }
    Some((serde_json::from_str(&plain).ok()?, said))
}

/// A dev server and a browser each take much memory.
static ONE: Mutex<()> = Mutex::new(());

/// Opens the pages, and says whether they are fine and, for the next time, what was seen. With `before`, the same pages, and
/// fine means that nothing is wrong that was not before.
pub(crate) fn check(host: &dyn Host, p: &Project, before: Option<&str>, cancel: &Cancel) -> Result<(bool, String), String> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let go = || -> Result<(bool, String), String> {
        let up = Up::start(host, p, cancel)?;
        let Some(old) = before else {
            return Ok((true, serde_json::to_string(&up.visit(None, cancel)?).unwrap()));
        };
        // It did not get this far before, so there is nothing to compare with.
        let Ok(old) = serde_json::from_str::<Seen>(old) else {
            let now = up.visit(None, cancel)?;
            let all = now.new_since(&Seen::default());
            return Ok((all.is_empty(), told(&all, "")));
        };
        let paths = || Some(old.pages.iter().map(|x| x.path.as_str()).collect());
        let mut now = up.visit(paths(), cancel)?;
        if old.browser.is_some() && now.browser.is_none() {
            now = up.visit(paths(), cancel)?;
        }
        let mut new = now.new_since(&old);
        if !new.is_empty() {
            // Once more: the first time a page is built, or a slow answer from elsewhere, can go wrong by chance.
            let again = up.visit(Some(new.iter().map(|n| n.0.as_str()).collect::<BTreeSet<_>>().into_iter().collect()), cancel)?;
            new = again.new_since(&old);
        }
        let printed = if new.is_empty() { String::new() } else { up.said() };
        Ok((new.is_empty(), told(&new, &printed)))
    };
    match go() {
        Err(e) if cancel.is_set() || e == "cancelled" => Err("cancelled".into()),
        Err(e) => Ok((false, e)),
        done => done,
    }
}
fn told(new: &[(String, String)], printed: &str) -> String {
    let all: Vec<String> = new.iter().map(|(path, text)| format!("{path}\n  {}", text.replace('\n', "\n  "))).collect();
    // The pages last: the end is what is shown first.
    let start = if printed.is_empty() { String::new() } else { format!("The server printed:\n{printed}\n\nNew on the pages:\n") };
    start + &all.join("\n")
}
/// For what `check` gave the first time. Empty when it did not get to see them.
pub(crate) fn notes(before: &str) -> Vec<String> {
    serde_json::from_str::<Seen>(before).map(|s| s.told()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_next_wrote_is_put_back() {
        let block = |t: &str| format!("<!-- BEGIN:nextjs-agent-rules -->\n{t}\n<!-- END:nextjs-agent-rules -->");
        let agents = |was: Option<&str>, now: &str| by_next("AGENTS.md", was, now);
        assert!(agents(None, &format!("{}\n", block("x"))));
        assert!(agents(Some("# Mine\n"), &format!("# Mine\n\n{}\n", block("x"))));
        assert!(agents(Some(&format!("a\n{}\nb", block("old"))), &format!("a\n{}\nb", block("new"))));
        assert!(!agents(Some("# Mine\n"), &format!("# Mine too\n\n{}\n", block("x"))), "both wrote");
        assert!(!agents(Some("# Mine\n"), "# Mine\n\n") && !agents(None, "# Mine\n") && !agents(Some("a"), "a"));
        assert!(by_next("CLAUDE.md", None, "@AGENTS.md\n") && !by_next("CLAUDE.md", Some("x"), "y"));
        assert!(by_next("next-env.d.ts", Some("x"), "y"));

        let ts = |was: &str, now: &str| by_next("tsconfig.json", Some(was), now);
        let mine = r#"{ // why
            "compilerOptions": { "strict": true, "jsx": "preserve", "paths": { "@/*": ["./*"], }, }, /* a, b */
            "include": ["**/*.ts"], }"#;
        let next = |paths: &str, comment: &str| format!(r#"{{ // {comment}
  "compilerOptions": {{ "strict": true, "jsx": "react-jsx", "paths": {{ "{paths}": ["./*"] }}, "noEmit": true, "module": "esnext", "plugins": [{{ "name": "next" }}] }}, /* a, b */
  "include": ["**/*.ts", ".next/types/**/*.ts", ".next/dev/types/**/*.ts"], "exclude": ["node_modules"] }}"#);
        assert!(ts(mine, &next("@/*", "why")));
        assert!(!ts(mine, &next("~/*", "why")) && !ts(mine, &next("@/*", "why not")), "the person changed it too");
        assert!(!ts(mine, &mine.replace("true", "false")) && !ts(mine, &mine.replace("            ", "")) && !ts(mine, "{"));
        assert!(!ts(r#"{"include":["a//b"]}"#, r#"{"include":["a//b","c"]}"#) && !ts(r#"{"extends":"x"}"#, r#"{}"#));
        assert!(by_next("tsconfig.json", None, r#"{"compilerOptions":{"target":"ES2017","strict":false},"include":["next-env.d.ts",".next/types/**/*.ts","**/*.mts","**/*.ts","**/*.tsx"],"exclude":["node_modules"]}"#));
        assert!(!by_next("tsconfig.json", None, r#"{"files":["a.ts"]}"#));
    }

    fn page(path: &str, status: u16, problems: &[&str]) -> Page {
        Page { path: path.into(), status: Some(status), error: None, problems: problems.iter().map(|p| p.to_string()).collect() }
    }

    #[test]
    fn only_what_is_new_counts() {
        let before = Seen { browser: Some("B".into()), why: None, pages: vec![page("/", 200, &["Took 12 ms too long"]), page("/a", 404, &[]), page("/b", 200, &[])] };
        let same = Seen { pages: vec![page("/", 200, &["Took 9 ms too long\nat x"]), page("/a", 404, &[]), page("/b", 200, &["Took 7 ms too long"])], ..before.clone() };
        assert_eq!(same.new_since(&before), []);
        let worse = Seen { pages: vec![page("/", 200, &[]), page("/a", 500, &[]), page("/b", 200, &["x is not a function"])], ..before.clone() };
        assert_eq!(worse.new_since(&before), [("/a".to_string(), "Answers 500".to_string()), ("/b".into(), "x is not a function".into())]);
        let blind = Seen { browser: None, pages: vec![page("/", 200, &[]), page("/a", 404, &[]), page("/b", 500, &[])], ..before.clone() };
        assert_eq!(blind.new_since(&before), [("/b".to_string(), "Answers 500".to_string())]);
        assert_eq!(before.new_since(&blind), [], "what only a browser sees is not new");
        assert_eq!(same.all(), [("Took 9 ms too long\nat x".to_string(), vec!["/", "/b"]), ("Answers 404".into(), vec!["/a"])]);
        assert_eq!(before.told(), ["3 pages opened in B", "Wrong before the update, on /: Took 12 ms too long", "Wrong before the update, on /a: Answers 404"]);
        assert_eq!(short("eval() is off. More.\nStill more"), "eval() is off.");
        assert!(shows(&["next dev -p 3001".into()]) && !shows(&["tsc --watch".into()]));
    }
}
