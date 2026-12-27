//! Deployments on Vercel, through the person's own `vercel` command where the project lives. It is signed in
//! there already, so UanOps keeps no token.
use crate::events::{Area, How, note};
use crate::host::{Cancel, End, Host, Output, Run, RunLog};
use crate::registry::Project;
use crate::store::Store;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

/// As many as are shown.
const MOST: usize = 20;
const LIST: Duration = Duration::from_secs(40);
/// It waits for the build on Vercel, which stops by itself at 45 minutes.
const DEPLOY: Duration = Duration::from_secs(50 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Waiting,
    Building,
    Ready,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Deployment {
    /// Starts with https://
    pub url: String,
    pub stage: Stage,
    /// `production`, `preview` or one the person made.
    pub target: String,
    pub at_ms: u64,
    pub branch: String,
    /// The first line of its commit message.
    pub title: String,
    /// Vercel made it because of a push.
    pub pushed: bool,
}

/// The name of the Vercel project a folder is linked to; None when it is not linked.
pub fn linked(host: &dyn Host, path: &str) -> Option<String> {
    let v: Value = serde_json::from_str(&host.read_file(&format!("{path}/.vercel/project.json")).ok()?).ok()?;
    v["projectId"].as_str().filter(|id| !id.is_empty())?;
    Some(v["projectName"].as_str().unwrap_or_default().into())
}

/// Newest first.
pub fn deployments(host: &dyn Host, p: &Project) -> Result<Vec<Deployment>, String> {
    must_be_linked(host, p)?;
    let out = host.run(&Run::new(["vercel", "ls", "--json"]).cwd(&p.path).timeout(LIST), &Cancel::default()).map_err(absent)?;
    if !out.ok() {
        return Err(why(&out, LIST));
    }
    parse(&out.stdout)
}

pub fn log_id(project: &str) -> String {
    format!("{project}.deploy")
}

/// Sends the folder as it is, also what is not committed, and waits until Vercel has built it. Returns the address.
pub fn deploy(host: &dyn Host, store: &dyn Store, p: &Project, production: bool) -> Result<String, String> {
    let to = if production { "to production" } else { "a preview" };
    let r = deploy_unseen(host, store, p, production);
    match &r {
        Ok(url) => note(store, Area::Projects, Some(&p.id), How::Done, &format!("Deployed {to}"), url),
        Err(e) => note(store, Area::Projects, Some(&p.id), How::Failed, &format!("Could not deploy {to}"), e),
    }
    r
}

fn deploy_unseen(host: &dyn Host, store: &dyn Store, p: &Project, production: bool) -> Result<String, String> {
    // With `--yes`, `vercel` would make a new project for a folder it does not know.
    must_be_linked(host, p)?;
    // An update halfway is not something to put online.
    let _lock = store.lock_patches(&p.id)?.ok_or("its packages are being changed, or it is being deployed already")?;
    let mut argv = vec!["vercel", "deploy", "--yes"];
    if production {
        argv.push("--prod");
    }
    let mut run = Run::new(argv.iter().copied()).cwd(&p.path).timeout(DEPLOY);
    run.log = Some(RunLog { id: log_id(&p.id), title: argv.join(" "), fresh: true });
    let out = host.run(&run, &Cancel::default()).map_err(absent)?;
    if !out.ok() {
        return Err(why(&out, DEPLOY));
    }
    address(&out.stdout).or_else(|| address(&out.stderr)).ok_or("Vercel did not say where it is; look at the list of deployments".into())
}

fn must_be_linked(host: &dyn Host, p: &Project) -> Result<(), String> {
    linked(host, &p.path).map(|_| ()).ok_or_else(|| "it is not linked to a Vercel project. Run `vercel link` in its folder first".into())
}

fn absent(e: String) -> String {
    if e.starts_with("could not start vercel") { "the `vercel` command is not installed where this project lives. `npm install -g vercel` installs it".into() } else { e }
}

fn why(out: &Output, limit: Duration) -> String {
    if out.end == End::TimedOut {
        return format!("no answer from Vercel in {}", if limit < Duration::from_secs(120) { format!("{} s", limit.as_secs()) } else { format!("{} minutes", limit.as_secs() / 60) });
    }
    let all = format!("{}\n{}", out.stdout, out.stderr);
    let low = all.to_lowercase();
    if ["login_required", "not logged in", "no existing credentials", "token is not valid", "token provided via"].iter().any(|w| low.contains(w)) {
        return "Vercel is not signed in where this project lives. Run `vercel login` in its terminal".into();
    }
    // Without a person at the keyboard, newer versions say it in JSON.
    if let Some(m) = all.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).find_map(|v| Some(v["message"].as_str()?.to_string())) {
        return m;
    }
    let said: Vec<&str> = all.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let bad: Vec<&str> = said.iter().copied().filter(|l| l.starts_with("Error")).take(4).collect();
    let pick = if bad.is_empty() { &said[said.len().saturating_sub(4)..] } else { &bad[..] };
    if pick.is_empty() { "it failed without a message".into() } else { pick.join("\n") }
}

