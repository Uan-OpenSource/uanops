//! What UanOps did and what it noticed, for the Logs screen. The window and the commands both write here.
use crate::packages::{Severity, now_ms};
use crate::store::Store;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Servers,
    Packages,
    Git,
    Security,
    Projects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Done,
    /// It happened, but needs a look.
    Warn,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub at_ms: u64,
    pub area: Area,
    /// Its id; the project may be gone by now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub how: How,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The worst of the vulnerabilities it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

/// Not being able to write it down must not stop what is being done.
pub fn note(store: &dyn Store, area: Area, project: Option<&str>, how: How, text: &str, detail: &str) {
    add(store, area, project, how, text, detail, None);
}
pub fn note_vulnerable(store: &dyn Store, project: &str, worst: Option<Severity>, text: &str, detail: &str) {
    add(store, Area::Security, Some(project), How::Warn, text, detail, worst);
}
fn add(store: &dyn Store, area: Area, project: Option<&str>, how: How, text: &str, detail: &str, severity: Option<Severity>) {
    const MOST: usize = 4000;
    let detail: String = hide(detail).chars().take(MOST).collect();
    let _ = store.add_event(&Event { at_ms: now_ms(), area, project: project.map(String::from), how, text: hide(text), detail, severity });
}

/// Notes how something ended, and passes it on.
pub fn told<T>(store: &dyn Store, area: Area, project: Option<&str>, done: &str, failed: &str, r: Result<T, String>) -> Result<T, String> {
    match &r {
        Ok(_) => note(store, area, project, How::Done, done, ""),
        Err(e) if e.starts_with("cancelled") => note(store, area, project, How::Warn, failed, "Cancelled"),
        Err(e) => note(store, area, project, How::Failed, failed, e),
    }
    r
}

/// Commands repeat what they were given, such as a remote's address with a password in it.
fn hide(text: &str) -> String {
    const TOKENS: [&str; 6] = ["ghp_", "gho_", "ghs_", "github_pat_", "glpat-", "npm_"];
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (before, after) = rest.split_at(i + 3);
        out += before;
        let host = after.find(|c: char| c == '/' || c.is_whitespace()).unwrap_or(after.len());
        rest = match after[..host].rfind('@') {
            Some(at) => {
                out += "***";
                &after[at..]
            }
            None => after,
        };
    }
    out += rest;
    for t in TOKENS {
        let mut from = 0;
        while let Some(i) = out[from..].find(t).map(|i| i + from + t.len()) {
            let len = out[i..].find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(out.len() - i);
            // `npm_config_…` is a setting, not a token.
            let secret = out[i..i + len].split('_').any(|w| w.len() >= 20);
            if secret {
                out.replace_range(i..i + len, "***");
            }
            from = i;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{JsonStore, TempDir};

    #[test]
    fn secrets_are_not_written_down() {
        assert_eq!(hide("push to https://me:pa55@host.com/x.git failed, see http://b.c/@x"), "push to https://***@host.com/x.git failed, see http://b.c/@x");
        assert_eq!(hide("bad token ghp_abcdefghij0123456789ABCD, npm_config_ignore_scripts=true"), "bad token ghp_***, npm_config_ignore_scripts=true");
        assert_eq!(hide("https://x@h https://y:z@h"), "https://***@h https://***@h");
    }

    #[test]
    fn newest_first_and_a_broken_line_loses_only_itself() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        assert!(d.events().is_empty());
        let _ = told(&d, Area::Git, Some("a"), "Pushed", "Could not push", Ok::<_, String>(()));
        std::fs::OpenOptions::new().append(true).open(tmp.0.join("events.jsonl")).and_then(|mut f| std::io::Write::write_all(&mut f, b"{\"at_ms\":\n")).unwrap();
        let _ = told(&d, Area::Git, Some("a"), "Pulled", "Could not pull", Err::<(), _>("no network".to_string()));
        let _ = told(&d, Area::Packages, None, "x", "Not updated", Err::<(), _>("cancelled".to_string()));
        let all: Vec<_> = d.events().into_iter().map(|e| (e.text, e.how, e.detail)).collect();
        assert_eq!(all, [("Not updated".into(), How::Warn, "Cancelled".into()), ("Could not pull".into(), How::Failed, "no network".into()), ("Pushed".into(), How::Done, String::new())]);
    }

    #[test]
    fn it_does_not_grow_for_ever() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        let long = "x".repeat(3900);
        for i in 0..700 {
            note(&d, Area::Servers, None, How::Done, &i.to_string(), &long);
        }
        let size: u64 = std::fs::read_dir(&tmp.0).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
        assert!(size < 2_200_000, "{size}");
        let all = d.events();
        assert!(all.len() > 250 && all[0].text == "699", "{}", all.len());
    }
}
