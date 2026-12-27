//! Hides secrets in text that leaves UanOps: what a server printed can contain anything. It knows the values in a project's
//! `.env` files and in its own variables, and the usual forms of keys. It cannot know every secret there is.
use crate::host::Host;
use crate::host::files::{Files, ask};
use crate::registry::Project;
use crate::workspaces;
use serde_json::Value;

const HIDDEN: &str = "[hidden]";
const SECRET: [&str; 9] = ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "PRIVATE_KEY", "ACCESS_KEY", "CREDENTIAL"];
/// Whether a name says that its value is a secret. The short ones count only as a word of their own: `AUTHOR` is none.
fn is_secret(name: &str) -> bool {
    const PARTS: [&str; 8] = ["PASS", "PWD", "PW", "PASSPHRASE", "PASSCODE", "AUTH", "DSN", "KEY"];
    let last = name.rsplit('_').next().unwrap_or_default();
    SECRET.iter().any(|s| name.contains(s)) || (PARTS.contains(&last) && !["PWD", "OLDPWD"].contains(&name))
}
/// How the keys of well-known services begin.
const KEYS: [&str; 22] = ["sk-", "sk_live_", "sk_test_", "rk_live_", "rk_test_", "whsec_", "ghp_", "gho_", "ghs_", "ghu_", "ghr_", "github_pat_", "glpat-", "npm_", "xoxb-", "xoxp-", "xapp-", "AKIA", "AIza", "eyJ", "vercel_blob_rw_", "re_"];

/// A value and the name it goes by, the longest first.
#[derive(Default)]
pub struct Veil(Vec<(String, String)>);

impl Veil {
    /// What is known without looking at any file: the usual forms, and the variables set in UanOps.
    pub fn known<'a>(projects: impl IntoIterator<Item = &'a Project>) -> Self {
        let mut out = Self::default();
        projects.into_iter().flat_map(|p| &p.env).for_each(|(k, v)| out.add(k, v));
        out.0.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
        out.0.dedup();
        out
    }
    /// Every text in it.
    pub fn over(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.hide(s),
            Value::Array(a) => a.iter_mut().for_each(|v| self.over(v)),
            Value::Object(m) => m.values_mut().for_each(|v| self.over(v)),
            _ => {}
        }
    }
    /// Err when a file with secrets is there but cannot be read: then nothing can be shown.
    pub fn of(host: &dyn Host, p: &Project) -> Result<Self, String> {
        let mut out = Self::default();
        p.env.iter().for_each(|(k, v)| out.add(k, v));
        let base = p.path.trim_end_matches(['/', '\\']);
        // Without a package.json that can be read, there is still the folder itself.
        let mut folders = vec![base.to_string()];
        folders.extend(above(host, base));
        folders.extend(workspaces::of(host, &p.path).unwrap_or_default().into_iter().filter(|m| !m.dir.is_empty()).map(|m| format!("{base}/{}", m.dir)));
        for folder in folders {
            let names: Vec<String> = ask(host, &Files::Names { path: folder.clone() })?;
            for f in names.iter().filter(|n| (n.starts_with(".env") || *n == ".dev.vars") && !n.ends_with(".example")) {
                // A folder can be called .env too.
                if host.is_dir(&format!("{folder}/{f}"))? {
                    continue;
                }
                let text: Option<String> = ask(host, &Files::Tail { path: format!("{folder}/{f}"), max: 1 << 20 })?;
                variables(&text.unwrap_or_default()).iter().for_each(|(k, v)| out.add(k, v));
            }
        }
        out.0.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
        out.0.dedup();
        Ok(out)
    }

    fn add(&mut self, name: &str, value: &str) {
        let upper = name.to_ascii_uppercase();
        // These end up in the pages everyone gets, or say nothing.
        let open = ["NEXT_PUBLIC_", "VITE_", "PUBLIC_", "NUXT_PUBLIC_", "GATSBY_", "REACT_APP_"].iter().any(|x| upper.starts_with(x)) || ["NODE_ENV", "PORT", "HOST", "HOSTNAME", "PWD", "OLDPWD"].contains(&upper.as_str());
        let here = ["http://localhost", "https://localhost", "http://127.0.0.1"].iter().any(|x| value.starts_with(x));
        let secret = is_secret(&upper) || upper.ends_with("KEY");
        // Words that any text can have in it. A number can be a PIN, but not under a name that says otherwise.
        let word = is_plain(value) || (!secret && value.len() < 12 && value.chars().all(|c| c.is_ascii_lowercase()));
        if open || here || word {
            return;
        }
        let least = if secret { 5 } else { 8 };
        // One over several lines is printed line by line.
        for part in value.replace("\\n", "\n").lines().map(str::trim).filter(|l| l.chars().count() >= least) {
            self.0.push((part.to_string(), name.to_string()));
        }
    }

    pub fn hide(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (value, name) in &self.0 {
            if out.contains(value.as_str()) {
                out = replaced(&out, value, &format!("[hidden: {name}]"));
            }
            if out.contains(['%', '\\', '+']) && !value.chars().all(char::is_alphanumeric) {
                out = decoded(&out, value, &format!("[hidden: {name}]"));
            }
        }
        let mut key = false;
        let cut = headless(&out);
        let lines: Vec<String> = out.split('\n').enumerate().map(|(n, l)| {
            let (begins, ends) = (l.contains("-----BEGIN") && l.contains("PRIVATE KEY"), l.contains("-----END"));
            let inside = key || begins || cut.contains(&n);
            key = inside && !ends;
            if inside { HIDDEN.into() } else { known_forms(&assigned(&sign_ins(l))) }
        }).collect();
        lines.join("\n")
    }
}

