//! Gitleaks: https://github.com/gitleaks/gitleaks
//! Looks for passwords and keys in commits before they are pushed. Off unless someone turns it on. Then a push only goes
//! through when it has looked: one that is missing, fails or saw nothing of the commits holds the push back.
//! What it finds is never kept or shown, only where it is.
use crate::host::files::{self, Files};
use crate::host::{Cancel, End, Host, Run};
use crate::packages::now_ms;
use crate::project::must;
use crate::registry::Project;
use crate::store::Store;
use crate::tools::About;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// Not an npm package: one program, from its own releases.
pub static GITLEAKS: About = About {
    id: "gitleaks",
    name: "Gitleaks",
    does: "Looks for passwords and keys in commits before a push",
    network: "Looks on your computer and sends nothing",
    package: "",
    version: "8.30.1",
    lock: "",
    bin: "gitleaks",
};
/// Of the version UanOps was tried with: the end of the file's name, and its SHA-256.
const FILES: [(&str, &str); 5] = [
    ("linux_x64.tar.gz", "551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb"),
    ("linux_arm64.tar.gz", "e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080"),
    ("windows_x64.zip", "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e"),
    ("darwin_x64.tar.gz", "dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709"),
    ("darwin_arm64.tar.gz", "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5"),
];
const RELEASES: &str = "https://api.github.com/repos/gitleaks/gitleaks/releases?per_page=20";
const SHORT: Duration = Duration::from_secs(30);
const LONG: Duration = Duration::from_secs(300);
/// Its exit code for "found something", apart from the 1 of a failure.
const FOUND: i32 = 7;

