//! What was changed in each project: one JSON object on a line. UanOps keeps its own record, with types that begin with
//! `uanops.`, and a security tool one in the tool's words. They are read as one list. UanOps once wrote into the tool's
//! record, so such lines are there too.
use crate::host::{Cancel, Host, Run};
use crate::packages::now_ms;
use crate::registry::Project;
use crate::store::Store;
use crate::tools::SCANNERS;
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

/// Whose record UanOps' own is, among those of the tools.
pub const OWN: &str = "uanops";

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

/// The commit the project is on; null without Git or a commit.
fn head(host: &dyn Host, p: &Project) -> Value {
    let run = Run::new(["git", "rev-parse", "--verify", "--quiet", "HEAD"]).cwd(&p.path).timeout(Duration::from_secs(20));
    host.run(&run, &Cancel::default()).ok().filter(|o| o.ok()).map(|o| o.stdout.trim().to_string()).filter(|c| !c.is_empty()).into()
}

/// Adds what UanOps did. A record that cannot be written is no reason to stop.
pub fn add(host: &dyn Host, store: &dyn Store, p: &Project, kind: &str, more: Value) {
    let mut line = json!({ "ts": crate::notices::iso(now_ms()), "type": format!("uanops.{kind}"), "schemaVersion": 2, "project": p.id, "on": head(host, p) });
    if let (Some(l), Some(m)) = (line.as_object_mut(), more.as_object()) {
        l.extend(m.clone());
    }
    let _ = store.add_record(OWN, &p.id, &line.to_string());
}

/// All records of a project as they were written, newest first. What a tool recorded stays when the tool is turned off.
pub fn lines(store: &dyn Store, project: &str) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    for id in SCANNERS.iter().filter(|t| t.mends()).map(|t| t.about().id).chain([OWN]) {
        all.extend(store.load_record(id, project)?.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()));
    }
    // Each is in order already, and what was written at the same moment stays so.
    all.sort_by_key(|v| v["ts"].as_str().and_then(crate::notices::ms));
    all.reverse();
    Ok(all)
}
pub fn history(store: &dyn Store, project: &str) -> Result<Vec<Entry>, String> {
    Ok(lines(store, project)?.iter().filter_map(entry).collect())
}

/// Newest first. A line that cannot be read is left out here; it stays in the file.
pub fn entries(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).filter_map(|v| entry(&v)).collect();
    all.reverse();
    all
}

/// The checks of an update in a few words. One that did not run is never among those that passed.
fn checked(v: &Value) -> String {
    let (mut passed, mut failed, mut as_before, mut not) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for c in v["checks"].as_array().into_iter().flatten() {
        match c["after"].as_bool() { Some(true) => &mut passed, Some(false) if c["before"] == false => &mut as_before, Some(false) => &mut failed, None => &mut not }.push(c["name"].as_str().unwrap_or("A check"));
    }
    not.extend(v["notRun"].as_array().into_iter().flatten().filter_map(Value::as_str));
    if passed.is_empty() && failed.is_empty() && as_before.is_empty() && not.is_empty() {
        // Before version 2, those that did not run were not written down.
        return if v["checks"].is_array() { "No checks ran".into() } else { String::new() };
    }
    let said = [("passed", passed), ("failed", failed), ("failed as before", as_before), ("not run", not)].into_iter().filter(|(_, l)| !l.is_empty()).map(|(how, l)| format!("{how}: {}", l.join(", "))).collect::<Vec<_>>().join("; ");
    said[..1].to_uppercase() + &said[1..]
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
        "uanops.applied" => {
            let all: Vec<&Value> = v["changes"].as_array().into_iter().flatten().collect();
            package = match all[..] { [one] => text(&one["package"]), [] => String::new(), _ => format!("{} packages", all.len()) };
            let steps: Vec<String> = all.iter().map(|c| {
                let to = c["now"].as_str().or(c["to"].as_str()).unwrap_or("latest");
                let step = c["mended"].as_str().map_or_else(|| c["from"].as_str().map_or(to.to_string(), |f| format!("{f} to {to}")), String::from);
                if all.len() == 1 { step } else { format!("{} {step}", text(&c["package"])) }
            }).collect();
            let what = if steps.is_empty() { text(&v["summary"]) } else { steps.join(", ") };
            let ran = v["checks"].as_array().is_some_and(|c| c.iter().any(|c| c["after"].is_boolean()));
            (if ran { "Installed and checked" } else { "Installed, not checked" }.into(), [what, checked(v)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". "))
        }
        "uanops.reinstalled" => ("Reinstalled".into(), [text(&v["summary"]), checked(v)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ")),
        "uanops.put_back" => ("Put back".into(), text(&v["summary"])),
        "uanops.undone" => ("Undone".into(), text(&v["summary"])),
        "uanops.committed" => ("Committed".into(), format!("{} {}", text(&v["commit"]).chars().take(8).collect::<String>(), text(&v["summary"]))),
        // One of a newer version of the tool.
        other => (other.into(), text(&v["message"])),
    };
    let bad = matches!(kind, "error" | "verify.failed" | "uanops.put_back") || kind == "uanops.applied" && v["checks"].as_array().into_iter().flatten().any(|c| c["after"] == false && c["before"] != false);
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

    #[test]
    fn one_list_from_uanops_and_the_tool_that_never_calls_a_missing_check_passed() {
        let tmp = crate::store::TempDir::new();
        let store = crate::store::JsonStore::new(tmp.0.clone());
        // As it was before: UanOps' own line in the tool's record.
        store.add_record("cve-lite", "app", r#"{"ts":"2026-12-24T17:00:01.000Z","type":"cve.detected","package":{"name":"ws","version":"1.0.0"},"severity":"high","cveAliases":["CVE-1"]}
{"ts":"2026-12-24T17:00:05.000Z","type":"uanops.applied","schemaVersion":1,"summary":"update ws","checks":[]}"#).unwrap();
        store.add_record(OWN, "app", r#"{"ts":"2026-12-24T17:00:03.000Z","type":"uanops.undone","schemaVersion":2,"summary":"update ws"}
{"ts":"2026-12-24T17:00:07.000Z","type":"uanops.applied","schemaVersion":2,"on":"abc","changes":[{"package":"ws","from":"1.0.0","to":"1.2.0","now":"1.2.1"}],"checks":[{"name":"Tests","before":true,"after":true},{"name":"Pages","before":null,"after":null},{"name":"Build","before":true,"after":false},{"name":"Types","before":false,"after":false}],"notRun":["Lint"]}"#).unwrap();
        let all = history(&store, "app").unwrap();
        let said: Vec<_> = all.iter().map(|e| (e.what.as_str(), e.package.as_str(), e.detail.as_str(), e.bad)).collect();
        assert_eq!(said, [("Installed and checked", "ws", "1.0.0 to 1.2.1. Passed: Tests; failed: Build; failed as before: Types; not run: Pages, Lint", true),
            ("Installed, not checked", "", "update ws. No checks ran", false), ("Undone", "", "update ws", false), ("Vulnerability seen", "ws 1.0.0", "high: CVE-1", false)]);
        assert!(history(&store, "other").unwrap().is_empty());
    }
}
