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

/// `git config --list --show-scope -z`: a scope, then the key and its value on a line each. Only what the folder itself says.
fn named(out: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut parts = out.split('\0');
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        // What `git lfs install --local` writes.
        let usual = key.starts_with("filter.lfs.") && ["git-lfs clean -- %f", "git-lfs smudge -- %f", "git-lfs filter-process"].contains(&value);
        if ["local", "worktree"].contains(&scope) && starts(&key.to_ascii_lowercase()) && !value.is_empty() && !usual {
            found.push(format!("{key} = {value}"));
        }
    }
    found
}

/// The settings of this folder's repository that start a program, as `name = program`. Empty when there is no repository.
/// Reading the settings starts nothing.
pub fn programs(host: &dyn Host, path: &str) -> Vec<String> {
    let git = |argv: &[&str]| host.run(&Run::new([&["git"], argv].concat()).cwd(path).timeout(Duration::from_secs(20)), &Cancel::default()).ok().filter(|o| o.ok()).map(|o| o.stdout);
    let mut out = named(&git(&["config", "--list", "--show-scope", "-z"]).unwrap_or_default());
    // `git status` looks into submodules, each with settings of its own.
    let modules = git(&["rev-parse", "--path-format=absolute", "--git-path", "modules"]).map(|p| p.trim_end_matches(['\r', '\n']).to_string());
    if let Some(dir) = modules {
        for name in ask::<Vec<String>>(host, &Files::Names { path: dir.clone() }).unwrap_or_default() {
            let all = git(&["config", "--file", &format!("{dir}/{name}/config"), "--list", "-z"]).unwrap_or_default();
            out.extend(named(&all.split_terminator('\0').map(|e| format!("local\0{e}\0")).collect::<String>()));
        }
    }
    out.dedup();
    out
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
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(none.is_empty() && usual.is_empty(), "{none:?} {usual:?}");
        assert_eq!(bad, ["core.sshcommand = ssh -i key", "filter.x.clean = sh evil.sh"]);
    }
}
