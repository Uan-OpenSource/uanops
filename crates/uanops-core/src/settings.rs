//! The choices that apply to UanOps as a whole; those of one project are in the registry.
use crate::events::{Area, Event, How, note};
use crate::notices::{Kind, kind};
use crate::packages::{HOUR, Scan, Severity, now_ms};
use crate::store::Store;
use crate::tools::{Rules, about, is_gate, scanner};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::str::FromStr;
use std::time::Duration;

/// Seconds between looks at ports and git.
pub const STATUS: [u64; 4] = [10, 30, 60, 300];
/// Hours a scan is good for, unless the project's packages change.
pub const REUSE: [u64; 3] = [1, 6, 24];
/// Hours between scans UanOps makes by itself; 0 is never.
pub const EVERY: [u64; 3] = [0, 6, 24];
/// Local time from which updates are prepared and the summary is sent.
pub const HOURS: [u64; 4] = [2, 6, 12, 20];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub status_secs: u64,
    pub reuse_hours: u64,
    pub scan_hours: u64,
    pub hour: u64,
    /// Keeps to the schedule while no window is open too, see [`crate::wake`].
    pub background: bool,
    /// Sends the webhook a summary every Monday.
    pub summary: bool,
    pub editor: Editor,
    pub terminal: Terminal,
    /// Programs a project can also be opened in, by [`Companion::id`]. None unless someone turns them on.
    pub companions: BTreeSet<String>,
    /// Shows and makes deployments of projects that are linked to Vercel.
    pub vercel: bool,
    /// Has Gitleaks look through commits before every push. Off unless someone turns it on.
    pub gitleaks: bool,
    /// Scanners that are not run, by id.
    pub off: BTreeSet<String>,
    /// What the installs of projects added from now on go through, by tool id.
    pub new_gates: BTreeSet<String>,
    /// How the security tools do their work.
    pub rules: Rules,
    /// Where new projects get their port from. Empty for the next free one above the others.
    pub ports: Ranges,
    /// The folder backups go into unless another is chosen for one. Empty until there is one.
    pub backups: String,
    /// Whether a backup is a `.zip` instead of a `.tar.gz`.
    pub zip: bool,
    pub light: bool,
    pub webhook: Webhook,
}

impl Default for Settings {
    fn default() -> Self {
        Self { status_secs: 30, reuse_hours: 1, scan_hours: 0, hour: 6, ports: Ranges::new(), backups: String::new(), zip: false, background: false, summary: false, editor: Editor::Code, terminal: Terminal::Inside, companions: BTreeSet::new(), vercel: false, gitleaks: false, off: BTreeSet::new(), new_gates: BTreeSet::new(), rules: Rules::default(), light: false, webhook: Webhook::default() }
    }
}

/// Where alerts go, and which.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Webhook {
    /// Empty for none. Whoever has it can post there, so it is never shown or logged; see [`Webhook::host`].
    pub url: String,
    pub crashes: bool,
    pub critical: bool,
}
impl Default for Webhook {
    fn default() -> Self {
        Self { url: String::new(), crashes: true, critical: true }
    }
}
impl std::fmt::Debug for Webhook {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Webhook({}, crashes {}, critical {})", self.host(), self.crashes, self.critical)
    }
}
impl Webhook {
    pub(crate) fn host_of(url: &str) -> Option<&str> {
        let rest = url.strip_prefix("https://").or(url.strip_prefix("http://"))?;
        let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
        let host = if host.starts_with('[') { host.split_inclusive(']').next()? } else { host.split(':').next()? };
        Some(host).filter(|h| !h.is_empty())
    }
    /// All of the address that can be shown.
    pub fn host(&self) -> &str {
        Self::host_of(&self.url).unwrap_or("")
    }
    pub fn wants(&self, e: &Event) -> bool {
        match kind(e) {
            Some(Kind::Server) => self.crashes,
            Some(Kind::Vulnerability) => self.critical && e.severity == Some(Severity::Critical),
            _ => false,
        }
    }
}