/// Where something that looks like a secret is. Never what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leak {
    /// Such as "github-pat".
    pub rule: String,
    pub file: String,
    pub line: u64,
    pub commit: String,
    /// The same for the same find in the same commit.
    pub id: String,
}
impl Leak {
    pub fn place(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
    pub fn short(&self) -> &str {
        self.commit.get(..7).unwrap_or(&self.commit)
    }
}

/// For a message.
pub fn says(found: &[Leak]) -> String {
    const MOST: usize = 5;
    let mut all: Vec<String> = found.iter().take(MOST).map(|l| format!("{} ({}, commit {})", l.place(), l.rule, l.short())).collect();
    if found.len() > MOST {
        all.push(format!("and {} more", found.len() - MOST));
    }
    format!("Gitleaks found {} in the commits to push, so nothing was pushed:\n{}", count(found.len()), all.join("\n"))
}
pub fn count(n: usize) -> String {
    if n == 1 { "1 possible secret".into() } else { format!("{n} possible secrets") }
}

fn folder(host: &dyn Host) -> Result<String, String> {
    Ok(format!("{}/tools/{}", files::ask::<String>(host, &Files::Data)?, GITLEAKS.id))
}
fn program(host: &dyn Host, version: &str) -> Result<String, String> {
    Ok(format!("{}/{version}/gitleaks{}", folder(host)?, if host.windows() { ".exe" } else { "" }))
}
fn is_version(v: &str) -> bool {
    !v.is_empty() && v.split('.').all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The version UanOps installed there. A copy of the person's own does not count: its version has to be known.
pub fn version(host: &dyn Host) -> Result<Option<String>, String> {
    let now: Option<String> = files::ask(host, &Files::Tail { path: format!("{}/current", folder(host)?), max: 100 })?;
    let Some(v) = now.map(|v| v.trim().to_string()).filter(|v| is_version(v)) else { return Ok(None) };
    Ok(files::which(host, program(host, &v)?)?.map(|_| v))
}

fn asset(host: &dyn Host) -> Result<&'static str, String> {
    if host.windows() {
        return Ok(FILES[2].0);
    }
    let says = host.run(&Run::new(["uname", "-sm"]), &Cancel::default())?.stdout;
    match says.trim() {
        "Linux x86_64" => Ok(FILES[0].0),
        "Linux aarch64" => Ok(FILES[1].0),
        "Darwin x86_64" => Ok(FILES[3].0),
        "Darwin arm64" => Ok(FILES[4].0),
        other => Err(format!("there is no Gitleaks for this kind of computer ({other})")),
    }
}
fn releases(host: &dyn Host, cancel: &Cancel) -> Result<Value, String> {
    let out = host.run(&Run::new(["curl", "-sS", "--fail", "--max-time", "20", "-A", crate::SLUG, RELEASES]).timeout(Duration::from_secs(25)), cancel)?;
    if !out.ok() {
        return Err(format!("GitHub could not be asked about Gitleaks: {}", out.stderr.lines().next().unwrap_or("no answer").trim()));
    }
    serde_json::from_str(&out.stdout).map_err(|_| "GitHub's answer about Gitleaks could not be read".into())
}
/// Finished releases that have this file with a checksum: version, checksum, and when it came out.
fn known<'a>(list: &'a Value, file: &str) -> Vec<(&'a str, &'a str, u64)> {
    list.as_array().into_iter().flatten().filter(|r| r["draft"] == false && r["prerelease"] == false)
        .filter_map(|r| {
            let v = r["tag_name"].as_str()?.trim_start_matches('v');
            let name = format!("gitleaks_{v}_{file}");
            let sum = r["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?["digest"].as_str()?.strip_prefix("sha256:")?;
            let out = r["published_at"].as_str().and_then(crate::notices::ms)?;
            (is_version(v) && sum.len() == 64).then_some((v, sum, out))
        }).collect()
}
pub fn newer(host: &dyn Host, now: &str, cancel: &Cancel) -> Result<crate::tools::Newer, String> {
    let list = releases(host, cancel)?;
    Ok(crate::tools::sift(known(&list, asset(host)?).into_iter().map(|x| (x.0, x.2)), GITLEAKS.version, now, now_ms()))
}

/// Puts this version there. The one before stays in use until the new one has shown that it starts.
pub fn install(host: &dyn Host, to: &str, cancel: &Cancel) -> Result<(), String> {
    let file = asset(host)?;
    let sum = if to == GITLEAKS.version { FILES.iter().find(|f| f.0 == file).unwrap().1.to_string() } else {
        let list = releases(host, cancel)?;
        known(&list, file).into_iter().find(|x| x.0 == to).ok_or(format!("GitHub has no checksum for Gitleaks {to}"))?.1.to_string()
    };
    let (d, place) = (folder(host)?, format!("{}/{to}", folder(host)?));
    let result = fetch(host, to, file, &sum, &place, cancel);
    if let Err(e) = result {
        // One that is in use was replaced only if it was broken.
        let _ = files::remove(host, place);
        return Err(e);
    }
    files::write(host, format!("{d}/current"), to)?;
    for old in files::ask::<Vec<String>>(host, &Files::Names { path: d.clone() })?.into_iter().filter(|n| n != to && is_version(n)) {
        let _ = files::remove_in(host, d.clone(), old);
    }
    Ok(())
}
fn fetch(host: &dyn Host, to: &str, file: &str, sum: &str, place: &str, cancel: &Cancel) -> Result<(), String> {
    let run = |argv: &[&str], what: &str| {
        let out = host.run(&Run::new(argv.iter().copied()).timeout(LONG), cancel)?;
        match out.end {
            End::Exited if out.ok() => Ok(out.stdout),
            End::Cancelled => Err("cancelled".to_string()),
            End::TimedOut => Err(format!("{what} took too long")),
            End::Exited => Err(format!("{what} did not work: {}", out.stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("no reason given").trim())),
        }
    };
    files::remove(host, place)?;
    files::ask::<()>(host, &Files::CreateFolder { path: place.into() })?;
    let packed = format!("{place}/{file}");
    run(&["curl", "-sSL", "--fail", "--proto", "=https", "--max-time", "280", "-o", &packed,
        &format!("https://github.com/gitleaks/gitleaks/releases/download/v{to}/gitleaks_{to}_{file}")], "downloading Gitleaks")?;
    if files::ask::<String>(host, &Files::Sha256 { path: packed.clone() })? != sum {
        return Err("the download of Gitleaks does not have the right checksum, so it was thrown away".into());
    }
    // Git for Windows brings a `tar` that cannot read this.
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
    let (tar, name) = if host.windows() { (format!("{windows}\\System32\\tar.exe"), "gitleaks.exe") } else { ("tar".into(), "gitleaks") };
    run(&[&tar, "-xf", &packed, "-C", place, name], "unpacking Gitleaks")?;
    files::remove(host, packed)?;
    let said = run(&[&program(host, to)?, "version"], "starting Gitleaks")?;
    if said.trim() == to { Ok(()) } else { Err(format!("Gitleaks {to} does not start as it should")) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// What a push from here would send.
    ToPush,
    /// Every commit of every branch.
    All,
}

/// Looks through the commits. Err when it cannot tell, which is not the same as finding nothing.
pub fn look(host: &dyn Host, store: &dyn Store, p: &Project, reach: Reach, cancel: &Cancel) -> Result<Vec<Leak>, String> {
    let rules = store.load_settings()?.rules;
    let v = version(host)?.ok_or("Gitleaks is not installed where this project lives. Install it in Settings, under Security tools, or turn it off there.")?;
    let git = |argv: &[&str]| must(host, &p.path, &[&["git"], argv].concat(), SHORT);
    // Other projects in the same repository are pushed along with this one.
    let root = git(&["rev-parse", "--show-toplevel"])?.trim_end_matches(['\n', '\r']).to_string();
    let revs: Vec<String> = match reach {
        Reach::All => vec!["--all".into()],
        Reach::ToPush => {
            let remote = remote(&git);
            vec!["HEAD".into(), "--not".into(), format!("--remotes={remote}")]
        }
    };
    let revs: Vec<&str> = revs.iter().map(String::as_str).collect();
    if git(&[&["rev-list", "--count"], &revs[..]].concat())?.trim() == "0" {
        return Ok(Vec::new());
    }
    // It reads what `git log` prints, and sees nothing when the person's own settings change how that looks.
    let opts = [&["--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/", "--pretty=medium", "--no-show-signature"], &revs[..]].concat().join(" ");
    let run = Run::new([program(host, &v)?, "git".into(), "--no-color".into(), "--no-banner".into(), "--redact".into(), format!("--exit-code={FOUND}"),
        "--report-format=json".into(), "--report-path=-".into(), format!("--log-opts={opts}")].into_iter()
        // Encoded text can hold encoded text, up to this deep.
        .chain(rules.encoded.then(|| "--max-decode-depth=5".into())).chain(rules.strict.then(|| "--ignore-gitleaks-allow".into())).chain([".".into()])).cwd(&root).timeout(LONG);
    let out = host.run(&run, cancel)?;
    match out.end {
        End::Cancelled => return Err("cancelled".into()),
        End::TimedOut => return Err("Gitleaks took too long".into()),
        End::Exited => {}
    }
    let (found, scanned) = read(out.code, &out.stdout, &out.stderr)?;
    // It also says 0 when commits only delete, rename or hold pictures.
    if scanned == 0 && git(&[&["log", "--no-merges", "--no-ext-diff", "--no-textconv", "--no-show-signature", "--format=", "--numstat"], &revs[..]].concat())?.lines().any(|l| l.split('\t').next().and_then(|n| n.parse::<u64>().ok()).is_some_and(|n| n > 0)) {
        return Err("Gitleaks saw nothing of the commits, so it cannot tell whether there is a secret in them".into());
    }
    Ok(found)
}
/// Where `git push` sends this branch.
fn remote(git: &impl Fn(&[&str]) -> Result<String, String>) -> String {
    let branch = git(&["branch", "--show-current"]).unwrap_or_default();
    let set = |key: &str| git(&["config", "--get", key]).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && !v.contains(char::is_whitespace));
    let branch = branch.trim();
    // Without a branch to follow, UanOps itself pushes to `origin`.
    if git(&["rev-parse", "--abbrev-ref", "@{upstream}"]).is_err() {
        return "origin".into();
    }
    set(&format!("branch.{branch}.pushRemote")).or_else(|| set("remote.pushDefault")).or_else(|| set(&format!("branch.{branch}.remote"))).unwrap_or("origin".into())
}
/// What it found, and how many commits it says it looked at.
fn read(code: Option<i32>, printed: &str, log: &str) -> Result<(Vec<Leak>, u64), String> {
    let failed = |why: &str| format!("Gitleaks could not look: {why}");
    if let Some(l) = log.lines().find(|l| l.contains(" ERR ") || l.contains(" FTL ")) {
        return Err(failed(l.split_once(" ERR ").or(l.split_once(" FTL ")).map_or(l, |x| x.1).trim()));
    }
    if ![Some(0), Some(FOUND)].contains(&code) {
        return Err(failed(log.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("no reason given").trim()));
    }
    let scanned = log.lines().find_map(|l| l.split_once(" commits scanned").and_then(|x| x.0.split_whitespace().last()?.parse().ok())).ok_or_else(|| failed("it does not say what it looked at"))?;
    let list: Vec<Value> = serde_json::from_str(printed).map_err(|_| failed("its report could not be read"))?;
    let text = |v: &Value, k: &str| v[k].as_str().map(String::from).ok_or_else(|| failed("its report could not be read"));
    let mut all = list.iter().map(|v| Ok(Leak { rule: text(v, "RuleID")?, file: text(v, "File")?, line: v["StartLine"].as_u64().unwrap_or(0), commit: text(v, "Commit")?, id: text(v, "Fingerprint")? })).collect::<Result<Vec<_>, String>>()?;
    if all.is_empty() != (code == Some(0)) {
        return Err(failed("its report does not fit its answer"));
    }
    all.sort_by(|a, b| (&a.file, a.line, &a.id).cmp(&(&b.file, b.line, &b.id)));
    all.dedup();
    Ok((all, scanned))
}

/// What stands in the way of a push. Nothing when it is turned off.
pub fn before_push(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<Vec<Leak>, String> {
    if !store.load_settings()?.gitleaks {
        return Ok(Vec::new());
    }
    look(host, store, p, Reach::ToPush, &Cancel::default()).map_err(|e| format!("{e}\nNothing was pushed."))
}
/// The same where nobody can be asked about what it found.
pub fn clear(host: &dyn Host, store: &dyn Store, p: &Project) -> Result<(), String> {
    let found = before_push(host, store, p)?;
    if found.is_empty() { Ok(()) } else { Err(says(&found)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn no_answer_is_not_a_clean_one() {
        let ok = "4:04AM INF 2 commits scanned.\n4:04AM INF no leaks found\n";
        assert_eq!(read(Some(0), "[]", ok), Ok((vec![], 2)));
        let one = json!([{ "RuleID": "github-pat", "File": "a.js", "StartLine": 2, "Commit": "c59f4b746f", "Fingerprint": "f", "Secret": "REDACTED" }]).to_string();
        let (all, _) = read(Some(FOUND), &one, ok).unwrap();
        assert_eq!((all[0].place(), all[0].short()), ("a.js:2".to_string(), "c59f4b7"));
        assert!(says(&all).contains("1 possible secret") && !says(&all).contains("REDACTED"));
        for (code, out, log) in [(Some(0), "[]", "4:02AM ERR [git] fatal: bad revision\n4:02AM INF 0 commits scanned."), (Some(1), "", "panic"), (None, "", ""), (Some(0), "", ok), (Some(FOUND), "[]", ok), (Some(0), one.as_str(), ok), (Some(0), "[]", "")] {
            assert!(read(code, out, log).is_err(), "{code:?} {out} {log}");
        }
    }

    #[test]
    fn only_finished_releases_with_a_checksum_count() {
        let sum = "a".repeat(64);
        let r = |v: &str, at: &str, pre: bool, sum: Value| json!({ "tag_name": format!("v{v}"), "draft": false, "prerelease": pre, "published_at": at, "assets": [{ "name": format!("gitleaks_{v}_linux_x64.tar.gz"), "digest": sum }] });
        let good = json!(format!("sha256:{sum}"));
        let list = json!([r("9.0.0", "2026-12-26T00:00:00Z", false, good.clone()), r("8.40.0", "2026-12-01T00:00:00Z", true, good.clone()), r("8.39.0", "2026-12-01T00:00:00Z", false, Value::Null),
            r("8.31.0", "2026-12-01T00:00:00Z", false, good.clone()), r("8/../x", "2026-12-01T00:00:00Z", false, good)]);
        let ms = |t: &str| crate::notices::ms(t).unwrap();
        let all = known(&list, "linux_x64.tar.gz");
        assert_eq!(all, [("9.0.0", sum.as_str(), ms("2026-12-26T00:00:00Z")), ("8.31.0", sum.as_str(), ms("2026-12-01T00:00:00Z"))]);
        assert!(known(&list, "windows_x64.zip").is_empty());
        let n = crate::tools::sift(all.into_iter().map(|x| (x.0, x.2)), "8.30.0", "8.30.0", ms("2026-12-27T00:00:00Z"));
        assert_eq!((n.to.as_deref(), n.soon.map(|x| x.version)), (Some("8.31.0"), Some("9.0.0".into())), "a new one waits, and is told");
    }

    #[cfg(unix)]
    mod with_git {
        use super::*;
        use crate::host::LocalHost;
        use crate::project::{Pushed, Task, push, task};
        use crate::settings::{Change, change};
        use crate::store::{JsonStore, TempDir};

        /// Takes the word "hunter" for a secret.
        const FAKE: &str = r#"#!/bin/sh
[ "$1" = version ] && { echo 8.30.1; exit; }
echo "$*" > "$0.asked"
for a; do case "$a" in --log-opts=*) o=${a#*=};; esac; done
n=0; out=
for c in $(git log --format=%H ${o##*b/ --pretty=medium --no-show-signature}); do
  n=$((n+1)); git show "$c" | grep -q '^+.*hunter' && out="$out,{\"RuleID\":\"word\",\"File\":\"a.txt\",\"StartLine\":1,\"Commit\":\"$c\",\"Fingerprint\":\"$c\"}"
done
[ -e "$0.blind" ] && n=0 && out=
echo "1:00AM INF $n commits scanned." >&2
echo "[${out#,}]"
[ -z "$out" ] || exit 7
"#;
        struct Rig { tmp: TempDir, host: LocalHost, store: JsonStore, p: Project }
        impl Rig {
            fn sh(&self, script: &str) -> String {
                let out = std::process::Command::new("sh").args(["-c", &crate::store::script(script)]).current_dir(self.tmp.0.join("app")).output().unwrap();
                assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
                String::from_utf8(out.stdout).unwrap().trim().into()
            }
            fn commit(&self, text: &str) {
                self.sh(&format!("echo '{text}' >> a.txt; git add -A; git commit -qm x"));
            }
            fn there(&self) -> String {
                self.sh("git --git-dir=../remote.git rev-parse -q --verify main || true")
            }
            fn push(&self, seen: &[String]) -> Result<Pushed, String> {
                push(&self.host, &self.store, &self.p, seen)
            }
            fn fake(&self) {
                let d = folder(&self.host).unwrap();
                self.sh(&format!("mkdir -p '{d}/8.30.1' && printf 8.30.1 > '{d}/current'"));
                std::fs::write(format!("{d}/8.30.1/gitleaks"), FAKE).unwrap();
                self.sh(&format!("chmod +x '{d}/8.30.1/gitleaks'"));
            }
        }
        fn rig() -> Rig {
            let tmp = TempDir::new();
            std::fs::create_dir_all(tmp.0.join("app")).unwrap();
            let p = serde_json::from_value(json!({ "id": "app", "name": "App", "path": tmp.0.join("app"), "port": 3000, "category": "X" })).unwrap();
            let r = Rig { host: LocalHost::at(tmp.0.join("host")), store: JsonStore::new(tmp.0.join("data")), tmp, p };
            r.sh("git init -q -b main; git config user.name T; git config user.email t@example.com; git config commit.gpgsign false; git init -q --bare -b main ../remote.git; git remote add origin ../remote.git");
            r.commit("one");
            r
        }

        #[test]
        fn a_push_waits_until_it_has_been_looked_at() {
            let r = rig();
            assert_eq!(r.push(&[]), Ok(Pushed::Done), "it is off");
            change(&r.store, &Change::Leaks(true)).unwrap();
            r.commit("two");
            let before = r.there();
            assert!(r.push(&[]).unwrap_err().contains("not installed"));
            r.fake();
            r.commit("password hunter2");
            let Ok(Pushed::Held(found)) = r.push(&[]) else { panic!() };
            assert_eq!((found.len(), r.there()), (1, before.clone()));
            assert!(task(&r.host, &r.store, &r.p, &Task::Push).unwrap_err().contains("a.txt:1"));
            // Taking it out again leaves it in the commit before.
            r.sh("sed -i /hunter/d a.txt; git commit -qam gone");
            assert!(matches!(r.push(&[]), Ok(Pushed::Held(_))));
            // What was seen may go, and only that.
            r.commit("another hunter");
            let seen: Vec<String> = found.iter().map(|l| l.id.clone()).collect();
            let Ok(Pushed::Held(more)) = r.push(&seen) else { panic!() };
            assert_eq!((more.len(), r.there()), (2, before));
            assert_eq!(r.push(&more.iter().map(|l| l.id.clone()).collect::<Vec<_>>()), Ok(Pushed::Done));
            assert_eq!(r.there(), r.sh("git rev-parse HEAD"));
            // What the remote has is not asked about again.
            r.commit("three");
            assert_eq!(look(&r.host, &r.store, &r.p, Reach::ToPush, &Cancel::default()), Ok(vec![]));
            assert_eq!(look(&r.host, &r.store, &r.p, Reach::All, &Cancel::default()).unwrap().len(), 2);
            let asked = || std::fs::read_to_string(format!("{}.asked", program(&r.host, "8.30.1").unwrap())).unwrap();
            assert!(!asked().contains("decode") && !asked().contains("allow"));
            for name in ["gitleaks-encoded", "gitleaks-strict"] {
                change(&r.store, &Change::parse(name, "on").unwrap()).unwrap();
            }
            r.commit("four");
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
            assert!(asked().contains("--max-decode-depth=5 --ignore-gitleaks-allow ."), "{}", asked());
        }

        #[test]
        fn nothing_passes_a_find_when_settings_say_so() {
            let r = rig();
            for name in ["gitleaks", "gitleaks-block"] {
                change(&r.store, &Change::parse(name, "on").unwrap()).unwrap();
            }
            assert!(r.push(&[]).unwrap_err().contains("not installed"));
            r.fake();
            r.commit("password hunter2");
            let Ok(Pushed::Held(found)) = r.push(&[]) else { panic!() };
            let seen: Vec<String> = found.iter().map(|l| l.id.clone()).collect();
            assert_eq!((r.push(&seen), r.there()), (Ok(Pushed::Held(found)), String::new()));
            r.sh("sed -i s/hunter2/gone/ a.txt; git commit -qa --amend -m clean");
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
            // It says nothing about pushes that Gitleaks does not look at.
            change(&r.store, &Change::Leaks(false)).unwrap();
            r.commit("password hunter2");
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
        }

        #[test]
        fn one_that_sees_nothing_holds_the_push() {
            let r = rig();
            change(&r.store, &Change::Leaks(true)).unwrap();
            r.fake();
            r.sh(&format!("touch '{}.blind'", program(&r.host, "8.30.1").unwrap()));
            assert!(r.push(&[]).unwrap_err().contains("saw nothing"));
            assert_eq!(r.there(), "");
            r.sh(&format!("rm '{}.blind'", program(&r.host, "8.30.1").unwrap()));
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
            // Commits without new text are fine.
            r.sh("git rm -q a.txt; git commit -qm gone; git commit -q --allow-empty -m empty");
            r.sh(&format!("touch '{}.blind'", program(&r.host, "8.30.1").unwrap()));
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
        }

        /// Downloads the real one: `cargo test -- --ignored the_real_gitleaks`.
        #[test]
        #[ignore]
        fn the_real_gitleaks_is_installed_and_sees_through_odd_settings() {
            let r = rig();
            install(&r.host, GITLEAKS.version, &Cancel::default()).unwrap();
            assert_eq!(version(&r.host).unwrap().as_deref(), Some(GITLEAKS.version));
            newer(&r.host, "8.0.0", &Cancel::default()).unwrap().to.unwrap();
            change(&r.store, &Change::Leaks(true)).unwrap();
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
            let key = format!("ghp_{}", "x7Kq2LmZ9vRt4WbY8nPc3HsD6fGj1TaE5uVo");
            r.commit(&format!("const token = \"{key}\";"));
            for odd in ["color.ui always", "diff.noprefix true", "diff.mnemonicPrefix true", "diff.external /bin/true", "format.pretty oneline"] {
                r.sh(&format!("git config {odd}"));
                let Ok(Pushed::Held(l)) = r.push(&[]) else { panic!("{odd}") };
                assert_eq!((l[0].rule.as_str(), l[0].file.as_str()), ("github-pat", "a.txt"), "{odd}");
                assert!(!serde_json::to_string(&l).unwrap().contains(&key));
            }
            assert!(!r.store.events().iter().any(|e| format!("{e:?}").contains(&key)));
            // The way that is left when nothing can be let through.
            for name in ["gitleaks-block", "gitleaks-strict"] {
                change(&r.store, &Change::parse(name, "on").unwrap()).unwrap();
            }
            let Ok(Pushed::Held(l)) = r.push(&[]) else { panic!() };
            assert!(matches!(r.push(&[l[0].id.clone()]), Ok(Pushed::Held(_))));
            std::fs::write(r.tmp.0.join("app/.gitleaksignore"), l.iter().map(|l| l.id.clone() + "\n").collect::<String>()).unwrap();
            assert_eq!(r.push(&[]), Ok(Pushed::Done));
        }
    }
}
