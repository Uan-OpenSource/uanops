//! The change record of a security tool: one JSON object on a line, in the tool's own words, kept for each project.
//! UanOps adds what became of a change, as lines whose type begins with `uanops.`. Without the tool there is no record.
use crate::packages::now_ms;
use crate::registry::Project;
use crate::store::Store;
use crate::tools::{About, Fared, SCANNERS};
use serde::Serialize;
use serde_json::{Value, json};

/// One line, for people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub at_ms: u64,
    pub what: String,
    pub package: String,
    pub detail: String,
    /// Something was changed, or was meant to be. The others only say what was seen.
    pub change: bool,
    pub bad: bool,
}

/// The tools that look after this project and keep a record.
fn keepers(store: &dyn Store, p: &Project) -> Vec<&'static About> {
    let (Ok(settings), Some(scan)) = (store.load_settings(), store.load_scan(&p.id)) else { return Vec::new() };
    SCANNERS.iter().filter(|t| t.mends()).map(|t| t.about())
        .filter(|t| !settings.off.contains(t.id) && matches!(scan.tools.get(t.id), Some(Fared::Ran | Fared::Failed))).collect()
}

/// Adds what UanOps did with an update. A record that cannot be written is no reason to stop.
pub fn add(store: &dyn Store, p: &Project, kind: &str, more: Value) {
    let mut line = json!({ "ts": crate::notices::iso(now_ms()), "type": format!("uanops.{kind}"), "schemaVersion": 1 });
    if let (Some(l), Some(m)) = (line.as_object_mut(), more.as_object()) {
        l.extend(m.clone());
    }
    for t in keepers(store, p) {
        let _ = store.add_record(t.id, &p.id, &line.to_string());
    }
}

/// Newest first. A line that cannot be read is left out here; it stays in the file.
pub fn entries(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).filter_map(|v| entry(&v)).collect();
    all.reverse();
    all
}

fn entry(v: &Value) -> Option<Entry> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    let kind = v["type"].as_str()?;
    let (mut package, change) = (text(&v["package"]), !(kind.ends_with(".detected") || kind.starts_with("scan.") || kind == "verify.passed"));
    let (what, detail) = match kind {
        "scan.started" => ("Check begun".into(), String::new()),
        "scan.finished" => ("Check finished".into(), format!("{} found", v["findingsCount"].as_u64().unwrap_or(0))),
        "cve.detected" => {
            package = format!("{} {}", text(&v["package"]["name"]), text(&v["package"]["version"]));
            let names = list(&v["cveAliases"]);
            ("Vulnerability seen".into(), format!("{}: {}", text(&v["severity"]), if names.is_empty() { list(&v["vulnerabilityIds"]) } else { names }))
        }
        "oa.detected" => ("Override note".into(), format!("{}: {}", text(&v["ruleId"]), text(&v["message"]))),
        "oa.fix.applied" => ("Override fixed".into(), format!("{}: {}", text(&v["ruleId"]), v["patches"].as_array().into_iter().flatten().map(told).collect::<Vec<_>>().join(", "))),
        "cve.fix.applied" => ("Vulnerability fixed".into(), format!("{} to {}", text(&v["fromVersion"]), text(&v["toVersion"]))),
        "error" => ("Refused".into(), text(&v["message"])),
        "verify.passed" => ("Verified".into(), String::new()),
        "verify.failed" => ("Not verified".into(), String::new()),
        "uanops.applied" => ("Installed and checked".into(), text(&v["summary"])),
        "uanops.put_back" => ("Put back".into(), text(&v["summary"])),
        "uanops.undone" => ("Undone".into(), text(&v["summary"])),
        "uanops.committed" => ("Committed".into(), format!("{} {}", text(&v["commit"]).chars().take(8).collect::<String>(), text(&v["summary"]))),
        // One of a newer version of the tool.
        other => (other.into(), text(&v["message"])),
    };
    let bad = matches!(kind, "error" | "verify.failed" | "uanops.put_back");
    Some(Entry { at_ms: crate::notices::ms(v["ts"].as_str()?)?, what, package, detail: detail.trim().into(), change, bad })
}

/// An edit to package.json, in words.
pub fn told(op: &Value) -> String {
    match op["op"].as_str() {
        Some("remove") => "override removed".into(),
        Some("move") => {
            let to: Vec<&str> = op["path"].as_str().unwrap_or_default().trim_start_matches('/').split('/').collect();
            format!("override moved to {}", to[..to.len().saturating_sub(1)].join("."))
        }
        Some("replace") => format!("override changed to {}", op["value"].as_str().unwrap_or("another version")),
        _ => "override replaced".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_words_of_the_tool() {
        let text = r#"{"ts":"2026-12-24T17:00:48.378Z","type":"oa.detected","schemaVersion":1,"ruleId":"OA009","severity":"low","package":"nanoid","message":"All contained"}
not json
{"ts":"2026-12-24T17:00:49.000Z","type":"oa.fix.applied","schemaVersion":1,"ruleId":"OA003","package":"ws","patches":[{"op":"move","from":"/overrides/ws","path":"/pnpm/overrides/ws"}]}
{"ts":"2026-12-24T17:00:50.000Z","type":"uanops.committed","commit":"0123456789abcdef","summary":"clean up"}
{"ts":"2026-12-24T17:00:51.000Z","type":"made.up.later","message":"hello"}"#;
        let all = entries(text);
        let said: Vec<_> = all.iter().map(|e| (e.what.as_str(), e.package.as_str(), e.detail.as_str(), e.change)).collect();
        assert_eq!(said, [("made.up.later", "", "hello", true), ("Committed", "", "01234567 clean up", true),
            ("Override fixed", "ws", "OA003: override moved to pnpm.overrides", true), ("Override note", "nanoid", "OA009: All contained", false)]);
        assert_eq!(all[3].at_ms % 60_000, 48_000);
    }
}