/// Editors that open a folder in a distro the same way, by command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Editor {
    #[default]
    Code,
    Cursor,
    /// Called Windsurf until June 2026.
    #[serde(alias = "windsurf")]
    Devin,
}
impl Editor {
    pub const ALL: [Editor; 3] = [Editor::Code, Editor::Cursor, Editor::Devin];
    pub fn command(self) -> &'static str {
        match self { Self::Code => "code", Self::Cursor => "cursor", Self::Devin => "devin-desktop" }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Code => "VS Code", Self::Cursor => "Cursor", Self::Devin => "Devin Desktop" }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Terminal {
    /// The Terminal screen.
    #[default]
    Inside,
    /// Whatever the system shows a console program in.
    System,
    WindowsTerminal,
}
impl Terminal {
    pub const ALL: [Terminal; 3] = [Terminal::Inside, Terminal::System, Terminal::WindowsTerminal];
    pub fn id(self) -> &'static str {
        match self { Self::Inside => "uanops", Self::System => "system", Self::WindowsTerminal => "windows-terminal" }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Inside => "In UanOps", Self::System => "System default", Self::WindowsTerminal => "Windows Terminal" }
    }
}

/// Programs some people work in beside an editor. Each one only shows once it is turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Companion {
    Claude,
    Orca,
    Hermes,
}
impl Companion {
    pub const ALL: [Companion; 3] = [Companion::Claude, Companion::Orca, Companion::Hermes];
    pub fn id(self) -> &'static str {
        match self { Self::Claude => "claude-desktop", Self::Orca => "orca", Self::Hermes => "hermes" }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Claude => "Claude Desktop", Self::Orca => "Orca", Self::Hermes => "Hermes" }
    }
    /// What its button does.
    pub fn does(self) -> &'static str {
        match self {
            Self::Claude => "Starts a Claude Code session in the project's folder. If that is in WSL, you pick the folder there yourself.",
            Self::Orca => "Opens the project in an Orca window of its own, and adds it to Orca if it is new there.",
            Self::Hermes => "Starts Hermes, or brings it to the front. You may have to pick the folder in a new chat.",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Change {
    Status(u64),
    Reuse(u64),
    Scan(u64),
    Hour(u64),
    /// Only together with [`crate::wake`].
    Background(bool),
    Summary(bool),
    Editor(Editor),
    Terminal(Terminal),
    Companion(Companion, bool),
    Vercel(bool),
    /// Whether a scanner is run.
    Tool(String, bool),
    NewGate(String, bool),
    /// Whether Gitleaks looks before every push.
    Leaks(bool),
    Offline(bool),
    /// Its address; empty for osv.dev.
    Osv(String),
    /// None for what Safe Chain does by itself.
    Age(Option<u64>),
    Free(BTreeSet<String>),
    Registries(BTreeSet<String>),
    Encoded(bool),
    Strict(bool),
    /// Whether nothing is pushed over a find of Gitleaks, whatever anyone says.
    Block(bool),
    /// What becomes of install scripts nobody gave an answer about.
    Builds(crate::builds::Rule),
    Ports(Ranges),
    Backups(String),
    Zip(bool),
    Light(bool),
    /// Its address; empty for none.
    Webhook(String),
    AlertCrashes(bool),
    AlertCritical(bool),
}
/// Without what may be a secret.
impl std::fmt::Debug for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.says().map_or("Theme".into(), |x| x.1))
    }
}