/// `true`, `development` and the like, and short numbers.
fn is_plain(value: &str) -> bool {
    const WORDS: [&str; 16] = ["true", "false", "null", "none", "undefined", "development", "production", "preview", "staging", "test", "testing", "default", "enabled", "disabled", "localhost", "verbose"];
    WORDS.contains(&value.to_ascii_lowercase().as_str()) || (value.len() < 6 && value.chars().all(|c| c.is_ascii_digit()))
}
/// The folders above a project that is part of something larger: up to the repository, or else to the last one with a
/// package.json. Their `.env` files count for it too.
fn above(host: &dyn Host, base: &str) -> Vec<String> {
    const MOST: usize = 12;
    let names = |at: &str| ask::<Vec<String>>(host, &Files::Names { path: at.into() });
    let has = |all: &[String], what: &[&str]| all.iter().any(|n| what.contains(&n.as_str()));
    let (mut out, mut last, mut at) = (Vec::new(), 0, base);
    if names(at).is_ok_and(|n| has(&n, &[".git"])) {
        return out;
    }
    while let Some((up, _)) = at.rsplit_once(['/', '\\']).filter(|(up, _)| up.contains(['/', '\\']) && out.len() < MOST) {
        // One that cannot be looked into is not the person's.
        let Ok(all) = names(up) else { break };
        out.push(up.to_string());
        at = up;
        let whole = has(&all, &[".git"]);
        if whole || has(&all, &["package.json", "pnpm-workspace.yaml"]) {
            last = out.len();
        }
        if whole {
            break;
        }
    }
    out.truncate(last);
    out
}
/// Whether a word goes on before this place. The end of `%3D` or `\n` is none.
fn goes_on(before: &str) -> bool {
    let hex = |n: usize, start: &str| before.len() >= n + start.len() && before.is_char_boundary(before.len() - n) && {
        let (a, b) = before.split_at(before.len() - n);
        a.ends_with(start) && b.bytes().all(|c| c.is_ascii_hexdigit())
    };
    let escape = before.ends_with(['n', 'r', 't']) && before[..before.len() - 1].ends_with('\\');
    before.chars().next_back().is_some_and(char::is_alphanumeric) && !hex(2, "%") && !hex(4, "\\u") && !escape
}
/// Where a value ends that starts here, as itself or as it is written in an address or in JSON.
fn encoded(text: &str, value: &str) -> Option<usize> {
    let mut at = 0;
    for c in value.chars() {
        let rest = &text[at..];
        let mut bytes = [0; 4];
        let url: String = c.encode_utf8(&mut bytes).bytes().map(|b| format!("%{b:02x}")).collect();
        let mut units = [0; 2];
        let json: String = c.encode_utf16(&mut units).iter().map(|u| format!("\\u{u:04x}")).collect();
        let starts = |with: &str| rest.get(..with.len()).is_some_and(|r| r.eq_ignore_ascii_case(with));
        at += if starts(&url) {
            url.len()
        } else if starts(&json) {
            json.len()
        } else if ("\"\\/".contains(c) && rest.strip_prefix('\\').is_some_and(|r| r.starts_with(c))) || (c == '\t' && rest.starts_with("\\t")) {
            2
        } else if rest.starts_with(c) || (c == ' ' && rest.starts_with('+')) {
            rest.chars().next()?.len_utf8()
        } else {
            return None;
        };
    }
    Some(at)
}
fn decoded(text: &str, value: &str, with: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for (i, _) in text.char_indices() {
        let Some(end) = (i >= from).then(|| encoded(&text[i..], value)).flatten().map(|n| i + n) else { continue };
        let part = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let within = value.len() < SHORT && ((goes_on(&text[..i]) && part(value.chars().next())) || (part(text[end..].chars().next()) && part(value.chars().next_back())));
        if !within {
            out += &text[from..i];
            out += with;
            from = end;
        }
    }
    out + &text[from..]
}