/// The deployment's own address, not the page on vercel.com where it can be inspected.
fn address(said: &str) -> Option<String> {
    said.split(|c: char| c.is_whitespace() || "\"'<>(),\u{1b}".contains(c)).filter(|w| w.starts_with("https://"))
        .map(|w| w.trim_end_matches(['.', '/'])).rfind(|w| w["https://".len()..].split('/').next().is_some_and(|h| h.ends_with(".vercel.app"))).map(String::from)
}

fn parse(json: &str) -> Result<Vec<Deployment>, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "this version of `vercel` gives no list UanOps can read. `npm install -g vercel` updates it".to_string())?;
    let all = v["deployments"].as_array().or(v.as_array()).ok_or("the answer from `vercel` has no deployments in it")?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(all.iter().filter_map(|d| {
        let url = d["url"].as_str().filter(|u| !u.is_empty())?;
        let meta = |name: &str| ["github", "gitlab", "bitbucket"].iter().map(|g| text(&d["meta"][format!("{g}{name}")])).find(|s| !s.is_empty()).unwrap_or_default();
        Some(Deployment {
            url: if url.starts_with("https://") { url.into() } else { format!("https://{url}") },
            stage: match d["state"].as_str().or(d["readyState"].as_str()).unwrap_or_default() {
                "READY" => Stage::Ready,
                "ERROR" => Stage::Failed,
                "CANCELED" => Stage::Cancelled,
                "QUEUED" => Stage::Waiting,
                _ => Stage::Building,
            },
            target: Some(text(&d["target"])).filter(|t| !t.is_empty()).unwrap_or("preview".into()),
            at_ms: d["createdAt"].as_u64().or(d["created"].as_u64()).unwrap_or(0),
            branch: meta("CommitRef"),
            title: meta("CommitMessage").lines().next().unwrap_or_default().into(),
            pushed: !meta("Deployment").is_empty(),
        })
    }).take(MOST).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_new_and_old_versions() {
        let new = r#"{"contextName":"x","deployments":[
            {"url":"a.vercel.app","state":"READY","target":"production","createdAt":5,"meta":{"githubCommitRef":"main","githubCommitMessage":"Fix it\n\nmore","githubDeployment":"1"}},
            {"url":"https://b.vercel.app","readyState":"ERROR","target":null,"created":4,"meta":{}},
            {"state":"READY"}],"pagination":{}}"#;
        let l = parse(new).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], Deployment { url: "https://a.vercel.app".into(), stage: Stage::Ready, target: "production".into(), at_ms: 5, branch: "main".into(), title: "Fix it".into(), pushed: true });
        assert_eq!((l[1].url.as_str(), l[1].stage, l[1].target.as_str(), l[1].at_ms, l[1].pushed), ("https://b.vercel.app", Stage::Failed, "preview", 4, false));
        assert!(parse("[]").unwrap().is_empty());
        assert!(parse("Vercel CLI 20").is_err());
    }

    #[test]
    fn finds_the_address_and_not_the_page_about_it() {
        assert_eq!(address("Inspect: https://vercel.com/me/x/abc\nProduction: https://x-1.vercel.app [3s]\n").as_deref(), Some("https://x-1.vercel.app"));
        assert_eq!(address(r#"{"deployment":{"url":"https://x-2.vercel.app"}}"#).as_deref(), Some("https://x-2.vercel.app"));
        assert_eq!(address("https://evil.example/x.vercel.app"), None);
    }

    #[test]
    fn says_what_to_do() {
        let out = |stderr: &str| Output { end: End::Exited, code: Some(1), stdout: String::new(), stderr: stderr.into() };
        assert!(why(&out(r#"{"status":"error","reason":"login_required","message":"You're not logged in."}"#), LIST).contains("vercel login"));
        assert_eq!(why(&out(r#"{"status":"error","message":"No such team."}"#), LIST), "No such team.");
        assert_eq!(why(&out("Uploading\nError: Command \"next build\" exited with 1\nmore"), LIST), "Error: Command \"next build\" exited with 1");
        assert!(absent("could not start vercel: x".into()).contains("npm install -g vercel"));
    }

    /// Says yes to everything, and remembers what it was asked to run.
    struct Fake(bool, std::sync::Mutex<Vec<String>>);
    impl Host for Fake {
        fn run(&self, r: &Run, _: &Cancel) -> Result<Output, String> {
            self.1.lock().unwrap().push(r.argv.join(" "));
            Ok(Output { end: End::Exited, code: Some(0), stdout: "https://app-1.vercel.app".into(), stderr: String::new() })
        }
        fn read_file(&self, path: &str) -> Result<String, String> {
            if self.0 && path == "/x/app/.vercel/project.json" { Ok(r#"{"projectId":"p","orgId":"o","projectName":"app"}"#.into()) } else { Err("no such file".into()) }
        }
        fn is_dir(&self, _: &str) -> Result<bool, String> { unreachable!() }
        fn files(&self, _: &crate::host::files::Files) -> Result<Value, String> { unreachable!() }
        fn port_open(&self, _: u16) -> Result<bool, String> { unreachable!() }
        fn start(&self, _: &crate::host::Service) -> Result<crate::host::ServiceState, String> { unreachable!() }
        fn stop(&self, _: &str, _: Duration) -> Result<crate::host::Stopped, String> { unreachable!() }
        fn services(&self) -> Result<Vec<crate::host::ServiceState>, String> { unreachable!() }
        fn log(&self, _: &str, _: u64) -> Result<String, String> { unreachable!() }
    }

    #[test]
    fn deploys_only_a_linked_folder_and_to_production_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("uanops-vercel-{}", std::process::id()));
        let store = crate::store::JsonStore::new(dir.clone());
        let p: Project = serde_json::from_str(r#"{"id":"app","name":"App","path":"/x/app","port":3000,"category":"T"}"#).unwrap();
        let no = Fake(false, Default::default());
        assert!(deploy(&no, &store, &p, true).unwrap_err().contains("vercel link"));
        assert!(no.1.lock().unwrap().is_empty());
        let yes = Fake(true, Default::default());
        assert_eq!(deploy(&yes, &store, &p, false).unwrap(), "https://app-1.vercel.app");
        deploy(&yes, &store, &p, true).unwrap();
        let held = store.lock_patches("app").unwrap();
        assert!(deploy(&yes, &store, &p, true).unwrap_err().contains("being changed"));
        drop(held);
        assert_eq!(*yes.1.lock().unwrap(), ["vercel deploy --yes", "vercel deploy --yes --prod"]);
        assert_eq!(store.events().iter().rev().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["Could not deploy to production", "Deployed a preview", "Deployed to production", "Could not deploy to production"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