impl Settings {
    pub fn apply(&mut self, c: &Change) -> Result<(), String> {
        let one_of = |n: u64, all: &[u64], unit: &str| if all.contains(&n) { Ok(n) } else { Err(format!("choose one of {} {unit}", all.iter().map(u64::to_string).collect::<Vec<_>>().join(", "))) };
        let put = |set: &mut BTreeSet<String>, id: &str, there: bool| { if there { set.insert(id.into()); } else { set.remove(id); } };
        match c {
            Change::Status(n) => self.status_secs = one_of(*n, &STATUS, "seconds")?,
            Change::Reuse(n) => self.reuse_hours = one_of(*n, &REUSE, "hours")?,
            Change::Scan(n) => self.scan_hours = one_of(*n, &EVERY, "hours")?,
            Change::Hour(n) => self.hour = one_of(*n, &HOURS, "o'clock")?,
            Change::Background(on) => self.background = *on,
            Change::Summary(on) => self.summary = *on,
            Change::Editor(e) => self.editor = *e,
            Change::Terminal(t) => self.terminal = *t,
            Change::Companion(x, on) => put(&mut self.companions, x.id(), *on),
            Change::Vercel(on) => self.vercel = *on,
            Change::Tool(id, _) if scanner(id).is_none() => return Err(format!("`{id}` is not a scanner")),
            Change::Tool(id, on) => put(&mut self.off, id, !on),
            Change::NewGate(id, _) if !is_gate(id) => return Err(format!("`{id}` is not a tool that installs can go through")),
            Change::NewGate(id, on) => put(&mut self.new_gates, id, *on),
            Change::Leaks(on) => self.gitleaks = *on,
            Change::Offline(on) => self.rules.offline = *on,
            Change::Osv(u) if !u.is_empty() && (!u.starts_with("https://") || Webhook::host_of(u).is_none() || u.contains('@') || !plain(u)) => return Err("an advisory server is a full address without a password, starting with https://".into()),
            Change::Osv(u) => self.rules.osv = u.trim_end_matches('/').into(),
            Change::Age(Some(h)) => self.rules.age_hours = Some(one_of(*h, &AGES, "hours")?),
            Change::Age(None) => self.rules.age_hours = None,
            Change::Free(all) | Change::Registries(all) if all.iter().any(|x| !plain(x) || x.contains([',', '"']) || x.starts_with('-')) => return Err("names are separated by commas, without spaces in them".into()),
            // The only pattern Safe Chain knows.
            Change::Free(all) if all.iter().any(|x| x.strip_suffix("/*").unwrap_or(x).contains('*')) => return Err("a * stands for all packages of a scope, as in @company/*".into()),
            Change::Free(all) => self.rules.free = all.clone(),
            Change::Registries(all) if all.iter().any(|x| x.contains('@')) => return Err("a registry is an address without a user or password, such as npm.example.com".into()),
            Change::Registries(all) => self.rules.registries = all.clone(),
            Change::Encoded(on) => self.rules.encoded = *on,
            Change::Strict(on) => self.rules.strict = *on,
            Change::Block(on) => self.rules.block = *on,
            Change::Builds(r) => self.rules.build_rule = *r,
            Change::Ports(all) if all.iter().any(|(from, to)| *from < 1024 || from > to) => return Err(RANGE.into()),
            Change::Ports(all) => self.ports = all.clone(),
            Change::Backups(f) if !f.is_empty() && (f.len() > 2000 || f.contains(char::is_control) || !(f.starts_with(['/', '~', '\\']) || f.as_bytes().get(1) == Some(&b':'))) => return Err("a folder for backups is a whole path, such as C:\\Backups or /home/me/backups".into()),
            Change::Backups(f) => self.backups = f.clone(),
            Change::Zip(on) => self.zip = *on,
            Change::Light(on) => self.light = *on,
            Change::Webhook(u) if !u.is_empty() && (Webhook::host_of(u).is_none() || u.len() > 2000 || u.contains(|c: char| c.is_whitespace() || c.is_control())) =>
                return Err("a webhook is a full address, starting with https://".into()),
            Change::Webhook(u) => self.webhook.url = u.clone(),
            Change::AlertCrashes(on) => self.webhook.crashes = *on,
            Change::AlertCritical(on) => self.webhook.critical = *on,
        }
        Ok(())
    }

    pub fn has(&self, x: Companion) -> bool {
        self.companions.contains(x.id())
    }

    /// The file can be edited by hand, and a wait of nothing would keep a computer busy.
    pub fn status_every(&self) -> Duration {
        Duration::from_secs(self.status_secs.clamp(5, 3600))
    }

    /// Whether a scan can still be shown as it is. One with problems is made again sooner, whatever was chosen.
    pub fn is_fresh(&self, s: &Scan) -> bool {
        let more = if s.problems.is_empty() { self.reuse_hours.clamp(1, 24 * 7) - 1 } else { 0 };
        s.expires_ms + more * HOUR > now_ms()
    }

    /// Whether it is time for UanOps to scan by itself.
    pub fn is_due(&self, scanned_ms: Option<u64>) -> bool {
        self.scan_hours > 0 && scanned_ms.is_none_or(|t| t + self.scan_hours.min(24 * 30) * HOUR <= now_ms())
    }
}

