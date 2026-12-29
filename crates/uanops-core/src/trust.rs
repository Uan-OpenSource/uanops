//! What in a folder makes Git start programs of its choice. A clone cannot bring this, because Git writes `.git/config`
//! itself; an archive or a copied folder can. Then only looking at the project would run them, so the person is asked first.
use crate::host::files::{Files, ask};
use crate::host::{Cancel, Host, Run};
use std::time::Duration;

/// Settings that name a program Git starts when it is asked for a status, a difference or news from the remote.
fn starts(key: &str) -> bool {
    let (first, last) = (key.split('.').next().unwrap_or_default(), key.rsplit('.').next().unwrap_or_default());
    match first {
        "core" => ["core.sshcommand", "core.gitproxy", "core.askpass"].contains(&key),
        "filter" => ["clean", "smudge", "process"].contains(&last),
        "diff" => ["external", "command", "textconv"].contains(&last),
        "credential" => last == "helper",
        "remote" => ["uploadpack", "receivepack", "vcs"].contains(&last),
        "protocol" => last == "allow",
        _ => false,
    }
}

/// What more to ask about when a folder comes from elsewhere: programs that Git starts for a commit or a merge, or in the
/// person's own terminal, and what makes it work in another folder. In a folder of one's own all of this is common.
fn starts_later(key: &str, value: &str) -> bool {
    let (first, last) = (key.split('.').next().unwrap_or_default(), key.rsplit('.').next().unwrap_or_default());
    match first {
        "core" => ["core.hookspath", "core.worktree", "core.editor", "core.pager"].contains(&key)
            || key == "core.fsmonitor" && !["true", "false", "1", "0", "yes", "no", "on", "off"].contains(&value.to_ascii_lowercase().as_str()),
        "gpg" => last == "program" || last == "defaultkeycommand",
        "merge" => last == "driver",
        "mergetool" | "difftool" | "browser" | "man" => ["cmd", "path"].contains(&last),
        "sequence" => last == "editor",
        "pager" => true,
        "alias" | "submodule" => value.trim_start().starts_with('!'),
        "interactive" => last == "difffilter",
        _ => false,
    }
}

/// `git config --list --show-scope -z`: a scope, then the key and its value on a line each. Only what the folder itself says.
fn named(out: &str, all: bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut parts = out.split('\0');
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        // What `git lfs install --local` writes.
        let usual = key.starts_with("filter.lfs.") && ["git-lfs clean -- %f", "git-lfs smudge -- %f", "git-lfs filter-process"].contains(&value);
        if ["local", "worktree"].contains(&scope) && (starts(&key.to_ascii_lowercase()) || all && starts_later(&key.to_ascii_lowercase(), value)) && !value.is_empty() && !usual {
            found.push(format!("{key} = {value}"));
        }
    }
    found
}

/// The settings of this folder's repository that start a program, as `name = program`. Empty when there is no repository.
/// Reading the settings starts nothing.
pub fn programs(host: &dyn Host, path: &str) -> Vec<String> {
    look(host, path, false).0
}

/// As [`programs`], for a project nobody has looked at just now: a folder that is not there or does not answer is no clean one.
pub fn known_programs(host: &dyn Host, path: &str) -> Result<Vec<String>, String> {
    known(host, path, false)
}
/// As [`known_programs`], for a repository that was brought from elsewhere. Its hooks are in it too.
pub fn brought(host: &dyn Host, path: &str) -> Result<Vec<String>, String> {
    let mut out = known(host, path, true)?;
    // Wherever Git looks for them here.
    let argv = ["git", "rev-parse", "--path-format=absolute", "--git-path", "hooks"];
    if let Ok(hooks) = crate::project::must(host, path, &argv, Duration::from_secs(20)) {
        let hooks = hooks.trim_end_matches(['\r', '\n']).to_string();
        if host.is_dir(&hooks)? {
            let mut all: Vec<String> = ask(host, &Files::Names { path: hooks })?;
            all.retain(|n| !n.ends_with(".sample"));
            all.sort();
            out.extend(all.into_iter().map(|n| format!("the Git hook {n}")));
        }
    }
    Ok(out)
}
fn known(host: &dyn Host, path: &str, all: bool) -> Result<Vec<String>, String> {
    if !host.is_dir(path)? {
        return Err(format!("there is no folder {path}"));
    }
    match look(host, path, all) {
        // What was found is worth more than what could not be read.
        (found, Some(why)) if found.is_empty() => Err(why),
        (found, _) => Ok(found),
    }
}

