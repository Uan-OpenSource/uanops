//! What a browser says about a site in development. Next.js 16 collects that itself, in a log it empties at every start,
//! so nothing has to be added to the project. It holds what pages write to the console and errors nobody caught; not what
//! the browser itself refuses, such as a script that the site's security header does not allow.
use crate::host::Host;
use crate::host::files::{Files, ask};
use crate::host::plain;
use crate::registry::Project;
use serde::{Deserialize, Serialize};

const LOG: &str = ".next/dev/logs/next-development.log";
const BYTES: u64 = 256 << 10;
/// A page can log a whole document.
const LONGEST: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level { Error, Warning }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub level: Level,
    pub text: String,
    /// How often since the server started.
    pub count: u32,
}
impl Said {
    pub fn headline(&self) -> &str {
        self.text.lines().next().unwrap_or("")
    }
}

/// Errors first, each once. Empty for a project that keeps no such log.
pub fn read(host: &dyn Host, p: &Project) -> Result<Vec<Said>, String> {
    let path = format!("{}/{LOG}", p.path.trim_end_matches(['/', '\\']));
    Ok(parse(&ask::<Option<String>>(host, &Files::Tail { path, max: BYTES })?.unwrap_or_default()))
}

fn parse(log: &str) -> Vec<Said> {
    #[derive(Deserialize)]
    struct Line { source: String, level: String, message: String }
    let mut out: Vec<Said> = Vec::new();
    // The first line can be cut off, and the last one half written.
    for l in log.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()).filter(|l| l.source == "Browser") {
        let level = match l.level.as_str() { "ERROR" => Level::Error, "WARN" => Level::Warning, _ => continue };
        let all = plain(&l.message);
        let mut text: String = all.trim().chars().take(LONGEST).collect();
        if text.len() < all.trim().len() {
            // Not in the middle of a word: half a secret is not recognised any more.
            text.truncate(text.rfind(char::is_whitespace).unwrap_or(0));
            text += " [...]";
        }
        if text.is_empty() {
            continue;
        }
        match out.iter_mut().find(|s| s.level == level && s.text == text) {
            Some(s) => s.count += 1,
            None => out.push(Said { level, text, count: 1 }),
        }
    }
    out.sort_by_key(|s| s.level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    #[test]
    fn each_thing_a_browser_says_is_told_once_errors_first() {
        let dir = std::env::temp_dir().join(format!("uanops-browser-{}", std::process::id()));
        let p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "A", "path": dir, "port": 3000, "category": "X" })).unwrap();
        let host = LocalHost::default();
        assert_eq!(read(&host, &p).unwrap(), [], "no log is no problem");
        let file = dir.join(LOG);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let line = |source: &str, level: &str, message: &str| serde_json::json!({ "timestamp": "00:00:01.000", "source": source, "level": level, "message": message }).to_string() + "\n";
        let log = "off\"}\n".to_string() + &line("Browser", "INFO", "Download the tools") + &line("Browser", "WARN", "\u{1b}[33mAn image\u{1b}[0m") + &line("Browser", "ERROR", "No eval()\nsecond line")
            + &line("Server", "ERROR", "[browser] \"No eval()\"") + &line("Browser", "ERROR", "No eval()\nsecond line") + "{\"timestamp\":";
        std::fs::write(&file, log).unwrap();
        let all = read(&host, &p).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(all, [Said { level: Level::Error, text: "No eval()\nsecond line".into(), count: 2 }, Said { level: Level::Warning, text: "An image".into(), count: 1 }]);
        assert_eq!(all[0].headline(), "No eval()");
    }
}