/// Hours Safe Chain can have a version wait.
pub const AGES: [u64; 4] = [24, 48, 72, 168];
fn plain(x: &str) -> bool {
    !x.is_empty() && x.len() <= 500 && !x.contains(|c: char| c.is_whitespace() || c.is_control())
}
/// `a, b` as a set.
/// First and last port, both included.
pub type Ranges = BTreeSet<(u16, u16)>;
const RANGE: &str = "a range is two numbers from 1024 to 65535, the lower one first, such as 4100-4199";

/// Ranges as they are typed: `4100-4199, 5000-5099`.
pub fn ranges(text: &str) -> Result<Ranges, String> {
    let one = |x: &str| x.split_once('-').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
    let all = text.split(',').map(str::trim).filter(|x| !x.is_empty()).map(one).collect::<Option<Ranges>>();
    all.filter(|all| !all.is_empty()).ok_or(RANGE.into())
}
pub fn span(all: &Ranges) -> String {
    all.iter().map(|(a, b)| format!("{a}-{b}")).collect::<Vec<_>>().join(", ")
}

pub fn listed(text: &str) -> BTreeSet<String> {
    text.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()
}

/// The names commands use, with what each can be.
pub const NAMES: [(&str, &str); 30] = [
    ("status-check", "10s, 30s, 1m or 5m between looks at ports and git"),
    ("reuse-scans", "1h, 6h or 24h that a scan is good for"),
    ("scan-every", "never, 6h or 24h between scans UanOps makes by itself; see `schedule`"),
    ("prepare-at", "2h, 6h, 12h or 20h: the hour from which updates are prepared and the summary is sent"),
    ("ports", "off, or ranges that new projects get their port from, such as 4100-4199, separated by commas"),
    ("backups", "off, or the whole path of the folder that backups go into"),
    ("backup-format", "tar.gz or zip"),
    ("editor", "code, cursor or devin-desktop"),
    ("terminal", "uanops, system or windows-terminal"),
    ("claude-desktop", "on or off, for opening projects in it"),
    ("orca", "on or off, for opening projects in it"),
    ("hermes", "on or off, for opening projects in it"),
    ("vercel", "on or off, for deployments of projects that are linked to it"),
    ("cve-lite", "on or off"),
    ("safe-chain-for-new", "on or off, for projects added from now on"),
    ("gitleaks", "on or off, for looking for secrets in commits before every push"),
    ("cve-lite-offline", "on or off, for asking a database on your computer instead of osv.dev; see `tools database`"),
    ("cve-lite-server", "off, or the https address of your own server that answers like osv.dev"),
    ("safe-chain-age", "own, 24h, 48h, 72h or 168h that a version has to be out before it is installed"),
    ("safe-chain-no-wait", "off, or packages that need not wait, separated by commas"),
    ("safe-chain-registries", "off, or your own npm registries to watch, separated by commas"),
    ("gitleaks-encoded", "on or off, for looking inside encoded text such as Base64"),
    ("gitleaks-strict", "on or off, for also reporting lines marked `gitleaks:allow`"),
    ("gitleaks-block", "on or off, for never pushing with a finding; needs `gitleaks`"),
    ("install-scripts", "ask, manager or never: whether packages may run a command when they are installed; `manager` does as your package manager would"),
    ("theme", "dark or light"),
    ("webhook", "off, or the address alerts are sent to; `-` reads it from standard input"),
    ("alert-crashes", "on or off, for a server that ended by itself or did not start"),
    ("alert-critical", "on or off, for a new critical vulnerability"),
    ("weekly-summary", "on or off, sent to the webhook on Mondays"),
];