const SHORT: usize = 8;
/// A short value counts only as a word of its own.
fn replaced(text: &str, value: &str, with: &str) -> String {
    if value.len() >= SHORT {
        return text.replace(value, with);
    }
    let part = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let (mut out, mut from) = (String::new(), 0);
    for (i, _) in text.match_indices(value) {
        let end = i + value.len();
        let within = (goes_on(&text[..i]) && part(value.chars().next())) || (part(text[end..].chars().next()) && part(value.chars().next_back()));
        if !within {
            out += &text[from..i];
            out += with;
            from = end;
        }
    }
    out + &text[from..]
}
/// The lines of a private key whose beginning was cut off, by number.
fn headless(text: &str) -> std::collections::BTreeSet<usize> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = std::collections::BTreeSet::new();
    for (n, _) in lines.iter().enumerate().filter(|(_, l)| l.contains("-----END") && l.contains("PRIVATE KEY")) {
        let body = |l: &str| !l.trim().is_empty() && l.trim().chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c));
        out.insert(n);
        out.extend((0..n).rev().take_while(|&i| body(lines[i])));
    }
    out
}

/// `NAME=value`, also with `export`, quotes, and quotes over several lines.
fn variables(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let Some((name, value)) = line.split_once('=').filter(|_| !line.trim_start().starts_with('#')) else {
            rest = after;
            continue;
        };
        let name = name.trim().trim_start_matches("export ").trim().to_string();
        let value = value.trim_start();
        match value.chars().next().filter(|c| "\"'`".contains(*c)) {
            Some(q) => {
                let from = &rest[value.as_ptr() as usize - rest.as_ptr() as usize + 1..];
                // Without an end, the quote is part of the value.
                // A quote with a backslash before it is part of the value.
                match from.match_indices(q).map(|m| m.0).find(|i| from[..*i].bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 0) {
                    Some(end) => {
                        // Some readers of these files leave the backslashes in, others take them out.
                        let value = &from[..end];
                        if q == '"' && value.contains('\\') {
                            out.push((name.clone(), unescaped(value)));
                        }
                        out.push((name, value.to_string()));
                        rest = from[end..].split_once('\n').map_or("", |x| x.1);
                    }
                    None => {
                        out.push((name, value.trim_end().to_string()));
                        rest = after;
                    }
                }
            }
            None => {
                out.push((name, value.split(" #").next().unwrap_or("").trim().to_string()));
                rest = after;
            }
        }
    }
    out
}

/// Without the backslash before quotes and backslashes.
fn unescaped(value: &str) -> String {
    let (mut out, mut all) = (String::new(), value.chars().peekable());
    while let Some(c) = all.next() {
        out.push(if c == '\\' { all.next_if(|n| "\"\\".contains(*n)).unwrap_or(c) } else { c });
    }
    out
}

/// The name and password in an address.
fn sign_ins(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find("://") {
        out += &rest[..i + 3];
        rest = &rest[i + 3..];
        let end = rest.find(|c: char| c.is_whitespace() || "/\"'`<>".contains(c)).unwrap_or(rest.len());
        if let Some(at) = rest[..end].rfind('@') {
            out += HIDDEN;
            rest = &rest[at..];
        }
    }
    out + rest
}

/// What follows `SOMETHING_SECRET=` or `"password":`, and `Bearer`.
fn assigned(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find(['=', ':', ' ']) {
        let (before, after) = (&rest[..i], &rest[i + 1..]);
        // In JSON that is itself a text in JSON, there is a `\` before each quote.
        let name = before.trim_end_matches(['"', '\'', '\\']);
        let name = name.rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').next().unwrap_or("").to_ascii_uppercase().replace('-', "_");
        let sign = rest.as_bytes()[i];
        let value = after.trim_start();
        let value = Some(value.trim_start_matches('\\')).filter(|v| v.starts_with('"')).unwrap_or(value);
        let quoted = value.starts_with(['"', '\'', '`']);
        let secret = match sign {
            b' ' => name == "BEARER",
            // `TOKEN_COUNT=128000` is none either.
            b'=' => is_secret(&name) && !is_plain(whole(value)) && !(name.contains("TOKEN") && word(value).chars().all(|c| c.is_ascii_digit())),
            // "Unexpected token: x" is no secret.
            _ => is_secret(&name) && (quoted || name.contains('_')),
        };
        out += &rest[..=i];
        rest = after;
        if !secret {
            continue;
        }
        let start = after.len() - value.len() + quoted as usize;
        let body = &after[start..];
        // Up to the closing quote, or else the end of the word.
        let end = value.chars().next().filter(|_| quoted).and_then(|q| body.find(q))
            .or_else(|| body.find(|c: char| c.is_whitespace() || "\"'`,;&".contains(c))).unwrap_or(body.len());
        let end = if quoted { body[..end].trim_end_matches('\\').len() } else { end };
        if end >= 5 && !body.starts_with(HIDDEN.trim_end_matches(']')) {
            out += &after[..start];
            out += HIDDEN;
            rest = &body[end..];
        }
    }
    out + rest
}

