//! When a registry refuses an install: why, in words that say what to do, and whether pnpm changed anything before that.
use crate::host::{Cancel, Host, Run};
use crate::registry::Project;
use std::time::Duration;

/// The names of the variables that an .npmrc asks for and that are not set, never a value. `${NAME-other}` and `${NAME?}` do
/// without. A line about another registry than the one that refused does not count.
const MISSING: &str = r#"
const fs = require("fs"), path = require("path"), host = process.argv[1], out = [];
for (const file of [path.resolve(".npmrc"), process.env.NPM_CONFIG_USERCONFIG || path.join(require("os").homedir(), ".npmrc")]) {
  let text = "";
  try { text = fs.readFileSync(file, "utf8"); } catch { continue; }
  for (const line of text.split(/\r?\n/).map(l => l.trim())) {
    if (/^[#;]/.test(line) || (host && line.startsWith("//") && !line.startsWith("//" + host))) continue;
    for (const m of line.matchAll(/(?<!\\)\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g)) if (!process.env[m[1]] && !out.includes(m[1])) out.push(m[1]);
  }
}
console.log(["uanops-says", ...out].join(" "));
"#;

/// For each registry that the login of an .npmrc is meant for: is a variable of that login missing, and does the registry
/// refuse one of these packages without it? Asks without any login. Ends with the first: its address, then the variables.
const NEEDED: &str = r#"
const fs = require("fs"), path = require("path"), names = process.argv.slice(1), logins = {}, serves = {};
for (const file of [process.env.NPM_CONFIG_USERCONFIG || path.join(require("os").homedir(), ".npmrc"), path.resolve(".npmrc")]) {
  let text = "";
  try { text = fs.readFileSync(file, "utf8"); } catch { continue; }
  for (const line of text.split(/\r?\n/).map(l => l.trim())) {
    const m = /^([^#;=][^=]*?)\s*=\s*"?([^"]*)"?$/.exec(line);
    if (!m) continue;
    const login = /^(\/\/.+?)\/?:(_authToken|_auth|_password|username)$/.exec(m[1]), scope = /^(?:(@[^:]+):)?registry$/.exec(m[1]);
    if (login) (logins[login[1]] ??= {})[login[2]] = [...m[2].matchAll(/(?<!\\)\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g)].map(v => v[1]).filter(v => !process.env[v]);
    if (scope && /^https?:/.test(m[2]) && !m[2].includes("${")) serves[scope[1] || ""] = m[2].replace(/\/+$/, "");
  }
}
(async () => {
  for (const [scope, url] of Object.entries(serves)) {
    const at = url.replace(/^https?:/, ""), key = Object.keys(logins).filter(k => (at + "/").startsWith(k + "/")).sort((a, b) => b.length - a.length)[0];
    const missing = key ? [...new Set(Object.values(logins[key]).flat())] : [];
    const name = names.find(n => scope ? n.startsWith(scope + "/") : !serves[n.split("/")[0]]);
    if (!missing.length || !name) continue;
    try {
      const r = await fetch(url + "/" + name.replace("/", "%2f"), { signal: AbortSignal.timeout(8000) });
      if (r.status === 401 || r.status === 403) { console.log("uanops-says", new URL(url).host, ...missing); break; }
    } catch {}
  }
  process.exit(0);
})();
"#;

/// Every link and package in these node_modules folders as pnpm lays them out, with its own notes, as one number. Nothing
/// when it is laid out in another way, where this would not see a change.
const LAID_OUT: &str = r#"
const fs = require("fs"), path = require("path"), hash = require("crypto").createHash("sha256"), [mark, ...dirs] = process.argv.slice(1);
if (!/"?nodeLinker"?: "?isolated/.test(fs.readFileSync(path.join(dirs[0], ".modules.yaml"), "utf8"))) process.exit(1);
const look = dir => {
  for (const name of fs.readdirSync(dir).sort()) {
    if (name === mark) continue;
    const at = path.join(dir, name), s = fs.lstatSync(at), inside = path.basename(dir) === ".pnpm";
    hash.update(JSON.stringify([at, s.isSymbolicLink() ? fs.readlinkSync(at) : s.isDirectory() ? "folder" : s.size < 9e7 ? fs.readFileSync(at, "base64") : s.mtimeMs]));
    if (!s.isDirectory()) continue;
    if (name === ".pnpm" || name === ".bin" || name.startsWith("@")) look(at);
    else if (inside && fs.existsSync(path.join(at, "node_modules"))) look(path.join(at, "node_modules"));
    else hash.update(String(s.mtimeMs));
  }
};
for (const d of dirs) if (fs.existsSync(d)) look(d);
console.log("uanops-says", hash.digest("hex"));
"#;

/// What the script says, by word. Only its own line counts: a wrapper around Node.js, or what NODE_OPTIONS loads, can print too.
fn node(host: &dyn Host, p: &Project, script: &str, args: &[String]) -> Option<Vec<String>> {
    let mut run = Run::new(["node", "-e", script].into_iter().map(String::from).chain(args.iter().cloned())).cwd(&p.path).timeout(Duration::from_secs(30));
    run.env = p.env.clone();
    // cmd.exe would take a `node` that lies in the project for the real one.
    let out = host.run(&run.env("NoDefaultCurrentDirectoryInExePath", "1"), &Cancel::default()).ok()?;
    let said = out.stdout.lines().find_map(|l| l.trim().strip_prefix("uanops-says")).filter(|_| out.ok())?;
    Some(said.split_whitespace().map(String::from).collect())
}

/// The registry in the first address of a message, with its port.
fn registry(text: &str) -> Option<&str> {
    let rest = text.split_once("https://").or_else(|| text.split_once("http://"))?.1;
    rest.split(|c: char| c == '/' || c.is_whitespace()).next().map(|h| h.trim_end_matches([':', ',', '.'])).filter(|h| !h.is_empty())
}
fn unset(missing: &[&str]) -> String {
    let one = missing.len() == 1;
    format!("{}, which .npmrc asks for, {} not set where UanOps runs. Set {} in the file your shell reads when it starts and open UanOps again, or in this project's Settings under Environment variables.",
        missing.join(" and "), if one { "is" } else { "are" }, if one { "it" } else { "them" })
}
/// Before an update begins: Err when a registry this project needs wants a login that is not there. Whatever cannot be found
/// out is no reason to stop.
pub(crate) fn before(host: &dyn Host, p: &Project, names: impl Iterator<Item = String>) -> Result<(), String> {
    // One package of each scope says enough, and a command cannot be endlessly long.
    let mut seen = std::collections::BTreeSet::new();
    let names: Vec<String> = names.filter(|n| seen.insert(n.split_once('/').map(|x| x.0.to_string()))).collect();
    let said = node(host, p, NEEDED, &names).unwrap_or_default();
    let Some((at, missing)) = said.split_first().filter(|(_, m)| !m.is_empty()) else { return Ok(()) };
    Err(format!("{at} wants a login: {}\nNothing was changed.", unset(&missing.iter().map(String::as_str).collect::<Vec<_>>())))
}
/// Puts before what an install said why the registry refused, if that is what happened.
pub(crate) fn explain(host: &dyn Host, p: &Project, said: String) -> String {
    let has = |all: &[&str]| all.iter().any(|x| said.contains(x));
    let login = has(&["E401", "E403", "FETCH_401", "FETCH_403", "ENEEDAUTH", "Unauthorized", "Forbidden"]);
    // To somebody who is not logged in, some registries say that a private package does not exist.
    if !login && !has(&["E404", "FETCH_404"]) {
        return said;
    }
    let at = registry(&said);
    // pnpm leaves out the whole .npmrc when one variable is missing, and then asks npm's registry for a private package.
    let about = if said.contains("ERR_PNPM") || !login { "" } else { at.unwrap_or_default() };
    let missing: Vec<String> = node(host, p, MISSING, &[about.to_string()]).unwrap_or_default();
    let who = at.unwrap_or("The registry");
    match missing.len() {
        0 if !login => said,
        0 => format!("{who} refused the login. The one in .npmrc may have run out, or may not be allowed to read this package.\n{said}"),
        _ => format!("{who} {}: {}\n{said}", if login { "refused the login" } else { "did not find a package, perhaps because it is private" }, unset(&missing.iter().map(String::as_str).collect::<Vec<_>>())),
    }
}
/// How pnpm laid out these packages. The same answer before and after an install that failed means that it changed nothing.
pub(crate) fn laid_out(host: &dyn Host, p: &Project, members: &[String], mark: &str) -> Option<String> {
    let dirs = members.iter().map(|m| if m.is_empty() { "node_modules".to_string() } else { format!("{m}/node_modules") });
    node(host, p, LAID_OUT, &std::iter::once(mark.to_string()).chain(dirs).collect::<Vec<_>>())?.pop()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn finds_the_registry_in_a_message() {
        assert_eq!(registry("ERR_PNPM_FETCH_401  GET https://npm.pkg.example.com/download/@a/db: Unauthorized - 401"), Some("npm.pkg.example.com"));
        assert_eq!(registry("npm error 404  http://127.0.0.1:4873/x - Not found"), Some("127.0.0.1:4873"));
        assert_eq!(registry("no address"), None);
    }
}