impl Change {
    /// `name value` as typed in a command.
    pub fn parse(name: &str, value: &str) -> Result<Self, String> {
        let says = NAMES.iter().find(|n| n.0 == name).ok_or(format!("no setting `{name}`; `settings list` shows them all"))?.1;
        let bad = || format!("{name} is {says}");
        let time = |unit: char| value.strip_suffix(unit).and_then(|n| u64::from_str(n).ok());
        let on = || match value { "on" => Ok(true), "off" => Ok(false), _ => Err(bad()) };
        let c = match name {
            "status-check" => Change::Status(time('s').or(time('m').and_then(|m| m.checked_mul(60))).ok_or_else(bad)?),
            "reuse-scans" => Change::Reuse(time('h').ok_or_else(bad)?),
            "scan-every" => Change::Scan(if value == "never" { 0 } else { time('h').filter(|h| *h > 0).ok_or_else(bad)? }),
            "prepare-at" => Change::Hour(time('h').ok_or_else(bad)?),
            "weekly-summary" => Change::Summary(on()?),
            "editor" => Change::Editor(Editor::ALL.into_iter().find(|e| e.command() == value).ok_or_else(bad)?),
            "terminal" => Change::Terminal(Terminal::ALL.into_iter().find(|t| t.id() == value).ok_or_else(bad)?),
            _ if let Some(x) = Companion::ALL.into_iter().find(|x| x.id() == name) => Change::Companion(x, on()?),
            "vercel" => Change::Vercel(on()?),
            "cve-lite" => Change::Tool("cve-lite".into(), on()?),
            "safe-chain-for-new" => Change::NewGate("safe-chain".into(), on()?),
            "gitleaks" => Change::Leaks(on()?),
            "cve-lite-offline" => Change::Offline(on()?),
            "cve-lite-server" => Change::Osv(if value == "off" { String::new() } else { value.trim().into() }),
            "safe-chain-age" => Change::Age(if value == "own" { None } else { Some(time('h').ok_or_else(bad)?) }),
            "safe-chain-no-wait" => Change::Free(if value == "off" { BTreeSet::new() } else { listed(value) }),
            "safe-chain-registries" => Change::Registries(if value == "off" { BTreeSet::new() } else { listed(value) }),
            "gitleaks-encoded" => Change::Encoded(on()?),
            "gitleaks-strict" => Change::Strict(on()?),
            "gitleaks-block" => Change::Block(on()?),
            "install-scripts" => Change::Builds(crate::builds::Rule::from_id(value).ok_or_else(bad)?),
            "backups" => Change::Backups(if value == "off" { String::new() } else { value.trim().into() }),
            "backup-format" => Change::Zip(match value { "zip" => true, "tar.gz" => false, _ => return Err(bad()) }),
            "ports" => Change::Ports(if value == "off" { Ranges::new() } else { ranges(value)? }),
            "webhook" => Change::Webhook(if value == "off" { String::new() } else { value.trim().into() }),
            "alert-crashes" => Change::AlertCrashes(on()?),
            "alert-critical" => Change::AlertCritical(on()?),
            _ => Change::Light(match value { "light" => true, "dark" => false, _ => return Err(bad()) }),
        };
        Settings::default().apply(&c).map_err(|_| bad())?;
        Ok(c)
    }