/// What is between the quotes, or the first word.
fn whole(text: &str) -> &str {
    let q = text.chars().next().filter(|c| "\"'`".contains(*c));
    q.and_then(|q| text[1..].find(q).map(|end| &text[1..=end])).unwrap_or_else(|| word(text))
}
fn word(text: &str) -> &str {
    let text = text.trim_start_matches(['"', '\'', '`']);
    &text[..text.find(|c: char| c.is_whitespace() || "\"'`,;&".contains(c)).unwrap_or(text.len())]
}

fn known_forms(line: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
    let (mut out, mut rest) = (String::new(), line);
    while !rest.is_empty() {
        let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        let key = word.len() >= 20 && word.bytes().any(|b| b.is_ascii_digit()) && KEYS.iter().any(|k| word.starts_with(k)) && (!word.starts_with("eyJ") || word.contains('.'));
        out += if key { HIDDEN } else { word };
        let next = end + rest[end..].chars().next().map_or(0, char::len_utf8);
        out += &rest[end..next];
        rest = &rest[next..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    #[test]
    fn quotes_and_backslashes_in_a_value_are_hidden_either_way() {
        let mut v = Veil::default();
        let all = variables(r#"SESSION_SECRET="tide\"pool\\secret"
A=1"#);
        assert_eq!(all.last().unwrap(), &("A".into(), "1".into()));
        all.iter().for_each(|(k, x)| v.add(k, x));
        for said in [r#"tide"pool\secret"#, r#"tide\"pool\\secret"#, "tide%22pool%5Csecret"] {
            assert_eq!(v.hide(&format!("got {said} here")), "got [hidden: SESSION_SECRET] here");
        }
    }

    #[test]
    fn reads_env_files() {
        let v = variables("# A=1\nexport A = one # note\nB='two # not a note'\nC=\"line 1\nline 2\"\nD=\"open\nE=\nF=x=y");
        let v: Vec<(&str, &str)> = v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(v, [("A", "one"), ("B", "two # not a note"), ("C", "line 1\nline 2"), ("D", "\"open"), ("E", ""), ("F", "x=y")]);
    }

    #[test]
    fn hides_what_the_project_keeps_secret() {
        let dir = std::env::temp_dir().join(format!("uanops-veil-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".env.local"), "DB_PASS=tiger7\nMAIL_FROM=someone@example.test\nNEXT_PUBLIC_SITE=https://site.test\nNODE_ENV=development\nSITE=http://localhost:3000\nENABLE_TOKEN_REFRESH=false\nAPP_ENV=development\nDB_USER=postgres\nGMAIL_APP_PWD=abcdefghijklmnop\nPEM=\"first-line\\nsecond-line\"\n").unwrap();
        std::fs::write(dir.join(".env.example"), "OTHER=not-a-secret-at-all\n").unwrap();
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": dir, "port": 1, "category": "X", "env": { "OWN": "typed-by-hand" } })).unwrap();
        let veil = Veil::of(&LocalHost::default(), &p).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(veil.hide("tiger7 to someone@example.test, typed-by-hand"), "[hidden: DB_PASS] to [hidden: MAIL_FROM], [hidden: OWN]");
        assert_eq!(veil.hide("sent with abcdefghijklmnop"), "sent with [hidden: GMAIL_APP_PWD]");
        assert_eq!(veil.hide("x second-line"), "x [hidden: PEM]");
        assert_eq!(veil.hide("tiger70 atiger7 (tiger7)"), "tiger70 atiger7 ([hidden: DB_PASS])");
        let plain = "https://site.test in development on http://localhost:3000, not-a-secret-at-all; Type 'false' is wrong; postgres is ready";
        assert_eq!(veil.hide(plain), plain);
        let gone = Project { path: format!("{}-gone", p.path), ..p };
        assert!(Veil::of(&LocalHost::default(), &gone).is_err(), "not known is not the same as none");
    }

    #[test]
    fn hides_what_was_encoded() {
        let mut v = Veil::default();
        v.add("DB_PASS", "p/s \"q\\é+1");
        v.add("PIN_CODE_KEY", "tiger7");
        for from in ["p/s \"q\\é+1", "p%2Fs%20%22q%5C%C3%A9%2B1", "p%2fs+%22q%5c%c3%a9%2b1", "p/s%20%22q%5C%C3%A9+1", r#"p/s \"q\\é+1"#, r#"p\/s \"q\\\u00e9+1"#] {
            assert_eq!(v.hide(&format!("a={from}&b")), "a=[hidden: DB_PASS]&b", "{from}");
        }
        assert_eq!(v.hide(r"x%3Dtiger7%26 a\ntiger7 100%tiger7 %tiger70"), r"x%3D[hidden: PIN_CODE_KEY]%26 a\n[hidden: PIN_CODE_KEY] 100%[hidden: PIN_CODE_KEY] %tiger70");
        let plain = r"C:\new\über 100% 1+1 \u00 %é \";
        assert_eq!(v.hide(plain), plain);
    }

    #[test]
    fn a_part_of_a_repository_has_its_env_files_too() {
        let tmp = crate::store::TempDir::new();
        let put = |f: &str, text: &str| { let f = tmp.0.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, text).unwrap(); };
        put(".env", "OUTSIDE=not-of-this-one\n");
        put("repo/.env", "SHARED=whole-repository\n");
        put("repo/apps/web/package.json", "{}");
        let hide = || {
            let p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": tmp.0.join("repo/apps/web"), "port": 1, "category": "X" })).unwrap();
            Veil::of(&LocalHost::default(), &p).unwrap().hide("whole-repository not-of-this-one")
        };
        assert_eq!(hide(), "whole-repository not-of-this-one", "nothing says that they belong together");
        put("repo/package.json", "{}");
        assert_eq!(hide(), "[hidden: SHARED] not-of-this-one");
        std::fs::remove_file(tmp.0.join("repo/package.json")).unwrap();
        put("repo/.git/HEAD", "");
        assert_eq!(hide(), "[hidden: SHARED] not-of-this-one");
    }

    #[test]
    fn hides_the_usual_forms() {
        let v = Veil::default();
        for (from, to) in [
            ("postgres://me:pw@db.test:5432/x and http://a.test/@b", "postgres://[hidden]@db.test:5432/x and http://a.test/@b"),
            ("MY_API_KEY=abcdef other=1", "MY_API_KEY=[hidden] other=1"),
            ("{ \"password\": \"hunter22\", n: 1 }", "{ \"password\": \"[hidden]\", n: 1 }"),
            ("PASSWORD=\"default horse battery\" x", "PASSWORD=\"[hidden]\" x"),
            ("MYSQL_PWD=abcdef PWD=/home/me AUTHOR=someone", "MYSQL_PWD=[hidden] PWD=/home/me AUTHOR=someone"),
            ("client_secret: 'abc123', x", "client_secret: '[hidden]', x"),
            (r#"{\"password\":\"hunter22\",\"n\":1}"#, r#"{\"password\":\"[hidden]\",\"n\":1}"#),
            ("Authorization: Bearer abc.def-123", "Authorization: Bearer [hidden]"),
            ("Unexpected token: export", "Unexpected token: export"),
            ("key sk-FAKE0000000000000000 used", "key [hidden] used"),
            ("re_render_the_whole_component_tree", "re_render_the_whole_component_tree"),
            ("a\n-----BEGIN PRIVATE KEY-----\nMIIabc\n-----END PRIVATE KEY-----\nb", "a\n[hidden]\n[hidden]\n[hidden]\nb"),
            ("MIIabc+/=\nMIIdef==\n-----END RSA PRIVATE KEY-----\nb", "[hidden]\n[hidden]\n[hidden]\nb"),
            ("token_count=128000 ENABLE_TOKEN_REFRESH=false", "token_count=128000 ENABLE_TOKEN_REFRESH=false"),
            ("GET /über?a=1 200 in 5ms ✓", "GET /über?a=1 200 in 5ms ✓"),
            ("│ x: 1 ├─token=äöüäöü│ é://ü@é │", "│ x: 1 ├─token=[hidden] é://[hidden]@é │"),
        ] {
            assert_eq!(v.hide(from), to);
        }
    }
}
