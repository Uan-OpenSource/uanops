//! Whether a newer UanOps has been published. Only asks; nothing is downloaded or installed.
use crate::packages::compare;
use serde::Serialize;
use serde_json::Value;
use std::process::{Command, Stdio};

/// The public repository, by its number: that stays when it is renamed or moved. See `docs/releasing.md`.
const RELEASES: &str = "https://api.github.com/repositories/1513275352/releases?per_page=30";
/// Not the same as having the newest one.
const NOTHING: &str = "No finished version of UanOps has been published yet, so there is nothing to compare this one with.";
/// A release counts once it carries this program.
const FILE: &str = "uanops";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    /// Its page, to read about it and download it.
    pub url: String,
}

/// The newest release above `running`, if there is one.
pub fn newer(running: &str) -> Result<Option<Release>, String> {
    // Lets the check be tried against a local file.
    let url = std::env::var("UANOPS_RELEASES_URL").unwrap_or_else(|_| RELEASES.into());
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--fail", "--location", "--proto", "=https,file,http", "--proto-redir", "=https", "--max-time", "15", "-A", crate::SLUG, "-H", "Accept: application/vnd.github+json", &url]).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("could not run curl: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        // GitHub's answer for a repository that is private or not there yet.
        if why.contains("error: 404") {
            return Err(NOTHING.into());
        }
        return Err(format!("could not reach the release list: {}", why.lines().next().unwrap_or("no answer").trim()));
    }
    let list: Value = serde_json::from_slice(&out.stdout).map_err(|_| "the release list could not be read".to_string())?;
    pick(&list, running)
}

fn pick(list: &Value, running: &str) -> Result<Option<Release>, String> {
    let all = list.as_array().ok_or("the release list could not be read")?;
    let flag = |r: &Value, k: &str| r[k].as_bool().unwrap_or(false);
    let published: Vec<Release> = all.iter()
        .filter(|r| !flag(r, "draft") && !flag(r, "prerelease"))
        .filter(|r| r["assets"].as_array().is_some_and(|a| a.iter().any(|f| f["name"].as_str().is_some_and(|n| n.starts_with(FILE)))))
        .filter_map(|r| Some(Release { version: r["tag_name"].as_str()?.trim_start_matches('v').into(), url: r["html_url"].as_str()?.into() }))
        .collect();
    if published.is_empty() {
        return Err(NOTHING.into());
    }
    Ok(published.into_iter().filter(|r| compare(&r.version, running).is_gt()).max_by(|a, b| compare(&a.version, &b.version)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_newer_releases_of_this_program_count() {
        let r = |tag: &str, file: &str, pre: bool| json!({ "tag_name": tag, "html_url": format!("https://x/{tag}"), "prerelease": pre, "draft": false, "assets": [{ "name": file }] });
        let web = json!({ "tag_name": "v0.20.1", "html_url": "https://x", "assets": [] });
        let list = json!([web, r("v0.2.0", "uanops.exe", false), r("v0.10.0", "uanops.exe", false), r("v0.11.0", "uanops.exe", true), r("v9.0.0", "other.zip", false)]);
        assert_eq!(pick(&list, "0.1.0-dev").unwrap().unwrap(), Release { version: "0.10.0".into(), url: "https://x/v0.10.0".into() });
        assert_eq!(pick(&list, "0.10.0").unwrap(), None);
        assert_eq!(pick(&json!([r("v0.1.0", "uanops.exe", false)]), "0.1.0-dev").unwrap().unwrap().version, "0.1.0", "a finished version follows its own pre-release");
        assert_eq!(pick(&json!([web, r("v0.9.0", "uanops.exe", true)]), "0.1.0-dev"), Err(NOTHING.into()), "that is not being up to date");
        assert_eq!(pick(&json!([r("v0.1.17", "uanops-0.1.17-windows-x64.zip", false)]), "0.1.17").unwrap(), None);
        assert_eq!(pick(&json!([r("v0.1.18", "uanops-0.1.18-windows-x64.zip", false)]), "0.1.9").unwrap().unwrap().version, "0.1.18");
        assert!(pick(&json!({ "message": "rate limited" }), "0.1.0").is_err());
    }
}