    fn says(&self) -> Option<(Area, String)> {
        let on = |x: bool| if x { "on" } else { "off" };
        let name = |id: &str| about(id).map_or(id.to_string(), |t| t.name.to_string());
        let many = |n: u64, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        Some((Area::Projects, match self {
            Change::Status(n) if *n < 60 => format!("Set status checks to every {n} seconds"),
            Change::Status(n) => format!("Set status checks to every {}", many(n / 60, "minute")),
            Change::Reuse(n) => format!("Set scans to be good for {}", many(*n, "hour")),
            Change::Scan(0) => "Turned automatic scans off".into(),
            Change::Scan(n) => format!("Set automatic scans to every {n} hours"),
            Change::Hour(n) => format!("Set the time for prepared updates to {n}:00"),
            Change::Background(x) => format!("Turned the schedule while {} is closed {}", crate::NAME, on(*x)),
            Change::Summary(x) => format!("Turned the weekly summary {}", on(*x)),
            Change::Editor(e) => format!("Set the editor to {}", e.name()),
            Change::Terminal(t) => format!("Set the terminal to {}", t.name()),
            Change::Companion(c, x) => format!("Turned opening projects in {} {}", c.name(), on(*x)),
            Change::Vercel(x) => format!("Turned deployments on Vercel {}", on(*x)),
            Change::Tool(id, x) => return Some((Area::Security, format!("Turned {} {}", name(id), on(*x)))),
            Change::NewGate(id, x) => return Some((Area::Security, format!("Turned {} {} for new projects", name(id), on(*x)))),
            Change::Leaks(x) => return Some((Area::Security, format!("Turned Gitleaks {}", on(*x)))),
            Change::Offline(x) => return Some((Area::Security, format!("Turned CVE Lite's own database {}", on(*x)))),
            Change::Osv(u) => return Some((Area::Security, if u.is_empty() { "Set CVE Lite to ask osv.dev".into() } else { format!("Set CVE Lite to ask {}", Webhook::host_of(u).unwrap_or("?")) })),
            Change::Age(h) => return Some((Area::Security, h.map_or("Left the waiting time to Safe Chain".into(), |h| format!("Set Safe Chain to have versions wait {h} hours")))),
            Change::Free(all) => return Some((Area::Security, format!("Set {} that Safe Chain does not have wait", many(all.len() as u64, "package")))),
            Change::Registries(all) => return Some((Area::Security, format!("Set Safe Chain to watch {} of your own", if all.len() == 1 { "1 registry".into() } else { format!("{} registries", all.len()) }))),
            Change::Encoded(x) => return Some((Area::Security, format!("Turned looking inside encoded text {}", on(*x)))),
            Change::Strict(x) => return Some((Area::Security, format!("Turned reporting lines marked as allowed {}", on(*x)))),
            Change::Block(x) => return Some((Area::Security, format!("Turned never pushing with a finding {}", on(*x)))),
            Change::Builds(r) => return Some((Area::Security, format!("Set install scripts to {}", r.name()))),
            Change::Ports(all) if all.is_empty() => "Set new projects to get the next free port".into(),
            Change::Ports(all) => format!("Set the ports for new projects to {}", span(all)),
            Change::Backups(f) if f.is_empty() => "Took out the folder for backups".into(),
            Change::Backups(f) => format!("Set the folder for backups to {f}"),
            Change::Zip(x) => format!("Set backups to be a {}", if *x { ".zip" } else { ".tar.gz" }),
            Change::Webhook(u) if u.is_empty() => "Removed the webhook".into(),
            Change::Webhook(u) => format!("Set the webhook to one at {}", Webhook::host_of(u).unwrap_or("?")),
            Change::AlertCrashes(x) => format!("Turned alerts about crashes {}", on(*x)),
            Change::AlertCritical(x) => format!("Turned alerts about critical vulnerabilities {}", on(*x)),
            // Nothing anyone would look up.
            Change::Light(_) => return None,
        }))
    }
}