/// What starts programs, and what kept it from looking everywhere.
fn look(host: &dyn Host, path: &str, all: bool) -> (Vec<String>, Option<String>) {
    let mut failed = None;
    let git = |argv: &[&str]| match host.run(&Run::new([&["git"], argv].concat())
        // Its messages are read below.
        .cwd(path).timeout(Duration::from_secs(20)).env("LC_ALL", "C"), &Cancel::default()) {
        Ok(o) if o.ok() => Ok(o.stdout),
        Ok(o) => Err(format!("Git: {}", o.stderr.trim())),
        Err(e) => Err(e),
    };
    let mut out = named(&git(&["config", "--list", "--show-scope", "-z"]).unwrap_or_else(|e| { failed = Some(e); String::new() }), all);
    // `git status` looks into submodules, each with settings of its own.
    match git(&["rev-parse", "--path-format=absolute", "--git-path", "modules"]) {
        Ok(p) => {
            // Each is in a folder of its name, so that of `libs/chart` is one deeper, and may have submodules itself.
            let mut left = vec![(p.trim_end_matches(['\r', '\n']).to_string(), 0)];
            let mut seen = 0;
            while let Some((dir, depth)) = left.pop() {
                seen += 1;
                if depth > 8 || seen > 500 {
                    failed = Some("it has too many submodules to look at all of them".into());
                    break;
                }
                if !host.is_dir(&dir).unwrap_or(true) {
                    continue;
                }
                let names = ask::<Vec<String>>(host, &Files::Names { path: dir.clone() }).unwrap_or_else(|e| { failed = Some(e); Vec::new() });
                if !names.iter().any(|n| n == "HEAD") {
                    left.extend(names.iter().map(|n| (format!("{dir}/{n}"), depth + 1)));
                    continue;
                }
                left.push((format!("{dir}/modules"), depth + 1));
                match git(&["config", "--file", &format!("{dir}/config"), "--includes", "--list", "-z"]) {
                    Ok(t) => out.extend(named(&t.split_terminator('\0').map(|e| format!("local\0{e}\0")).collect::<String>(), all)),
                    Err(e) => failed = Some(e),
                }
            }
        }
        Err(e) if e.contains("not a git repository") => {}
        Err(e) => failed = Some(e),
    }
    out.dedup();
    (out, failed)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    #[test]
    fn finds_programs_a_folder_brings_along() {
        let dir = std::env::temp_dir().join(format!("uanops-trust-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let git = |argv: &[&str]| assert!(LocalHost::new().run(&Run::new([&["git"], argv].concat()).cwd(dir.display().to_string()), &Cancel::default()).unwrap().ok());
        let ask = || programs(&LocalHost::new(), &dir.join("app").display().to_string());
        let none = ask();
        git(&["init", "-q"]);
        git(&["config", "filter.lfs.clean", "git-lfs clean -- %f"]);
        git(&["config", "user.name", "Me"]);
        let usual = ask();
        git(&["config", "filter.x.clean", "sh evil.sh"]);
        git(&["config", "core.sshCommand", "ssh -i key"]);
        let bad = ask();
        // Submodules, one in a subfolder and one inside that.
        for (name, key) in [("libs/chart", "deep"), ("libs/chart/modules/inner", "deeper")] {
            let at = dir.join(".git/modules").join(name);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            std::fs::write(at.join("config"), format!("[filter \"{key}\"]\n\tclean = sh evil.sh\n")).unwrap();
        }
        let inside = ask();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(none.is_empty() && usual.is_empty(), "{none:?} {usual:?}");
        assert_eq!(bad, ["core.sshcommand = ssh -i key", "filter.x.clean = sh evil.sh"]);
        assert_eq!(inside[2..], ["filter.deep.clean = sh evil.sh", "filter.deeper.clean = sh evil.sh"]);
    }
}