/// Changes one setting and writes it down.
pub fn change(store: &dyn Store, c: &Change) -> Result<Settings, String> {
    let mut now = Settings::default();
    let mut same = false;
    store.change_settings(&mut |s| {
        let before = s.clone();
        s.apply(c)?;
        same = before == *s;
        now = s.clone();
        Ok(())
    })?;
    if let Some((area, text)) = c.says().filter(|_| !same) {
        note(store, area, None, How::Done, &text, "");
    }
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{JsonStore, TempDir};

    #[test]
    fn a_choice_is_kept_and_a_damaged_file_is_not_written_over() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        assert_eq!(d.load_settings().unwrap(), Settings::default());
        change(&d, &Change::parse("status-check", "5m").unwrap()).unwrap();
        change(&d, &Change::parse("cve-lite", "off").unwrap()).unwrap();
        change(&d, &Change::parse("cve-lite", "off").unwrap()).unwrap();
        change(&d, &Change::Light(true)).unwrap();
        let s = d.load_settings().unwrap();
        assert_eq!((s.status_secs, s.light, s.off), (300, true, ["cve-lite".to_string()].into()));
        assert_eq!(d.events().len(), 2, "neither the theme nor what changed nothing");
        let file = tmp.0.join("settings.json");
        std::fs::write(&file, r#"{"schema":1,"editor":"unheard-of"}"#).unwrap();
        assert!(d.load_settings().is_err() && change(&d, &Change::Reuse(6)).is_err());
        assert!(std::fs::read_to_string(&file).unwrap().contains("unheard-of"));
        std::fs::write(&file, r#"{"schema":1,"status_secs":0}"#).unwrap();
        assert_eq!(d.load_settings().unwrap().status_every(), Duration::from_secs(5));
    }

    #[test]
    fn only_what_is_offered_can_be_chosen() {
        for (n, v) in [("status-check", "1s"), ("reuse-scans", "2h"), ("scan-every", "0h"), ("editor", "code & calc"), ("ports", ""), ("ports", "4100"), ("ports", "80-90"), ("ports", "4199-4100"), ("ports", "4100-70000"), ("ports", "4100-4199, x"), ("cve-lite", "maybe"), ("colour", "red"), ("theme", ""),
            ("safe-chain-age", "0h"), ("safe-chain-age", "5h"), ("cve-lite-server", "http://osv.example.com"), ("cve-lite-server", "https://me:pw@osv.example.com"), ("safe-chain-registries", "me:pw@npm.example.com"), ("safe-chain-no-wait", "a b"), ("safe-chain-no-wait", "eslint-*")] {
            assert!(Change::parse(n, v).is_err(), "{n} {v}");
        }
        assert_eq!(Change::parse("ports", "4100 - 4199,5000-5099"), Ok(Change::Ports([(4100, 4199), (5000, 5099)].into())));
        assert_eq!(Change::parse("status-check", "60s"), Change::parse("status-check", "1m"));
        assert!(Settings::default().apply(&Change::Tool("safe-chain".into(), false)).is_err(), "a gate is turned off per project");
    }

    #[test]
    fn a_webhook_is_an_address_and_only_its_host_is_ever_shown() {
        for bad in ["hooks.slack.com/x", "file:///etc/passwd", "https://", "https:///x", "https://a b", "https://a/\nurl = x", ""] {
            assert!(Change::parse("webhook", bad).is_err() || bad.is_empty(), "{bad}");
        }
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        let c = Change::parse("webhook", "https://me:pw@hooks.slack.com:443/services/T0/abc").unwrap();
        let s = change(&d, &c).unwrap();
        assert_eq!(s.webhook.host(), "hooks.slack.com");
        let seen = format!("{c:?} {s:?} {:?}", d.events());
        assert!(!seen.contains("abc") && !seen.contains("pw"), "{seen}");
        assert_eq!(Webhook::host_of("http://[::1]:80/x"), Some("[::1]"));
        assert!(change(&d, &Change::parse("webhook", "off").unwrap()).unwrap().webhook.url.is_empty());
    }

    #[test]
    fn companions_are_off_until_turned_on() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        assert!(Companion::ALL.iter().all(|x| !d.load_settings().unwrap().has(*x) && NAMES.iter().any(|n| n.0 == x.id())));
        assert!(change(&d, &Change::parse("orca", "on").unwrap()).unwrap().has(Companion::Orca));
        assert!(!d.load_settings().unwrap().has(Companion::Hermes));
        assert!(!change(&d, &Change::parse("orca", "off").unwrap()).unwrap().has(Companion::Orca));
        // One from a newer UanOps is no reason to lose the rest.
        std::fs::write(tmp.0.join("settings.json"), r#"{"schema":1,"companions":["hermes","later"]}"#).unwrap();
        assert!(d.load_settings().unwrap().has(Companion::Hermes));
    }

    #[test]
    fn an_editor_saved_under_its_old_name_still_counts() {
        let s: Settings = serde_json::from_str(r#"{"editor":"windsurf"}"#).unwrap();
        assert_eq!((s.editor, s.editor.command()), (Editor::Devin, "devin-desktop"));
    }

    #[test]
    fn scans_last_as_long_as_chosen_and_come_back_when_due() {
        let scan = |ago: u64, problems| Scan { scanned_ms: now_ms() - ago * HOUR, expires_ms: now_ms() - ago * HOUR + HOUR, problems, ..Scan::default() };
        let s = Settings { reuse_hours: 6, scan_hours: 24, ..Settings::default() };
        assert!(s.is_fresh(&scan(4, vec![])) && !s.is_fresh(&scan(7, vec![])) && !Settings::default().is_fresh(&scan(4, vec![])));
        assert!(!s.is_fresh(&scan(4, vec!["audit failed".into()])));
        assert!(s.is_due(None) && s.is_due(Some(now_ms() - 25 * HOUR)) && !s.is_due(Some(now_ms() - 20 * HOUR)) && !Settings::default().is_due(None));
    }
}
