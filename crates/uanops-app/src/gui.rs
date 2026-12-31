//! The desktop window. `cargo run` opens it on the registered projects, `cargo run -- gui --sample` on invented ones; `cargo run -- --scene patches --snap out/patches.png` renders headless.

use crate::{live, ui};
use uanops_core::events::{Area, Event, How};
use uanops_core::tools::{Fared, Hygiene};
use uanops_core::packages::{Dep, Used, Advisory, Problem, Finding, Fix, Group, Outdated, Override, Scan, Severity, Size};
use uanops_core::holders::Holder;
use uanops_core::project::{Change, Commit, Details, Health, Repo, Stash};
use rune::{AppSpec, Cx, El, TextEdit};
use std::collections::{HashMap, HashSet};

/// Where the projects on screen come from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Source {
    #[default]
    Sample,
    Loading,
    Live,
    Failed(String),
}

#[derive(Default)]
pub struct State {
    pub source: Source,
    pub apps: Vec<ui::App>,
    pub cats: Vec<String>,
    pub link: Option<live::Link>,
    pub refreshing: bool,
    /// How often Refresh was pressed, so that a look from before the last press does not answer it.
    pub presses: u64,
    /// WSL distros that do not answer now.
    pub silent: Vec<String>,
    /// Shows what a Mac shows, for a look at it elsewhere.
    pub mac: bool,
    /// WSL distros a project can be in. Found out when the Add project form is shown.
    pub distros: Vec<String>,
    /// What is being done to a project (or a distro) right now, by id.
    pub busy: HashMap<String, &'static str>,
    /// The last thing that went wrong, until it is dismissed or something else is tried.
    pub notice: Option<String>,
    /// The notice that has results to look at, and the project they are about; none for several.
    pub lead: Option<(String, Option<String>)>,
    /// Tooltips on, see [`ui::tips`].
    pub explain: bool,
    pub help: ui::help::Help,
    /// The last notice that was no problem, to tell it from one that is.
    pub said: Option<String>,
    /// The open project's id and output.
    pub log: (String, String),
    /// What the browser said about each project, since its server started.
    pub browser: HashMap<String, Vec<uanops_core::browser::Said>>,
    /// The last package scan of each project, or why it failed.
    pub scans: HashMap<String, Result<Scan, String>>,
    /// All of them together, by package. Rebuilt by `live::tally`.
    pub groups: Vec<Group>,
    /// Projects done, and how many there are, while a scan runs.
    pub scanning: Option<(usize, usize)>,
    /// The projects being scanned at this moment, by id.
    pub scanning_now: HashSet<String>,
    /// Selected package on Patches.
    pub package: Option<String>,
    /// The variable being typed on a project's Settings.
    pub variable: TextEdit,
    /// A project that did not start because its packages are missing, and how it was started.
    pub bare: Option<(String, uanops_core::control::Action)>,
    /// What to start once its packages are installed.
    pub start_after: HashMap<String, uanops_core::control::Action>,
    /// Which overrides are still needed, by project.
    pub needed: HashMap<String, ui::needed::Tried>,
    /// Of the list and the settings.
    pub copies: ui::copies::Copies,
    /// What comes along with the ticked updates, by project.
    pub along: HashMap<String, ui::along::Looked>,
    /// The finding that is being called a false alarm, and why.
    pub alarm: (String, TextEdit),
    pub add: ui::add::Form,
    /// Just added, and to be scanned once they are on the list.
    pub fresh: Vec<String>,
    pub patching: ui::patch::Patching,
    /// The finished updates to commit, while that list is open.
    pub listed: Option<ui::commit::Listed>,
    /// The message for all of them, instead of their own.
    pub listed_message: TextEdit,
    /// The open project's page.
    pub open: ui::project::Page,
    /// A project to select once it is in the list.
    pub select: Option<String>,
    pub finder: ui::finder::Finder,
    pub tidy: ui::tidy::Tidy,
    pub page: usize,
    pub trail: ui::trail::Trail,
    pub copied: ui::copy::Copied,
    pub sorts: ui::table::Sorts,
    pub light: bool,
    pub settings: uanops_core::settings::Settings,
    /// Where UanOps keeps its files, to show.
    pub data_dir: String,
    /// Windows programs can be opened: this is Windows, or a distro in it.
    pub windows: bool,
    /// Selected project, and the open tab on its detail screen.
    pub sel: usize,
    pub tab: usize,
    /// Category filter on Projects.
    pub filter: usize,
    /// Ticked packages on Patches, one bit each.
    pub picked: u32,
    /// How far local time is ahead of UTC.
    pub offset_ms: i64,
    /// The machine most projects are on, and how busy it is.
    pub machine: Option<(String, Option<uanops_core::host::Load>)>,
    /// Everything that needs attention is listed, not only the first few.
    pub all_jobs: bool,
    /// Why the list of projects shows only some, and which.
    pub only: Option<(String, Vec<String>)>,
    /// Hovered week in the dashboard's patch history.
    pub week: Option<usize>,
    /// Severity filter and selected problem on Security.
    pub sev: usize,
    pub finding: usize,
    /// Every known vulnerability, one entry wherever it appears, and the selected one. Rebuilt by `live::tally`.
    pub problems: Vec<Problem>,
    pub problem: Option<String>,
    pub release: live::Newer,
    pub plugins: live::Plugins,
    pub needs: live::Needs,
    /// What holds a push back, by project.
    pub leaks: std::collections::BTreeMap<String, Vec<uanops_core::leaks::Leak>>,
    /// What UanOps did and noticed, newest first.
    pub events: Vec<Event>,
    pub logs: ui::logs::Logs,
    /// What was read and dismissed, and with it the events worth telling. Rebuilt by `live::ring`.
    pub notices: uanops_core::notices::Notices,
    pub bell: Vec<live::Bell>,
    /// Index into the filters of Notifications.
    pub bell_show: usize,
    /// The address being typed; a saved one is never shown.
    pub webhook: TextEdit,
    /// Being typed: an advisory server, packages that need not wait, registries, ports for new projects, and the folder for backups.
    pub typed: [TextEdit; 5],
    pub testing: bool,
    pub tested: Option<Result<(), String>>,
    /// Every package of every project. Rebuilt by `live::tally`.
    pub used: Vec<Used>,
    pub deps: ui::deps::Deps,
    pub terminal: ui::terminal::Terminals,
    pub deploys: ui::deploys::Deploys,
    pub backup: ui::backup::Backups,
}

fn start() -> State {
    let (apps, cats) = ui::sample();
    State { apps, cats, sel: 1, picked: 0b101, ..State::default() }
}

/// The live screens with one project in each state.
/// An update UanOps made by itself waits.
fn fixture_ready(s: &mut State, id: &str) {
    let past = serde_json::from_value(serde_json::json!([{ "at_ms": 1, "stage": "applied", "changes": [{ "package": "postcss", "from": "8.4.1", "to": "8.5.6", "forced": false, "severity": "high", "fixes": ["postcss"], "now": "8.5.6" }],
        "checks": [], "still": [], "notes": [], "fingerprint": "", "pull_request": null }])).unwrap();
    s.patching.past.insert(id.into(), past);
}

/// Notes with a fix that is a limit, with a reinstall, and with a choice only a person can make.
fn limits(s: &mut State) {
    let Some(Ok(c)) = s.scans.get_mut(&s.apps[1].id.clone()) else { return };
    c.hygiene.retain(|h| h.rule == "OA008");
    let note = |rule: &str, severity, message: &str, package: &str, details: &str, mend: Option<&str>| Hygiene { rule: rule.into(), severity, package: package.into(), message: message.into(), details: details.into(), url: Some("https://example.com".into()), mend: mend.map(String::from), reinstall: false, evidence: None };
    c.hygiene.push(note("OA011", Severity::Moderate, "Override floor exceeds every declaring package", "sailbag", "Every package that asks for sailbag accepts major 7 at most, but the override also lets 8 and above in.", Some("override limited to >=7.5.1 <8")));
    c.hygiene.push(note("DM001", Severity::Moderate, "Package that is given up, or holds back a fix", "hullscrape", "The makers of hullscrape no longer support it. They say: use keelscrape instead.", None));
}
/// A finding about an override that is only about some versions, as it is or marked.
fn doubtful(s: &mut State, marked: bool) {
    use uanops_core::alarms::{Evidence, Mark};
    let e = Evidence { key: "knotmatch@^10".into(), to: "11.0.10".into(), copies: vec!["3.1.5".into(), "11.0.10".into()], about: vec![], tool: "CVE Lite 1.50.0".into(), manager: "pnpm".into(), proven: true, private: false };
    let h = Hygiene { rule: "OA008".into(), severity: Severity::Critical, package: "knotmatch".into(), message: "Override floor not applied - vulnerable copy still on disk".into(), details: "knotmatch is pinned to 11.0.10 but 1 installed copy at 3.1.5 is below the floor.".into(), url: Some("https://example.com".into()), mend: None, reinstall: false, evidence: Some(e) };
    if marked && let Some(p) = &mut s.apps[1].project { p.false_alarms = vec![Mark::new(&h, "The override is only about version 10").unwrap()]; }
    if let Some(Ok(c)) = s.scans.get_mut(&s.apps[1].id.clone()) { c.hygiene.retain(|h| h.rule != "OA008"); c.hygiene.push(h); }
    s.problem = Some("rule OA008".into());
}
/// What came of leaving out each override.
fn tried(s: &mut State) {
    use uanops_core::needed::{Answer, Back, Checked, Verdict};
    let back = |title: &str| Back { package: "sailbag".into(), version: "6.2.1".into(), severity: Severity::High, title: title.into() };
    let one = |key: &str, to: &str, verdict| Answer { key: key.into(), to: to.into(), verdict };
    let c = Checked { at_ms: uanops_core::packages::now_ms(), fingerprint: String::new(), outdated: vec![Back { package: "ropewalk".into(), version: "6.3.1".into(), ..back("Bad") }], together: Some(Verdict::Spare(vec![])),
        answers: vec![one("sailbag", ">=7.5.1", Verdict::Needed(vec![back("Writes files outside of the folder it unpacks into"), back("Follows links out of the folder")])),
            one("gullsocket", "8.21.0", Verdict::Spare(vec![])), one("knotparse", "^2.1.4", Verdict::Spare(vec![("knotparse".into(), "2.1.4".into(), "3.0.0".into())])),
            one("@quay/ropes", "1.0.2", Verdict::CannotTell("The registry refused the login".into()))] };
    s.needed.insert(s.apps[1].id.clone(), ui::needed::Tried { answer: Some(Ok(c)), ticks: ["gullsocket".to_string()].into(), ..Default::default() });
}
/// Three copies of the list and settings, with what restoring one would do.
fn copies(s: &mut State) {
    use uanops_core::copies::{By, Changes, Kept};
    fixture(s);
    s.page = ui::PREFERENCES;
    let now = uanops_core::packages::now_ms();
    let k = |n: u64, by: By, projects: usize| Kept { file: format!("uanops-{n}.json"), made_ms: now - n * 3_600_000, by, projects };
    s.copies.all = vec![k(2, By::Day, 34), k(27, By::Person, 34), k(80, By::Restore, 31)];
    s.copies.problem = Some("The copy is made, but not in your folder for backups as well: E:\\Backups is not there".into());
    let w = |all: &[&str]| all.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    s.copies.ask = Some(("uanops-27.json".into(), Changes { back: w(&["Driftwood", "Undertow", "Cove", "Saltmarsh", "Reef"]), changed: w(&["Tidepool"]), stay: w(&["Lagoon"]), settings: true, archives: 1, enter: w(&["Reef: API_KEY, MAIL_TOKEN", "the address of the webhook"]) }));
}
/// What comes along with everything that is ticked.
fn along(s: &mut State) {
    use uanops_core::along::{Along, about};
    fixture(s);
    (s.page, s.tab) = (10, 3);
    (s.apps[1].on, s.apps[1].ours) = (false, false);
    let of = about(&ui::patch::chosen(s, &s.apps[1]));
    let m = |n: &str, a: &str, b: &str| (n.to_string(), a.to_string(), b.to_string());
    let bad = uanops_core::needed::Back { package: "sailbag".into(), version: "6.2.1".into(), severity: Severity::High, title: "Writes files outside of the folder it unpacks into".into() };
    let late = uanops_core::patch::Skipped { package: "spray".into(), needs: "eddy".into(), version: "1.1.0".into(), until_ms: uanops_core::packages::now_ms() + 15 * 3_600_000, took: None };
    let answer = Along { fingerprint: String::new(), of, moves: vec![m("eddy", "", "1.0.0"), m("knotparse", "2.1.4", "3.0.0"), m("ropewalk", "6.3.1", ""), m("sailbag", "7.5.1", "6.2.1")], bad: Ok(vec![bad]), late: vec![late] };
    s.along.insert(s.apps[1].id.clone(), ui::along::Looked { answer: Some(Ok(answer)), ..Default::default() });
}
/// One tool has a newer version, the other is the newest.
fn plugins(s: &mut State) {
    s.plugins.known.insert("cve-lite", live::Plugin { now: "1.49.0".into(), to: Some("1.50.0".into()), soon: None });
    s.plugins.known.insert("safe-chain", live::Plugin { now: "1.5.32".into(), to: None, soon: Some(uanops_core::tools::Soon { version: "1.5.40".into(), out_ms: uanops_core::packages::now_ms() - 7 * 3_600_000 }) });
}
fn fixture(s: &mut State) {
    s.source = Source::Live;
    (s.windows, s.data_dir) = (true, "/home/me/.local/share/uanops".into());
    for a in s.apps.iter_mut().filter(|a| a.on) {
        a.ours = true;
    }
    fixture_scans(s);
    fixture_events(s);
    s.machine = Some(("WSL: Debian".into(), Some(uanops_core::host::Load { cpu: 0.08, memory: (3_565_158, 16_043_212), disk: (224_395_264, 1_055_916_032) })));
    fixture_weeks(s);
    s.apps[2].ours = false;
    (s.apps[3].on, s.apps[3].ours, s.apps[3].starting) = (true, true, true);
    s.apps[4].crashed = Some(ui::Crash { code: Some(1), started: "12m".into() });
    s.busy.insert(s.apps[5].id.clone(), "Starting");
    let line = |i: usize| format!(" GET /reports/{i} 200 in {}ms\n", 20 + i * 7 % 90);
    s.log = (s.apps[1].id.clone(), "$ pnpm dev\n\n  Next.js 16.1.0 (Turbopack)\n  Local: http://localhost:3001\n\n Ready in 812ms\n".to_string() + &(0..40).map(line).collect::<String>());
    let said = |level, text: &str, count| uanops_core::browser::Said { level, text: text.into(), count };
    use uanops_core::browser::Level::{Error, Warning};
    s.browser.insert(s.apps[1].id.clone(), vec![said(Error, "Hydration failed because the server rendered text didn't match the client.\n    at ReportTable (src/reports/table.tsx:41:9)", 3),
        said(Warning, "Image with src \"/chart.png\" was detected as the Largest Contentful Paint (LCP). Please add the `loading=\"eager\"` property if this image is above the fold.", 1)]);
}

/// Something to tidy up of every kind.
fn fixture_tidy(s: &mut State) {
    use uanops_core::registry::HostId;
    use uanops_core::tidy::{Glance, Kind, Look, Thing};
    let day = 86_400_000;
    let now = uanops_core::packages::now_ms();
    let mut things = Vec::new();
    for (n, a) in s.apps.iter().take(17).enumerate() {
        let thing = |kind: Kind, id: &str, what: &str, note: &str, kb: u64| Thing { id: format!("{id}:{}", a.id), kind, project: Some(a.id.clone()), host: HostId::Local, what: what.into(), folders: vec![], note: note.into(), kb: Some(kb), used_ms: Some(now - day * (1 + n as u64 * 9)), blocked: a.on.then(|| "Stop it first".into()) };
        things.push(thing(Kind::Packages, "packages", if n == 3 { "node_modules, apps/web/node_modules" } else { "node_modules" }, if n % 4 == 3 { "Frees less: pnpm shares these files" } else { "" }, 1_400_000 / (n as u64 + 1)));
        if n < 9 {
            things.push(thing(Kind::Build, "build", if n == 3 { ".next, .turbo" } else { ".next" }, "", 640_000 / (n as u64 + 1)));
        }
        if n == 4 {
            things.push(Thing { id: "b1".into(), kind: Kind::Branch, what: "uanops/next-16.5.3".into(), note: "All of it is in origin/main".into(), kb: None, blocked: None, ..thing(Kind::Branch, "b", "", "", 0) });
        }
    }
    let cache = |tool: &str, note: &str, kb| Thing { id: format!("cache:{tool}"), kind: Kind::Cache, project: None, host: HostId::Local, what: tool.into(), folders: vec![], note: note.into(), kb: Some(kb), used_ms: None, blocked: None };
    things.extend([cache("pnpm", "Only what no project uses goes, so it frees less than this", 12_516_736), cache("npm", "Everything npm has downloaded", 2_614_720)]);
    things.sort_by(|a, b| (a.kind, a.blocked.is_some(), b.kb).cmp(&(b.kind, b.blocked.is_some(), a.kb)));
    s.tidy.ticks = things.iter().filter(|t| t.kind == Kind::Build).take(4).map(|t| t.id.clone()).collect();
    let glances = vec![Glance { project: s.apps[6].id.clone(), text: "3 stashes".into(), git: true }];
    s.tidy.look = Some(Look { at_ms: now - 120_000, things, glances, disks: vec![(HostId::Local, (224_395_264, 1_055_916_032))], problems: vec![] });
    s.page = ui::TIDY;
}

/// The checks of the second project, with or without steps that are left out.
fn fixture_checks(s: &mut State, odd: bool) {
    use uanops_core::patch::{Checks, Found};
    let found = |name: &str, command: &str, own: bool, usual: bool, left: &[&str]| Found { name: name.into(), command: command.into(), own, usual, off: false, left_out: left.iter().map(|l| l.to_string()).collect() };
    let left: &[&str] = if odd { &["tsx scripts/sync-content.ts"] } else { &[] };
    let mut all = vec![found("Types", "node node_modules/typescript/bin/tsc --noEmit", false, true, &[]), found("Lint", "pnpm run lint", false, true, &[]), found("Build", "next build", false, true, left), found("Pages", uanops_core::pages::DOES, false, true, &[])];
    if odd {
        all.insert(2, found("Tests", "vitest run --project unit", true, true, &[]));
        all.push(found("Links", "node scripts/check-links.mjs public", true, false, &[]));
    }
    let run = all.iter().filter(|f| !odd || f.name != "Lint").map(|f| (f.name.clone(), vec![f.command.clone()])).collect();
    s.patching.checks = Some((s.apps[1].id.clone(), Ok(Checks { run, left_out: left.iter().map(|l| l.to_string()).collect(), found: all, on_install: vec![], no_lint: None })));
}

/// A project before (0), during (1) and after an update that went well (2) or broke the build (3).
/// Biome being set up, in a project with every check there is, or more.
fn linting(s: &mut State, n: usize) {
    updating(s, 1);
    let id = s.apps[1].id.clone();
    let checks = |when: &str| ["Types", "Lint", "Tests", "Build", "Pages"].into_iter().map(|c| format!("{c}, {when} the update")).chain((13..n).map(|i| format!("Own check {}, {when} the update", i - 12))).collect::<Vec<_>>();
    let names: Vec<String> = [checks("before"), vec!["Installing".into(), "Looking at the code".into()], checks("after"), vec!["Scanning again".into()]].concat().into_iter().take(n).collect();
    let step = |(i, t): (usize, &String)| crate::ui::patch::Step { text: t.clone(), begun: std::time::Instant::now() - std::time::Duration::from_secs((n - i) as u64 * 9), result: if i + 1 == n { "" } else { "Passes" }.into() };
    s.patching.steps.insert(id.clone(), names.iter().enumerate().map(step).collect());
    s.patching.now.insert(id.clone(), names.last().unwrap().clone());
    s.busy.insert(id, crate::live::LINTING);
}

/// An update that stopped for the install scripts of these packages: name, version, what they run, and the answer.
fn asks(s: &mut State, all: &[(&str, &str, &str, Option<bool>)]) {
    use uanops_core::builds::{ASKS, Build};
    let x = &mut s.apps[1];
    let mut q: uanops_core::registry::Project = x.project.clone().unwrap_or_else(|| serde_json::from_value(serde_json::json!({ "id": x.id, "name": x.name, "path": "/home/me/code/tidepool", "port": 3001, "category": "X" })).unwrap());
    q.builds = all.iter().map(|(n, v, r, a)| (n.to_string(), Build { runs: r.to_string(), version: v.to_string(), allow: *a })).collect();
    x.project = Some(q);
    s.patching.failed.insert(x.id.clone(), ("Not updated", format!("{ASKS}:")));
}
fn updating(s: &mut State, how: usize) {
    use uanops_core::patch::{Change, Check, Patch, Stage};
    let id = s.apps[1].id.clone();
    (s.apps[1].on, s.apps[1].ours, s.page, s.tab) = (false, false, 10, 3);
    fixture_checks(s, how == 0);
    let patch = |stage, package: &str, from: &str, to: &str, broke: bool, ago| Patch {
        at_ms: uanops_core::packages::now_ms() - ago, stage, still: vec![], unsure: false, skipped: vec![], notes: vec![], fingerprint: String::new(), pull_request: None, linted: None, built: None, stuck: None,
        changes: vec![Change { package: package.into(), from: Some(from.into()), to: Some(to.into()), forced: false, severity: Some(Severity::Critical), fixes: [package.to_string()].into(), now: Some(to.into()), mended: None }],
        checks: [("Types", true, true), ("Lint", false, false), ("Build", true, !broke)].map(|(n, b, a)| Check { name: n.into(), before: Some(b), after: Some(a),
            output: if n == "Build" && broke { "Failed to compile.\n\n./src/reports/export.ts:14:9\nType error: Property 'unstable_after' does not exist on type 'typeof import(\"next/server\")'.".into() } else if n == "Lint" { "> next lint\nInvalid project directory provided, no such directory: /x/lint".into() } else { String::new() } }).into(),
    };
    let old = patch(Stage::Committed, "harbourfetch", "7.1.0", "7.4.2", false, 900_000_000);
    match how {
        0 => {
            let skipped = [("lucide-react", "1.95.0", 20), ("@types/node", "26.6.12", 41)].map(|(n, v, h)| uanops_core::patch::Skipped { package: n.into(), needs: n.into(), version: v.into(), until_ms: uanops_core::packages::now_ms() + h * 3_600_000 - 9, took: None }).into();
            s.patching.past.insert(id, vec![Patch { skipped, ..old }]);
            live::tally(s);
        }
        1 => {
            let ago = |s: u64| std::time::Instant::now() - std::time::Duration::from_secs(s);
            let steps = [("Types, before the update", "Passes", 95), ("Lint, before the update", "Already failing", 89), ("Build, before the update", "Passes", 82), ("Installing", "", 47), ("Types, after the update", "Passes", 39), ("Lint, after the update", "Still failing", 33), ("Build, after the update", "", 26)];
            s.patching.steps.insert(id.clone(), steps.map(|(t, r, a)| crate::ui::patch::Step { text: t.into(), begun: ago(a), result: r.into() }).into());
            s.log = (uanops_core::patch::log_id(&id), "$ npm install --no-audit --no-fund\nadded 2 packages, and changed 3 packages in 8s\n\n$ npm run build\n> next build\n\n  Next.js 16.5.3 (Turbopack)\n  Creating an optimized production build\n  Compiled successfully in 11.4s\n  Running TypeScript\n  Collecting page data\n  Generating static pages (18/42)".into());
            s.patching.now.insert(id, "Build, after the update".into());
        }
        n => {
            let mut now = patch(Stage::Applied, "quayrouter", "4.2.0", "4.3.1", n == 3, 180_000);
            now.changes.push(Change { package: "lucide-react".into(), from: Some("1.73.0".into()), to: Some("1.94.2".into()), forced: false, severity: None, fixes: Default::default(), now: Some("1.94.2".into()), mended: None });
            now.skipped = [("lucide-react", "lucide-react", "1.95.0", 43), ("knotparse", "knot-entities", "8.2.0", 1)].map(|(a, b, v, h)| uanops_core::patch::Skipped { package: a.into(), needs: b.into(), version: v.into(), until_ms: uanops_core::packages::now_ms() + h * 3_600_000 - 9, took: (h == 43).then(|| "1.94.2".into()) }).into();
            now.checks.push(Check { name: "Pages".into(), before: Some(true), after: Some(true), output: String::new() });
            s.patching.past.insert(id, vec![now, old]);
            s.patching.past.insert(s.apps[12].id.clone(), vec![patch(Stage::Applied, "react", "19.2.4", "19.3.1", false, 60_000)]);
            s.patching.now.insert(s.apps[14].id.clone(), "Installing".into());
            s.patching.failed.insert(s.apps[16].id.clone(), ("Not updated", "Its package.json or lockfile has changes that are not committed: commit those first".into()));
        }
    }
}
/// Overrides that were just fixed, instead of an update.
fn mended(s: &mut State) {
    let d = &mut s.patching.past.get_mut(&s.apps[1].id).unwrap()[0];
    let one = d.changes[0].clone();
    d.changes = ["sailbag", "gullsocket"].map(|n| uanops_core::patch::Change { package: n.into(), from: None, to: None, now: None, severity: None, fixes: Default::default(), mended: Some("override removed (OA009)".into()), ..one.clone() }).into();
    (d.skipped, d.notes) = (vec![], vec!["No installed version changed.".into()]);
}
/// A lint script that cannot run any more.
fn no_lint(s: &mut State) {
    updating(s, 0);
    let style = |all: &[&str]| uanops_core::lint::Style { projects: all.iter().map(|x| x.to_string()).collect(), text: "{}".into() };
    s.open.styles = Some(vec![style(&["Orchard", "Lantern", "Millrace"])]);
    if let Some((_, Ok(c))) = &mut s.patching.checks { c.no_lint = Some(uanops_core::lint::NoLint::NextLint); }
}
/// Biome in place for longer.
fn lint_tab(s: &mut State) {
    updating(s, 2);
    linted(s);
    let mut l = s.patching.past.get_mut(&s.apps[1].id).unwrap().remove(0).linted.unwrap();
    l.rules.drain(..2);
    s.open.lint = Some(Ok(Some(l)));
    s.tab = ui::project::LINT;
}
/// Biome just set up, with what it found.
fn linted(s: &mut State) {
    use uanops_core::lint::{Level, Linted, Rule};
    let d = &mut s.patching.past.get_mut(&s.apps[1].id).unwrap()[0];
    let rule = |name: &str, level, says: &str, count: usize| Rule { name: name.into(), level, says: says.into(), count, places: (0..count).map(|n| (["app/page.tsx", "components/footer.tsx", "app/blog/[slug]/page.tsx"][n % 3].to_string(), 12 + 31 * n as u32)).collect() };
    d.linted = Some(Linted { version: "2.6.11".into(), config: "{}".into(), made: true, was: "next lint".into(), script: "biome lint app components lib".into(), targets: vec![], rules: vec![
        rule("suspicious/noArrayIndexKey", Level::Error, "Avoid using the index of an array as key property in an element.", 23), rule("a11y/noSvgWithoutTitle", Level::Error, "Alternative text title element cannot be empty", 5),
        rule("a11y/useValidAnchor", Level::Error, "Provide a valid value for the attribute href.", 1), rule("security/noDangerouslySetInnerHtml", Level::Warning, "Avoid passing content using the dangerouslySetInnerHTML prop.", 10), rule("style/useImportType", Level::Warning, "Some named imports are only used as types.", 9)] });
    (d.changes, d.skipped) = (vec![uanops_core::patch::Change { package: uanops_core::lint::BIOME.into(), from: None, to: Some("2.6.11".into()), now: Some("2.6.11".into()), severity: None, fixes: Default::default(), ..d.changes[0].clone() }], vec![]);
}
fn recorded(s: &mut State) {
    let line = |ago: u64, what: &str, package: &str, detail: &str, change, bad| uanops_core::record::Entry { at_ms: uanops_core::packages::now_ms() - ago * 60_000, what: what.into(), package: package.into(), detail: detail.into(), change, bad };
    (s.open.recorded, s.open.record) = (true, Some(Ok(vec![
        line(12, "Check finished", "", "4 found", false, false), line(12, "Vulnerability seen", "quayrouter 4.2.0", "critical: CVE-2026-1000", false, false), line(12, "Check begun", "", "", false, false),
        line(300, "Committed", "", "4be1c02a chore(deps): clean up 2 overrides", true, false), line(304, "Installed and checked", "3 packages", "quayrouter 4.2.0 to 4.2.3, knotparse 2.1.0 to 2.1.4, harbourfetch 1.8.2 to 1.9.0. Passed: Types, Tests; failed: Build; not run: Lint", true, true),
        line(305, "Override fixed", "harbourfetch", "OA009: override removed", true, false), line(305, "Override fixed", "gullsocket", "OA009: override removed", true, false), line(2000, "Put back", "", "reefmatch would be vulnerable again without this override", true, true)])));
}
/// Updates that wait in many projects: fine, behind the remote, never checked, and with something wrong.
fn finished(s: &mut State) {
    updating(s, 3);
    (s.page, s.apps[8].behind, s.apps[7].ahead) = (ui::PATCHES, 3, 2);
    let one = s.patching.past[&s.apps[12].id][0].clone();
    for (n, i) in [6, 7, 8, 9, 10].into_iter().enumerate() {
        let mut d = one.clone();
        d.checks = if n == 3 { vec![] } else { d.checks.into_iter().filter(|c| c.name != "Lint").collect() };
        d.changes.extend(["postcss", "sharp"].into_iter().take(n % 3).map(|name| uanops_core::patch::Change { package: name.into(), ..d.changes[0].clone() }).collect::<Vec<_>>());
        s.patching.past.insert(s.apps[i].id.clone(), vec![d]);
    }
}
fn old_installs() -> Vec<uanops_core::stale::Stale> {
    [("next", Some("16.5.0"), Some("16.4.0")), ("react", Some("19.3.1"), Some("19.2.4")), ("zod", Some("4.9.1"), None)]
        .map(|(n, l, i)| uanops_core::stale::Stale { package: n.into(), locked: l.map(String::from), installed: i.map(String::from) }).into()
}
/// Updates committed over the last months.
fn fixture_weeks(s: &mut State) {
    let now = uanops_core::packages::now_ms();
    for (week, n) in [4, 27, 83, 31, 9, 64, 52, 18, 45, 0, 71, 38].into_iter().enumerate() {
        let change = serde_json::json!({ "package": "zod", "from": "4.9.0", "to": "4.9.1", "forced": false, "severity": null, "fixes": [], "now": "4.9.1" });
        let past = serde_json::from_value(serde_json::json!([{ "at_ms": now - week as u64 * 7 * 86_400_000, "stage": "committed", "changes": vec![change; n], "checks": [], "still": [], "notes": [], "fingerprint": "", "pull_request": null }])).unwrap();
        s.patching.past.insert(s.apps[20 + week].id.clone(), past);
    }
}
fn fixture_events(s: &mut State) {
    let mut at = uanops_core::packages::now_ms();
    let apps: Vec<String> = s.apps.iter().map(|a| a.id.clone()).collect();
    let mut add = |ago: u64, area, i: usize, how, text: &str, detail: &str| {
        at -= ago * 60_000;
        s.events.push(Event { at_ms: at, area, project: Some(apps[i].clone()), how, text: text.into(), detail: detail.into(), severity: None });
    };
    use Area::*;
    use How::*;
    add(0, Servers, 1, Done, "Started", "");
    add(4, Servers, 4, Failed, "Ended by itself with code 1", "");
    add(9, Packages, 12, Warn, "Updated react", "Build fails since then\nreact from 19.2.4 to 19.3.1");
    add(12, Security, 1, Warn, "2 new vulnerabilities published", "critical in quayrouter: Request smuggling through rewrites\nhigh in knotparse: Denial of service through surrogate pairs");
    add(31, Git, 13, Done, "Committed 3 files", "Fix the harbour map on small screens");
    add(1, Git, 13, Failed, "Could not push", "remote: Permission to harbour/map denied.\nfatal: unable to access 'https://***@github.com/harbour/map/': The requested URL returned error: 403");
    add(55, Security, 7, Done, "Turned Safe Chain on for installs", "");
    for i in 0..30 {
        add(140 + i * 37, Packages, 14 + i as usize % 12, Done, "Updated undici, zod and 3 more", "undici from 7.1.0 to 7.4.2");
        add(6, Git, 14 + i as usize % 12, Done, "Committed the update", "");
        add(2, Servers, 14 + i as usize % 12, Done, "Restarted", "");
    }
    for e in s.events.iter_mut().filter(|e| e.area == Security && e.how == Warn) {
        e.severity = Some(Severity::Critical);
    }
    let old = s.events.iter().filter(|e| uanops_core::notices::kind(e).is_some()).nth(2).map_or(0, |e| e.at_ms);
    s.notices = serde_json::from_value(serde_json::json!({ "begun": true, "read_to": old })).unwrap();
    live::ring(s);
}
/// Packages with a vulnerability or a blocked fix have invented names that are not on npm: nobody should read a problem
/// here as one of a real package. Screenshots of these scenes are public.
fn fixture_scans(s: &mut State) {
    let some = |v: &str| Some(v.to_string());
    let old = |name: &str, from: &str, latest: &str, size| Outdated { name: name.into(), current: some(from), latest: latest.into(), size, dev: false };
    let find = |package: &str, severity, title: &str, from: &str, fix| Finding {
        package: package.into(), severity, current: some(from), fix, breaking: false, direct: true, via: vec![], holders: vec![],
        advisories: vec![Advisory { title: title.into(), severity, url: Some(format!("https://github.com/advisories/GHSA-{package}-0000")), cves: vec![format!("CVE-2026-{}", 10000 + package.bytes().map(u32::from).sum::<u32>())], seen_by: vec!["npm audit".into(), "CVE Lite".into()], used: (package == "quayrouter").then(|| vec!["app/routes.ts".into(), "app/harbour/page.tsx".into()]), likely: Some(594), early: false }],
    };
    for (i, a) in s.apps.iter().enumerate() {
        let mut outdated = vec![old("@types/node", "26.6.5", "26.6.12", Size::Patch), old("typescript", "6.0.3", "7.1.2", Size::Major)];
        let mut findings = Vec::new();
        if i % 2 == 0 { outdated.push(old("react", "19.2.4", "19.3.1", Size::Minor)); }
        if i % 3 == 1 { outdated.extend([old("quayrouter", "4.2.0", "4.3.1", Size::Minor), old("lucide-react", "1.73.0", "1.95.0", Size::Minor), old("eslint", "9.0.0", "10.17.0", Size::Major)]); }
        if i % 12 == 1 { findings.push(find("quayrouter", Severity::Critical, "Request smuggling through rewrites", "4.2.0", Fix::Update { to: some("4.3.1") })); }
        if i % 6 == 1 { findings.push(find("knotparse", Severity::High, "Denial of service through surrogate pairs", "7.3.0", Fix::Override { to: some("8.1.1") }));
            let by = |package: &str, version: &str, newest: &str| Holder { package: package.into(), version: version.into(), accepts: "^7.3.0".into(), through: "hullscrape".into(), through_version: "1.2.0".into(), newest: some(newest) };
            findings.last_mut().unwrap().holders = vec![by("hullscrape", "1.2.0", if i % 12 == 1 { "1.2.0" } else { "1.3.0" }), by("knotparse-stream", "7.1.2", "1.2.0")]; }
        if i % 5 == 2 { findings.push(find("reefmatch", Severity::Moderate, "Slow matching of nested patterns", "10.2.6", Fix::None));
            let new = &mut findings.last_mut().unwrap().advisories[0];
            (new.early, new.url, new.seen_by, new.likely) = (true, some("https://example.com"), vec!["CVE Lite".into()], None); }
        let force = |package: &str| Override { package: package.into(), version: ">=7.5.1".into(), quiet: true };
        let overrides = if i % 4 == 1 { vec![force("sailbag"), force("gullsocket"), force("knotparse")] } else { vec![] };
        let rule = |n: &str, severity, message: &str, package: &str| Hygiene { rule: n.into(), severity, package: package.into(), message: message.into(), details: format!("{package} is forced to >=7.5.1, but every package that asks for it accepts only versions in that range."), url: Some("https://example.com".into()), mend: match n { "OA009" => some("override removed"), "OA011" => some("override limited to >=7.5.1 <8"), "OA003" => some("override moved to pnpm.overrides"), _ => None }, reinstall: n == "OA008", evidence: None };
        let mut hygiene = Vec::new();
        if i % 4 == 1 { hygiene.extend([rule("OA009", Severity::Low, "All parent dependency ranges are contained within the override range", "sailbag"), rule("OA009", Severity::Low, "All parent dependency ranges are contained within the override range", "gullsocket")]); }
        if i % 9 == 1 { hygiene.push(rule("OA008", Severity::High, "Override floor not applied - vulnerable copy still on disk", "sailbag")); }
        if i % 5 == 1 { hygiene.push(rule("OA003", Severity::Moderate, "Override declared in wrong package-manager section", "semver")); }
        let dep = |name: &str, version: &str, range: Option<&str>, dev| Dep { name: name.into(), version: some(version), range: range.map(String::from), dev,
            members: match name { "eslint" | "typescript" if i == 1 => vec!["apps/web".into(), "packages/ui".into(), "packages/api".into()], "lucide-react" if i == 1 => vec!["apps/web".into()], _ => vec![] } };
        let mut deps = vec![dep("typescript", "6.0.3", Some("^6.0.0"), true), dep("reefmatch", "10.2.6", None, false), dep("semver", if i % 2 == 0 { "7.8.1" } else { "6.3.1" }, None, false), dep("harbourfetch", "7.4.2", None, false)];
        if i % 6 != 5 {
            let v = ["19.3.1", "19.2.4", "19.3.1", "18.3.1", "19.2.4"][i % 5];
            deps.extend([dep("react", v, Some(&format!("^{v}")), false), dep("react-dom", v, Some(&format!("^{v}")), false), dep("@types/node", ["26.6.5", "24.1.0"][i % 7 / 6], Some("^26"), true)]);
        }
        if i % 3 == 1 { deps.extend([dep("next", if i % 12 == 1 { "16.4.0" } else { "16.5.3" }, Some("^16.4.0"), false), dep("quayrouter", if i % 12 == 1 { "4.2.0" } else { "4.3.0" }, Some("^4.2.0"), false), dep("lucide-react", "1.73.0", Some("^1.70.0"), false), dep("eslint", "9.0.0", Some("^9"), true), dep("knotparse", "7.3.0", None, false)]); }
        if i % 4 == 2 { deps.extend([dep("zod", ["4.6.7", "4.9.1", "3.25.0"][i % 3], Some("^4.0.0"), false), dep("tailwindcss", "4.4.0", Some("^4"), true)]); }
        let problems = if i == 7 { vec!["npm audit gave no answer in 90 s".into()] } else { vec![] };
        let now = uanops_core::packages::now_ms();
        s.scans.insert(a.id.clone(), Ok(Scan { late: vec![], patience: String::new(), base: None, server: String::new(), bare: false, no_lint: (i % 6 == 1).then_some(uanops_core::lint::NoLint::NextLint), records: vec![], path: a.path.clone(), manager: ["npm", "npm", "pnpm", "npm", "pnpm", "npm", "yarn", "npm", "bun"][i % 9].into(), scanned_ms: now - 720_000, expires_ms: now, fingerprint: String::new(), outdated, findings, overrides, hygiene, tools: [("cve-lite".to_string(), Fared::Ran), ("safe-chain".to_string(), Fared::Ran)].into(), stale: if i % 4 == 1 { old_installs() } else { vec![] }, deps, problems, looked: Default::default() }));
    }
    s.scans.insert(s.apps[9].id.clone(), Err("it has no package.json".into()));
    let (id, holds) = (s.apps[1].id.clone(), ["eslint"]);
    s.apps[1].project = serde_json::from_value(serde_json::json!({ "id": id, "name": s.apps[1].name, "path": "/x", "port": 3001, "category": "X",
        "holds": holds, "gates": ["safe-chain"], "autostart": true, "scripts": { "dev": "pnpm dev", "build": "pnpm build" }, "env": { "API_URL": "x", "FEATURE_REPORTS": "1" } })).ok();
    s.package = some("quayrouter");
    let (p, ago) = (s.apps[1].project.clone().unwrap(), |h: u64| uanops_core::packages::now_ms() / 1000 - h * 3600);
    live::open_page(s, &p);
    let commit = |hash: &str, title: &str, h| Commit { hash: hash.into(), title: title.into(), author: "Robin".into(), at: ago(h) };
    s.open.details = Some(Ok(Details { version: "2.4.0".into(), description: "Tide tables and harbour notes.".into(), node: "24.22.1".into(), manager: "pnpm".into(),
        scripts: [("dev", "next dev --port 3001"), ("build", "next build"), ("test", "vitest run"), ("lint", "eslint .")].map(|(a, b)| (a.into(), b.into())).into(),
        cache_kb: Some(217_000), dev_lock: false, cpu: Some(4.0), health: Some(Health { ok: true, says: "200 in 12 ms".into() }), vercel: Some("tidepool".into()),
        git: Some(Repo { root: "/x".into(), branch: "main".into(), upstream: some("origin/main"), has_remote: true,
            files: [("Changed", "src/reports/export.ts"), ("Changed", "src/reports/table.tsx"), ("Changed", "package.json"), ("New", "src/reports/filters.ts")].map(|(what, path)| Change { what, path: path.into() }).into(),
            commits: vec![commit("4be1c02", "Fix report export when a filter is empty", 2), commit("a90d11e", "Patch and minor updates", 380), commit("77c3f5a", "Add monthly report view", 450), commit("1d2ab90", "Tidy table spacing", 500)],
            branches: ["main", "reports-v2", "fix/session-timeout"].map(String::from).into(), remote_branches: vec!["origin/harbour-map".into()],
            stashes: vec![Stash { hash: "s1".into(), title: "On main: chart colours".into(), at: ago(30) }] }) }));
    live::tally(s);
}

/// Someone's own work beside an update that waits for its commit.
fn waiting_too(s: &mut State, lint: bool) {
    fixture(s); finished(s);
    (s.page, s.tab, s.sel) = (10, 2, 1);
    let mut d = s.patching.past[&s.apps[6].id][0].clone();
    d.fingerprint = "1 package.json\n2 pnpm-lock.yaml\n".into();
    d.linted = lint.then(Default::default);
    s.patching.past.insert(s.apps[1].id.clone(), vec![d]);
    s.apps[1].path = "/x".into();
    if let Some(Ok(Details { git: Some(g), .. })) = &mut s.open.details {
        g.files.push(Change { what: "Changed", path: "pnpm-lock.yaml".into() });
        if lint { g.files.push(Change { what: "New", path: "biome.json".into() }); }
    }
    s.open.ticks.insert("src/reports/filters.ts".into(), false);
}

fn leaks(s: &mut State) {
    use uanops_core::leaks::Leak;
    s.settings.gitleaks = true;
    let at = s.sel;
    s.apps[at].ahead = 2;
    let one = |rule: &str, file: &str, line, commit: &str| Leak { rule: rule.into(), file: file.into(), line, commit: commit.into(), id: format!("{commit}:{file}:{rule}:{line}") };
    s.leaks.insert(s.apps[s.sel].id.clone(), vec![one("generic-api-key", "scripts/import-tides.ts", 14, "4be19c02d7"), one("github-pat", "src/reports/publish.ts", 8, "a91f3e77b0")]);
}

fn unlinked(s: &mut State) {
    use uanops_core::vercel::{Site, Team};
    (s.page, s.tab, s.settings.vercel) = (10, 0, true);
    if let Some(Ok(d)) = &mut s.open.details { d.vercel = None; }
    let team = |name: &str| Team { id: name.into(), slug: name.into(), name: name.into(), current: false };
    let site = |name: &str, url: &str| Site { id: name.into(), name: name.into(), url: url.into() };
    s.deploys.linking = Some(ui::deploys::Linking { id: s.apps[s.sel].id.clone(), teams: vec![team("Harbour Works"), team("Tide Lab")],
        sites: Some(vec![site("tidepool", "https://tidepool.example"), site("ledger-api", ""), site("paper-lantern", "https://paper-lantern.vercel.app")]), ..Default::default() });
}

fn fixture_deploys(s: &mut State) {
    use uanops_core::vercel::{Deployment, Stage};
    (s.page, s.tab, s.settings.vercel) = (10, ui::project::DEPLOYS, true);
    let id = s.apps[s.sel].id.clone();
    let made = |n: u32, stage, target: &str, minutes: u64, branch: &str, title: &str| Deployment { url: format!("https://tidepool-{n}.vercel.app"), stage, target: target.into(), at_ms: uanops_core::packages::now_ms() - minutes * 60_000, branch: branch.into(), title: title.into(), pushed: !title.is_empty() };
    s.deploys.lists.insert(id.clone(), Ok(vec![made(5, Stage::Building, "preview", 1, "", ""), made(4, Stage::Ready, "production", 130, "main", "Fix report export when a filter is empty"),
        made(3, Stage::Failed, "preview", 390, "reports-v2", "Group the report by harbour"), made(2, Stage::Ready, "production", 1500, "main", "Patch and minor updates"), made(1, Stage::Cancelled, "preview", 3000, "fix/session-timeout", "Keep sessions for a day")]));
    s.deploys.now.insert(id.clone(), false);
    s.log = (uanops_core::vercel::log_id(&id), "$ vercel deploy --yes\nUploading 48 files\nBuilding\nCreating an optimized production build".into());
}

fn backing_up(s: &mut State) {
    use ui::backup::{Form, Stage};
    (s.page, s.tab) = (10, 0);
    (s.apps[s.sel].on, s.apps[s.sel].ours) = (false, false);
    let look = uanops_core::backup::Look { folder: "/home/me/work/tidepool".into(), files: 1284, bytes: 96 << 20, env: vec![".env.local".into()], left_out: vec!["node_modules".into(), ".next".into()], left_kb: 1_340_000,
        only_here: vec!["3 commits not pushed".into(), "1 stash".into(), "2 files not committed".into(), "1 file with variables, such as .env".into()], to_push: 3,
        warnings: vec!["Databases and other data in Docker are not in it".into()], ..Default::default() };
    s.backup.form = Some(Form { id: s.apps[s.sel].id.clone(), to: TextEdit::new("/mnt/d/Backups"), env: true, zip: false, free: false, whole: false, archive: false, links: false, online: None, address: TextEdit::new(""), step: None, look: Some(look), asked: 1, stage: Stage::Ready, problem: None });
}
fn archiving(s: &mut State) {
    backing_up(s);
    let f = s.backup.form.as_mut().unwrap();
    f.archive = true;
    f.look.as_mut().unwrap().site = Some(uanops_core::online::Look { found: uanops_core::online::Found::Offline, previews: 2, packages: 412, blind: None });
    f.look.as_mut().unwrap().warnings.push("The archive would be on the same disk as the project, so it is lost with it when that disk fails".into());
}
fn site(s: &mut State, found: uanops_core::online::Found) {
    archiving(s);
    s.backup.form.as_mut().unwrap().look.as_mut().unwrap().site = Some(uanops_core::online::Look { found, previews: 0, packages: 412, blind: Some("not watched, because they are not from npm's registry: @tidepool/db".into()) });
}
fn on_vercel() -> uanops_core::online::Found {
    uanops_core::online::Found::Online { url: "https://tidepool.example".into(), page: "https://vercel.com/me/tidepool".into() }
}
fn archived(s: &mut State) {
    use uanops_core::online::{Known, Online, Watch};
    use uanops_core::archive::{Archived, Going, State as How};
    let now = uanops_core::packages::now_ms();
    let one = |n: u64, name: &str, going, how| (Archived { at_ms: now - n * 86_400_000, id: name.to_lowercase(), name: name.into(), host: Default::default(), folder: format!("/home/me/work/{}", name.to_lowercase()), file: format!("/mnt/d/Backups/{}-2026-12-25-101500.tar.gz", name.to_lowercase()), bytes: (n * 13) << 20, made_ms: now, going, online: Some(Online::No { at_ms: now - n * 86_400_000, said: n.is_multiple_of(2) }) }, how);
    let with = |mut x: (Archived, How), online| { x.0.online = online; x };
    let watch = || Watch { url: "https://atlas.example".into(), versions: (0..312).map(|n| (format!("p{n}"), ["1.0.0".to_string()].into())).collect(), checked_ms: Some(now - 2 * 3_600_000), ..Default::default() };
    let bad = Known { package: "gull".into(), version: "1.0.0".into(), severity: uanops_core::packages::Severity::Critical, title: "Steals chips".into(), url: None };
    (s.page, s.filter, s.only) = (1, ui::archive::FILTER, None);
    s.backup.archives = Some(Ok(vec![
        with(one(1, "Atlas", None, How::Here), Some(Online::Yes(Box::new(Watch { found: vec![bad], ..watch() })))),
        with(one(5, "Reef", None, How::Here), Some(Online::Yes(Box::new(Watch { url: "https://reef.example".into(), checked_ms: Some(now - 5 * 86_400_000), problem: Some("npm advisories: could not resolve host".into()), ..watch() })))),
        with(one(6, "Sandbar", None, How::Here), None),
        one(1, "Orchard", None, How::Here), one(2, "Harbour", Some(Going::Clearing), How::Finish), one(3, "Lantern", Some(Going::Aside), How::PutBack), one(9, "Quarry", None, How::Gone), one(40, "Meadow", None, How::Changed)]));
}
fn restoring(s: &mut State) {
    use uanops_core::backup::About;
    s.page = ui::ADD;
    s.distros = vec!["Ubuntu-24.04".into()];
    let mut project = s.apps.iter().find_map(|a| a.project.clone()).unwrap();
    project.name = "Orchard".into();
    let about = About { format: 1, made_ms: uanops_core::packages::now_ms() - 3 * 86_400_000, uanops: "0.1.33".into(), system: "linux".into(), inside: String::new(), files: 1284, bytes: 96 << 20, env: true, any_env: Some(true),
        left_out: vec!["node_modules".into()], programs: vec!["node v24.1.0".into(), "pnpm 11.2.0".into()], project, updates: vec![] };
    s.backup.restore = Some(ui::backup::Restore { file: TextEdit::new("/mnt/d/Backups/orchard-2026-12-25-101500.tar.gz"), to: TextEdit::new("/home/me/work/orchard"), about: Some(about), ..Default::default() });
}

fn add_form(s: &mut State) {
    s.page = ui::ADD;
    s.distros = vec!["Ubuntu-24.04".into(), "Debian".into()];
    let found = uanops_core::add::Found { host: uanops_core::registry::HostId::Wsl("Debian".into()), path: "/home/me/work/orchard".into(), name: "orchard".into(), description: String::new(),
        port: 3105, dev: "pnpm run dev".into(), build: "pnpm run build".into(), manager: "pnpm".into(), has_package: true, starts: vec![], packages: false, lacks: vec![] };
    s.add.fill(found, "Client");
}

/// Two machines, one of them without all that its projects need.
fn lacking(s: &mut State) {
    use uanops_core::needs::{Machine, Program};
    use uanops_core::registry::HostId;
    let one = |name, version: Option<&str>, site, what_for| Program { name, version: version.map(String::from), site, what_for, ..Default::default() };
    let node = |v| one("Node.js", Some(v), "https://nodejs.org", "Starts, scans and updates projects.");
    let git = one("Git", Some("2.52.0"), "https://git-scm.com", "Shows what changed, and lets you undo an update.");
    let npm = one("npm", Some("11.6.0"), "https://docs.npmjs.com", "Looks up updates and vulnerabilities.");
    let what = "Installs packages and runs scripts.";
    s.needs.all = vec![
        Machine { host: HostId::Local, problem: None, programs: vec![node("24.11.0"), npm.clone(), git.clone()] },
        Machine { host: HostId::Wsl("Debian".into()), problem: None, programs: vec![
            Program { too_old_for: vec![("tidepool".into(), ">=22.12".into()), ("orchard".into(), ">=22".into())], ..node("20.9.0") }, npm, git, one("curl", Some("8.5.0"), "", "Looks up packages and versions."),
            Program { used_by: vec!["ledger-api".into(), "orchard".into(), "marlow-studio".into()], ..one("pnpm", None, "https://pnpm.io/installation", what) }] },
    ];
}
/// Nothing added yet, on a computer with or without what UanOps needs.
fn first_run(s: &mut State, installed: bool) {
    (s.source, s.page) = (Source::Live, 0);
    s.apps.clear();
    let program = |name, version: &str, site, what_for| uanops_core::needs::Program { name, version: installed.then(|| version.into()), site, what_for, ..Default::default() };
    let folders: &[&str] = if installed { &["/home/me/Projects", "/home/me/Documents/GitHub"] } else { &[] };
    s.add.path = TextEdit::new(folders.first().copied().unwrap_or_default());
    s.add.ready = Some(uanops_core::add::Ready {
        programs: vec![program("Node.js", "24.11.0", "https://nodejs.org", "Starts, scans and updates projects."), program("Git", "2.52.0", "https://git-scm.com", "Shows what changed, and lets you undo an update.")],
        folders: folders.iter().map(|f| f.to_string()).collect(),
    });
}
fn fixture_found(s: &mut State, n: usize) {
    use uanops_core::add::{Found, Many};
    let names = ["tidepool", "ledger-api", "orchard", "fieldnotes", "marlow-studio", "paper-lantern", "weekend-map", "shared-types", "harbour-booking"];
    let found = (0..n).map(|i| {
        let (name, managed) = (names[i % names.len()], ["npm", "pnpm"][i % 2]);
        let name = if i < names.len() { name.to_string() } else { format!("{name}-{}", i / names.len() + 1) };
        Found { host: Default::default(), path: format!("/home/me/Projects/{}{name}", ["", "clients/"][i % 2]), description: String::new(), port: 3000 + 10 * i as u16,
            dev: if name.starts_with("shared") { String::new() } else { format!("{managed} run dev") }, build: String::new(), manager: managed.into(), has_package: true, starts: if i == 2 { vec!["filter.sync.clean = node tools/sync.js".into()] } else { vec![] }, packages: false, lacks: vec![], name }
    }).collect();
    s.add.list(Many { host: Default::default(), folder: "/home/me/Projects".into(), found, here: 0, broken: vec![], more: false, lacking: if n == 9 { vec!["pnpm".into()] } else { vec![] } }, "Projects");
}

fn scanning(s: &mut State, done: usize) {
    s.scanning = Some((done, s.apps.len()));
    s.scanning_now = s.apps[done..done + 5].iter().map(|a| a.id.clone()).collect();
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

/// A shell that has said a bit of everything, and one behind it.
fn terminals(s: &mut State) {
    use crate::term::{Size, still};
    use ui::terminal::{Life, Tab};
    let said = "\x1b[1;32mme@debian\x1b[0m:\x1b[1;34m~/work/tidepool\x1b[0m$ git status --short\r\n \x1b[31mM\x1b[0m src/app/page.tsx\r\n\x1b[31m??\x1b[0m notes.md\r\n\
\x1b[1;32mme@debian\x1b[0m:\x1b[1;34m~/work/tidepool\x1b[0m$ npm run dev\r\n\r\n> tidepool@2.4.0 dev\r\n> next dev --port 3001\r\n\r\n   \x1b[1;38;5;141m▲ Next.js 16.1.0\x1b[0m\r\n   - Local:   \x1b[4mhttp://localhost:3001\x1b[0m\r\n\r\n\
 \x1b[32m✓\x1b[0m Ready in 1284ms\r\n \x1b[33m⚠\x1b[0m \x1b[2mFast Refresh had to perform a full reload\x1b[0m\r\n \x1b[7m GET \x1b[0m / 200 in 41ms  日本語 é 🚀\r\n\r\n\
\x1b[38;2;111;208;208m┌──────────┬───────┐\r\n│ Route    │  Size │\r\n├──────────┼───────┤\r\n│ /        │ \x1b[1m82 kB\x1b[22m │\r\n│ /about   │ \x1b[9m14 kB\x1b[29m │\r\n└──────────┴───────┘\x1b[0m\r\n\
\x1b[41m   \x1b[42m   \x1b[43m   \x1b[44m   \x1b[45m   \x1b[46m   \x1b[47m   \x1b[100m   \x1b[0m ▁▂▃▄▅▆▇█\r\n\x1b[1;32mme@debian\x1b[0m:\x1b[1;34m~/work/tidepool\x1b[0m$ ";
    let size = Size { cols: 148, rows: 41 };
    s.page = ui::TERMINAL;
    s.terminal.open = [1, 4].map(|i| { let x = &s.apps[i]; Tab { id: i as u64, project: x.id.clone(), name: x.name.clone(), path: x.path.clone(), host: x.host.clone(), life: Life::Still, screen: still(said, size), ahead: Vec::new() } }).into();
}

macro_rules! fonts {
    ($($f:literal),* $(,)?) => { &[$(include_bytes!(concat!("../assets/fonts/", $f))),*] };
}

pub fn run() {
    // The one build.rs puts into the exe. A window without its icon is no reason not to open.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    // Rune ends the program itself when the window closes, so nothing after `run` would do.
    #[cfg(windows)]
    rune::fast_exit(uanops_core::host::finish_starts);
    #[cfg(target_os = "linux")]
    {
        if std::env::args().len() == 1 && uanops_core::desktop::here() && let Some(why) = uanops_core::desktop::trouble() {
            eprintln!("uanops: the window cannot open. {why}");
            uanops_core::desktop::tell("UanOps cannot open", &why);
            std::process::exit(1);
        }
        // The desktop finds the menu entry and its icon by this name: tools/linux/uanops.desktop.
        rune::set_app_id(uanops_core::SLUG);
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let _ = rune::set_app_icon(include_bytes!("../assets/logo/uanops-icon-256.png").as_slice());
    // The Dock draws an icon as it is, and those of a Mac fill 824 of 1024 points.
    #[cfg(target_os = "macos")]
    let _ = rune::set_app_icon(include_bytes!("../assets/logo/uanops-icon-mac-1024.png").as_slice());
    let app = rune::App::new(AppSpec::<State> {
        scenes: &[
            ("live", fixture),
            ("live-light", |s| { fixture(s); s.light = true; }),
            ("live-ready", |s| { fixture(s); finished(s); s.page = 0; s.all_jobs = true; }),
            ("live-projects", |s| { fixture(s); s.page = 1; }),
            ("live-detail", |s| { fixture(s); s.page = 10; }),
            ("live-patches", |s| { fixture(s); s.page = 2; }),
            ("live-help", |s| { fixture(s); (s.page, s.tab) = (10, 6); ui::help::show(s); }),
            ("live-help-light", |s| { fixture(s); s.light = true; ui::help::open(s, "keys"); }),
            ("live-help-commands", |s| { fixture(s); ui::help::open(s, "commands"); }),
            ("live-help-install", |s| { fixture(s); ui::help::open(s, "install"); }),
            ("live-tips", |s| { fixture(s); (s.page, s.explain) = (1, true); }),
            ("live-tips-light", |s| { fixture(s); (s.page, s.tab, s.explain, s.light) = (10, 6, true, true); }),
            ("live-projects-sorted", |s| { fixture(s); s.page = 1; s.sorts.insert("projects".into(), (5, true)); }),
            ("live-patches-sorted", |s| { fixture(s); s.page = 2; s.sorts.insert("patches".into(), (2, true)); }),
            ("live-packages-all", |s| { fixture(s); (s.page, s.tab) = (10, 3); (s.apps[1].on, s.apps[1].ours) = (false, false); s.sorts.insert("packages".into(), (3, true)); ui::patch::tick_every(s, "Tidepool"); }),
            ("live-patches-light", |s| { fixture(s); s.page = 2; s.light = true; s.package = None; }),
            ("live-patches-first", |s| { fixture(s); s.page = 2; s.scans.clear(); live::tally(s); scanning(s, 3); }),
            ("live-scanning", |s| { fixture(s); scanning(s, 12); }),
            ("live-scanning-light", |s| { fixture(s); scanning(s, 12); s.page = 2; s.light = true; }),
            ("live-scanning-projects", |s| { fixture(s); scanning(s, 12); s.page = 1; }),
            ("live-scanning-packages", |s| { fixture(s); scanning(s, 0); s.page = 10; s.tab = 3; }),
            ("live-packages-along", along),
            ("live-settings-copies", copies),
            ("live-first-copy", |s| { copies(s); s.apps.clear(); s.page = 0; s.copies.ask = None; }),
            ("live-packages", |s| { fixture(s); s.page = 10; s.tab = 3; }),
            ("live-packages-stuck", |s| { fixture(s); updating(s, 2); let id = s.apps[1].id.clone(); let l = &mut s.patching.past.get_mut(&id).unwrap()[0]; (l.stage, l.stuck) = (uanops_core::patch::Stage::Interrupted, Some("npm.pkg.example.com refused the login: REEF_TOKEN, which .npmrc asks for, is not set where UanOps runs. Set it in the file your shell reads when it starts and open UanOps again, or in this project's Settings under Environment variables.\nERR_PNPM_FETCH_401  GET https://npm.pkg.example.com/download/@reef/db/0.39.0: Unauthorized - 401".into())); }),
            ("live-packages-incomplete", |s| { fixture(s); (s.page, s.tab) = (10, 3); s.apps[1].scan_problem = Some("pnpm outdated: WARN  Issue while reading \"/home/me/Projects/tidepool/.npmrc\". Failed to replace env in config: ${GITHUB_TOKEN}; pnpm audit: ERR_PNPM_FETCH_401  GET https://npm.pkg.github.com/download/@tidepool/db/0.39.0: Unauthorized - 401".into()); }),
            ("live-safety-incomplete", |s| { fixture(s); (s.page, s.tab) = (10, 6); s.apps[1].scan_problem = Some("pnpm outdated: WARN  Issue while reading \"/home/me/Projects/tidepool/.npmrc\". Failed to replace env in config: ${GITHUB_TOKEN}; pnpm audit: ERR_PNPM_FETCH_401  GET https://npm.pkg.github.com/download/@tidepool/db/0.39.0: Unauthorized - 401".into()); }),
            ("live-packages-late", |s| {
                fixture(s); (s.page, s.tab) = (10, 3); (s.apps[1].on, s.apps[1].ours) = (false, false); s.problem = None;
                let id = s.apps[1].id.clone();
                let late = |n: &str, v: &str, h: u64, took: Option<&str>| uanops_core::patch::Skipped { package: n.into(), needs: n.into(), version: v.into(), until_ms: uanops_core::packages::now_ms() + h * 3_600_000 - 9, took: took.map(String::from) };
                if let Some(Ok(c)) = s.scans.get_mut(&id) { c.late = vec![late("lucide-react", "1.95.0", 35, None), late("@types/node", "26.6.12", 36, Some("26.6.11"))]; }
                live::tally(s);
            }),
            ("live-packages-held", |s| { fixture(s); (s.page, s.tab) = (10, 3); (s.apps[1].on, s.apps[1].ours) = (false, false); s.problem = None; }),
            ("live-safety", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); s.problem = None; }),
            ("live-safety-log", |s| { fixture(s); (s.page, s.tab) = (10, 6); recorded(s); }),
            ("live-safety-log-all", |s| { fixture(s); (s.page, s.tab) = (10, 6); recorded(s); s.open.everything = true; }),
            ("live-mended", |s| { fixture(s); updating(s, 2); mended(s); }),
            ("live-safety-waiting", |s| { fixture(s); updating(s, 2); mended(s); s.tab = 6; }),
            ("live-linting", |s| { fixture(s); linting(s, 13); }),
            ("live-linting-many", |s| { fixture(s); linting(s, 20); }),
            ("live-lint", |s| { fixture(s); no_lint(s); }),
            ("live-lint-light", |s| { fixture(s); no_lint(s); s.light = true; s.open.style = 1; }),
            ("live-linted", |s| { fixture(s); updating(s, 2); linted(s); }),
            ("live-linted-rule", |s| { fixture(s); updating(s, 2); linted(s); s.open.rule = Some("a11y/noSvgWithoutTitle".into()); }),
            ("live-lint-tab", |s| { fixture(s); lint_tab(s); }),
            ("live-lint-tab-light", |s| { fixture(s); lint_tab(s); s.light = true; s.open.rule = Some("a11y/useValidAnchor".into()); }),
            ("live-safety-open", |s| { fixture(s); (s.page, s.tab) = (10, 6); s.problem = s.problems.iter().find(|p| p.package == "knotparse").map(|p| p.key()); }),
            ("live-safety-early", |s| { fixture(s); (s.page, s.tab, s.sel) = (10, 6, 2); s.problem = s.problems.iter().find(|p| p.package == "reefmatch").map(|p| p.key()); }),
            ("live-safety-rule", |s| { fixture(s); (s.page, s.tab, s.light) = (10, 6, true); s.problem = Some("rule OA009".into()); }),
            ("live-safety-clean", |s| { fixture(s); (s.page, s.tab, s.sel) = (10, 6, 3); }),
            ("live-safety-new", |s| { fixture(s); s.scans.clear(); live::tally(s); (s.page, s.tab) = (10, 6); }),
            ("live-safety-scanning", |s| { fixture(s); (s.page, s.tab, s.scanning) = (10, 6, Some((0, 1))); s.scanning_now.insert(s.apps[1].id.clone()); }),
            ("live-safety-off", |s| { fixture(s); (s.page, s.tab) = (10, 6); s.settings.off.insert("cve-lite".into()); }),
            ("live-safety-no-tool", |s| { fixture(s); for c in s.scans.values_mut().flatten() { c.hygiene.clear(); c.tools.insert("cve-lite".into(), Fared::NotInstalled); } (s.page, s.tab) = (10, 6); }),
            ("live-patches-held", |s| { fixture(s); s.page = 2; s.package = Some("knotparse".into()); }),
            ("live-security-held", |s| { fixture(s); s.page = 3; s.problem = s.problems.iter().find(|p| p.package == "knotparse").map(|p| p.key()); }),
            ("live-update", |s| { fixture(s); updating(s, 0); }),
            ("live-updating", |s| { fixture(s); updating(s, 1); }),
            ("live-commit", |s| { fixture(s); finished(s); ui::commit::show(s); }),
            ("live-commit-own", |s| {
                fixture(s); finished(s); ui::commit::show(s);
                s.listed_message = TextEdit::new("Monthly security updates");
                s.listed.as_mut().unwrap().plain = true;
            }),
            ("live-updated-own", |s| { fixture(s); updating(s, 2); s.open.id = s.apps[1].id.clone(); s.open.wording = TextEdit::new("SITE-214 Fix the vulnerable packages"); }),
            ("live-commit-light", |s| { fixture(s); finished(s); ui::commit::show(s); s.light = true; }),
            ("live-commit-offer", |s| { fixture(s); finished(s); s.busy.insert(s.apps[6].id.clone(), "Pushing"); }),
            ("live-updated-many", |s| {
                fixture(s); updating(s, 2);
                let id = s.apps[1].id.clone();
                let all = s.patching.past.get_mut(&id).unwrap();
                let one = all[0].changes[1].clone();
                all[0].changes.extend((1..=30).map(|n| uanops_core::patch::Change { package: format!("@tide/part-{n}"), ..one.clone() }));
                all[0].notes = (1..=6).map(|n| format!("Left as it is in packages/part-{n}: it asks for another major version")).collect();
                let old = all[1].clone();
                all.extend(vec![old; 7]);
            }),
            ("live-update-held", |s| {
                fixture(s); updating(s, 0);
                let why = (1..=30).map(|n| format!("@tide/part-{n}: 2.{n}.0 is too new. Try again in {n} hours.")).collect::<Vec<_>>().join("\n");
                s.patching.failed.insert(s.apps[1].id.clone(), ("Not updated", format!("Safe Chain holds back new releases, and nothing else was selected.\n{why}")));
            }),
            ("live-scripts", |s| { fixture(s); updating(s, 0); asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", None), ("sailmaker", "0.35.1", "install: node install/check.js || node-gyp rebuild", None)]); }),
            ("live-scripts-light", |s| { fixture(s); updating(s, 0); s.light = true; s.open.everywhere = true; asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", None)]); }),
            ("live-scripts-answered", |s| { fixture(s); updating(s, 0); asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", Some(true))]); }),
            ("live-scripts-dash", |s| { fixture(s); asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", None)]); s.page = 0; }),
            ("live-scripts-main", |s| { fixture(s); s.page = crate::ui::PREFERENCES; s.settings.rules.build_rule = uanops_core::builds::Rule::Manager; }),
            ("live-scripts-decided", |s| { fixture(s); updating(s, 0); asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", None)]); s.settings.rules.build_rule = uanops_core::builds::Rule::Never; }),
            ("live-scripts-settings", |s| { fixture(s); fixture_checks(s, true); asks(s, &[("knotparse", "8.2.0", "postinstall: node scripts/build.js", Some(true)), ("sailmaker", "0.35.1", "install: node install/check.js || node-gyp rebuild", Some(false))]); (s.page, s.tab) = (10, ui::project::SETTINGS); }),
            ("live-update-no-gate", |s| {
                fixture(s); s.page = 10; s.tab = 3; (s.apps[1].on, s.apps[1].ours) = (false, false);
                s.apps[1].project = serde_json::from_value(serde_json::json!({ "id": s.apps[1].id, "name": s.apps[1].name, "path": "/x", "port": 3001, "category": "X", "gates": ["safe-chain"] })).ok();
                let id = s.apps[1].id.clone();
                if let Some(Ok(c)) = s.scans.get_mut(&id) { c.tools.insert("safe-chain".into(), Fared::NotInstalled); }
            }),
            ("live-updated", |s| { fixture(s); updating(s, 2); }),
            ("live-update-broken", |s| { fixture(s); updating(s, 3); s.light = true; }),
            ("live-update-several", |s| { fixture(s); updating(s, 3); s.page = 2; s.package = Some("react".into()); }),
            ("live-stale", |s| { fixture(s); s.page = 10; s.tab = 3; (s.apps[1].on, s.apps[1].ours) = (false, false); }),
            ("live-bare", |s| { fixture(s); s.page = 10; s.tab = 3; (s.apps[1].on, s.apps[1].ours) = (false, false);
                let id = s.apps[1].id.clone();
                if let Some(Ok(c)) = s.scans.get_mut(&id) { c.bare = true; }
                s.bare = Some((id, uanops_core::control::Action::Start));
                s.notice = Some(format!("Could not start {}: {}", s.apps[1].name, uanops_core::control::BARE)); }),
            ("live-reinstalled", |s| { fixture(s); s.page = 10; s.tab = 3; (s.apps[1].on, s.apps[1].ours) = (false, false);
                let check = |n: &str, ok: bool| uanops_core::patch::Check { name: n.into(), before: None, after: Some(ok), output: if ok { String::new() } else { "src/table.tsx:8:3\nType error: Property 'rows' is missing.".into() } };
                s.patching.reinstalled.insert(s.apps[1].id.clone(), uanops_core::patch::Reinstalled { at_ms: uanops_core::packages::now_ms() - 60_000, stale: old_installs(), checks: vec![check("Types", false), check("Build", true)], cut: false, notes: vec![] }); }),
            ("live-reinstall-failed", |s| { fixture(s); s.page = 10; s.tab = 3; (s.apps[1].on, s.apps[1].ours) = (false, false); s.patching.failed.insert(s.apps[1].id.clone(), ("Not reinstalled", "Cancelled".into())); }),
            ("live-patches-stale", |s| { fixture(s); s.page = 2; s.package = None; }),
            ("live-security", |s| { fixture(s); s.page = 3; s.problem = s.problems.first().map(|p| p.key()); }),
            ("live-security-fix", |s| {
                fixture(s);
                (s.apps[1].on, s.apps[1].ours, s.page) = (false, false, 3);
                let p = s.apps[1].project.clone().unwrap();
                for a in s.apps.iter_mut().filter(|a| a.project.is_none()) { a.project = Some(uanops_core::registry::Project { id: a.id.clone(), name: a.name.clone(), ..p.clone() }); }
                s.problem = s.problems.first().map(|p| p.key());
            }),
            ("live-security-light", |s| { fixture(s); s.page = 3; s.light = true; s.problem = s.problems.iter().find(|p| p.package == "reefmatch").map(|p| p.key()); }),
            ("live-release", |s| { fixture(s); s.release = live::Newer::Out(uanops_core::release::Release { version: "0.2.0".into(), url: "https://example.com".into() }); }),
            ("live-security-rule", |s| { fixture(s); s.page = 3; s.problem = Some("rule OA009".into()); }),
            ("live-security-no-tool", |s| { fixture(s); s.page = 3; for c in s.scans.values_mut().flatten() { c.hygiene.clear(); for t in ["cve-lite", "safe-chain"] { c.tools.insert(t.into(), Fared::NotInstalled); } } }),
            ("live-security-empty", |s| { fixture(s); s.page = 3; s.scans.clear(); live::tally(s); }),
            ("live-output", |s| { fixture(s); s.page = 10; s.tab = 1; }),
            ("live-git", |s| { fixture(s); s.page = 10; s.tab = 2; }),
            ("live-git-update", |s| { waiting_too(s, false); }),
            ("live-git-biome", |s| { waiting_too(s, true); }),
            ("live-git-leaks", |s| { fixture(s); (s.page, s.tab) = (10, 2); leaks(s); }),
            ("live-git-leaks-block", |s| { fixture(s); (s.page, s.tab) = (10, 2); leaks(s); s.settings.rules.block = true; }),
            ("live-git-leaks-light", |s| { fixture(s); (s.page, s.tab, s.light) = (10, 2, true); leaks(s); s.open.sure = Some("leaks-push".into()); }),
            ("live-settings-gitleaks", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); s.settings.gitleaks = true; }),
            ("live-git-light", |s| { fixture(s); s.page = 10; s.tab = 2; s.light = true; }),
            ("live-logs", |s| { fixture(s); s.page = ui::LOGS; s.logs.open = Some(s.events[2].at_ms); }),
            ("live-logs-light", |s| { fixture(s); s.page = ui::LOGS; s.light = true; s.logs.show = 1; s.logs.open = Some(s.events[5].at_ms); }),
            ("live-logs-project", |s| { fixture(s); s.page = ui::LOGS; s.logs.project = Some(s.apps[1].id.clone()); }),
            ("live-project-logs", |s| { fixture(s); s.page = ui::DETAIL; s.sel = 1; s.tab = ui::project::OUTPUT; s.open.log = Some(ui::project::Log::Server); }),
            ("live-project-activity", |s| { fixture(s); s.page = ui::DETAIL; s.sel = 1; s.tab = ui::project::OUTPUT; s.open.log = Some(ui::project::Log::Activity); }),
            ("live-project-changes", |s| { fixture(s); recorded(s); s.open.recorded = false; s.page = ui::DETAIL; s.sel = 1; s.tab = ui::project::OUTPUT; s.open.log = Some(ui::project::Log::Changes); }),
            ("live-project-update-log", |s| { fixture(s); s.page = ui::DETAIL; s.sel = 1; s.tab = ui::project::OUTPUT; s.open.log = Some(ui::project::Log::Update); s.log = (uanops_core::patch::log_id(&s.apps[1].id), "$ npm install --no-audit --no-fund\nadded 2 packages, and changed 3 packages in 8s\n\n$ npm run build\n> next build\n\n  Next.js 16.5.3 (Turbopack)\n  Compiled successfully in 6.1s\n".into()); }),
            ("live-logs-empty", |s| { fixture(s); s.page = ui::LOGS; s.events.clear(); }),
            ("live-deps", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.deps.package = Some("react".into()); }),
            ("live-deps-light", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.light = true; s.deps.show = 3; s.deps.package = Some("next".into()); }),
            ("live-deps-packages", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.deps.package = Some("eslint".into()); }),
            ("live-deps-vulnerability", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.deps.find.text = "ghsa-quayrouter-0000".into(); }),
            ("live-deps-unreported", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.deps.find.text = "CVE-2026-1".into(); }),
            ("live-deps-first", |s| { fixture(s); s.page = ui::DEPENDENCIES; s.scans.clear(); live::tally(s); scanning(s, 3); }),
            ("live-notices", |s| { fixture(s); s.page = ui::NOTICES; }),
            ("live-notices-light", |s| { fixture(s); s.page = ui::NOTICES; s.light = true; s.sorts.insert("notices".into(), (2, false)); }),
            ("live-notices-empty", |s| { fixture(s); s.page = ui::NOTICES; s.events.clear(); live::ring(s); }),
            ("live-alerts", |s| { fixture(s); s.page = ui::PREFERENCES; s.settings.webhook.url = "https://hooks.slack.com/services/x".into(); s.tested = Some(Err("The requested URL returned error: 404".into())); }),
            ("live-ready", |s| { fixture(s); let id = s.apps[5].id.clone(); fixture_ready(s, &id); }),
            ("live-tidy", |s| { fixture(s); fixture_tidy(s); }),
            ("live-tidy-light", |s| { fixture(s); fixture_tidy(s); s.light = true; s.tidy.whole.insert(uanops_core::tidy::Kind::Packages); s.open.sure = Some("tidy-go".into()); }),
            ("live-tidy-first", |s| { fixture(s); s.page = ui::TIDY; s.tidy.looking = Some((9, 35)); }),
            ("live-tidy-none", |s| { fixture(s); s.page = ui::TIDY; s.tidy.look = Some(uanops_core::tidy::Look { at_ms: uanops_core::packages::now_ms(), ..Default::default() }); }),
            ("live-preferences", |s| { fixture(s); s.page = ui::PREFERENCES; }),
            ("live-settings-off-for-all", |s| {
                fixture(s); s.page = ui::PREFERENCES; plugins(s);
                for p in s.apps.iter_mut().filter_map(|a| a.project.as_mut()) { p.gates.insert("safe-chain".into()); }
                s.open.sure = Some("none-safe-chain".into());
            }),
            ("live-preferences-light", |s| { fixture(s); s.page = ui::PREFERENCES; s.light = true; s.settings.off.insert("cve-lite".into()); s.settings.new_gates.insert("safe-chain".into());
                s.apps.iter_mut().take(5).filter_map(|a| a.project.as_mut()).for_each(|p| p.gates.clear()); s.notice = Some("Cursor did not open. Is its `cursor` command installed?".into()); }),
            ("live-security-off", |s| { fixture(s); s.page = 3; s.settings.off.insert("cve-lite".into()); for c in s.scans.values_mut().flatten() { c.hygiene.clear(); c.tools.insert("cve-lite".into(), Fared::Off); } }),
            ("live-terminal", |s| { fixture(s); terminals(s); }),
            ("live-terminal-light", |s| { fixture(s); terminals(s); s.light = true; }),
            ("live-terminal-failed", |s| { fixture(s); terminals(s); s.terminal.open[0].life = ui::terminal::Life::Failed("There is no folder ~/work/tidepool in Debian".into()); }),
            ("live-terminal-choose", |s| { fixture(s); s.page = ui::TERMINAL; }),
            ("live-terminal-choose-light", |s| { fixture(s); terminals(s); s.terminal.choosing = true; s.light = true; }),
            ("live-find", |s| { fixture(s); ui::finder::show(s); }),
            ("live-find-action", |s| { fixture(s); s.page = 2; s.light = true; ui::finder::show(s); s.finder.query = TextEdit::new("tide"); ui::finder::sync(s); }),
            ("live-find-nothing", |s| { fixture(s); ui::finder::show(s); s.finder.query = TextEdit::new("zebra"); ui::finder::sync(s); }),
            ("live-companions", |s| { fixture(s); s.page = 10; s.settings.companions = uanops_core::settings::Companion::ALL.iter().map(|x| x.id().to_string()).collect(); }),
            ("live-settings", |s| { fixture(s); s.page = 10; s.tab = 4; }),
            ("live-settings-options", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); s.plugins.base = Some(None); s.settings.gitleaks = true; }),
            ("live-settings-database", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); s.settings.gitleaks = true; s.settings.rules = uanops_core::tools::Rules { builds: Default::default(), build_rule: Default::default(), offline: true, osv: String::new(), age_hours: Some(72), free: ["@tidepool/charts".to_string()].into(), registries: ["npm.tidepool.example".to_string()].into(), encoded: true, strict: false, block: true };
                s.plugins.base = Some(Some(uanops_core::packages::now_ms() - 9 * 86_400_000)); }),
            ("live-dash-database", |s| { fixture(s); plugins(s); s.settings.rules.offline = true; s.plugins.base = Some(Some(uanops_core::packages::now_ms() - 9 * 86_400_000)); }),
            ("live-safety-database", |s| { fixture(s); (s.page, s.tab) = (10, 6); s.settings.rules.offline = true; for c in s.scans.values_mut().flatten() { c.base = Some(uanops_core::packages::now_ms() - 9 * 86_400_000); } }),
            ("live-settings-needs", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); lacking(s); }),
            ("live-settings-needs-light", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); lacking(s); s.light = true; }),
            ("live-dash-needs", |s| { fixture(s); s.page = 0; lacking(s); }),
            ("live-add-lacks", |s| { fixture(s); add_form(s); if let Some(f) = &mut s.add.found { f.lacks = vec!["pnpm is not installed there, and this project needs it. You can get it from https://pnpm.io/installation.".into(), "This project asks for Node.js >=24, and 22.21.1 is installed.".into()]; } }),
            ("live-settings-plugins", |s| { fixture(s); s.page = crate::ui::PREFERENCES; plugins(s); }),
            ("live-safety-limit", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); limits(s); s.problem = Some("rule OA011".into()); }),
            ("live-safety-old-copy", |s| { fixture(s); (s.page, s.tab, s.light) = (10, 6, true); (s.apps[1].on, s.apps[1].ours) = (false, false); limits(s); s.problem = Some("rule OA008".into()); }),
            ("live-safety-alarm", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); doubtful(s, false); }),
            ("live-safety-alarm-why", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); doubtful(s, false); s.alarm.0 = "OA008 knotmatch@^10".into(); }),
            ("live-safety-alarm-marked", |s| { fixture(s); (s.page, s.tab, s.light) = (10, 6, true); (s.apps[1].on, s.apps[1].ours) = (false, false); doubtful(s, true); }),
            ("live-safety-needed", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); tried(s); }),
            ("live-safety-needed-busy", |s| { fixture(s); (s.page, s.tab, s.light) = (10, 6, true); (s.apps[1].on, s.apps[1].ours) = (false, false); s.needed.insert(s.apps[1].id.clone(), ui::needed::Tried { at: Some((2, 5)), ..Default::default() }); }),
            ("live-safety-given-up", |s| { fixture(s); (s.page, s.tab) = (10, 6); (s.apps[1].on, s.apps[1].ours) = (false, false); limits(s); s.problem = Some("rule DM001".into()); }),
            ("live-projects-only", |s| { fixture(s); let all: Vec<usize> = (0..s.apps.len()).filter(|&i| s.apps[i].changed > 0).collect(); ui::show_only(s, "Uncommitted", &all); }),
            ("live-dash-plugins", |s| { fixture(s); plugins(s); }),
            ("live-settings-checks", |s| {
                fixture(s); fixture_checks(s, true); (s.page, s.tab) = (10, 4);
                if let Some(p) = &mut s.apps[1].project { p.checking.off.insert("Lint".into()); p.checking.allowed.insert("node scripts/icons.mjs".into()); }
            }),
            ("live-deploys", |s| { fixture(s); fixture_deploys(s); }),
            ("live-deploys-light", |s| { fixture(s); fixture_deploys(s); s.light = true; }),
            ("live-backup", |s| { fixture(s); backing_up(s); }),
            ("live-backup-light", |s| { fixture(s); backing_up(s); s.light = true; let f = s.backup.form.as_mut().unwrap(); (f.zip, f.free) = (true, true); f.problem = Some("there is no folder /mnt/d/Backups".into()); }),
            ("live-backup-around", |s| { fixture(s); backing_up(s); s.backup.form.as_mut().unwrap().look = Some(uanops_core::backup::Look { around: Some("/home/me/work/harbour".into()), ..Default::default() }); }),
            ("live-backup-again", |s| { fixture(s); backing_up(s); s.backup.form.as_mut().unwrap().stage = ui::backup::Stage::Looking; }),
            ("live-backup-working", |s| { fixture(s); backing_up(s); s.backup.form.as_mut().unwrap().stage = ui::backup::Stage::Working(Default::default()); }),
            ("live-backup-done", |s| { fixture(s); backing_up(s); s.backup.form.as_mut().unwrap().stage = ui::backup::Stage::Done { file: "/mnt/d/Backups/tidepool-2026-12-28-101500.tar.gz".into(), bytes: 31 << 20, freed: Some(Ok(1_340_000)) }; }),
            ("live-archive", |s| { fixture(s); archiving(s); }),
            ("live-archive-sure", |s| { fixture(s); archiving(s); s.light = true; s.open.sure = Some("archive-go".into()); }),
            ("live-archive-online", |s| { fixture(s); site(s, on_vercel()); }),
            ("live-archive-online-kept", |s| { fixture(s); site(s, on_vercel()); s.backup.form.as_mut().unwrap().online = Some(true); s.light = true; }),
            ("live-archive-unknown", |s| { fixture(s); site(s, uanops_core::online::Found::Unknown { why: "its folder is not linked to Vercel".into() }); }),
            ("live-dash-archived", |s| { fixture(s); archived(s); s.page = 0; }),
            ("live-archive-links", |s| { fixture(s); archiving(s); s.backup.form.as_mut().unwrap().look.as_mut().unwrap().outside = vec!["public/photos -> /mnt/d/Photos".into()]; }),
            ("live-archive-blocked", |s| { fixture(s); archiving(s); s.backup.form.as_mut().unwrap().look.as_mut().unwrap().blocks = vec!["It runs. Stop it first".into(), "The archive of Orchard is in this folder. Move it elsewhere first".into()]; }),
            ("live-archive-working", |s| { fixture(s); archiving(s); let f = s.backup.form.as_mut().unwrap(); (f.stage, f.step) = (ui::backup::Stage::Working(Default::default()), Some(uanops_core::archive::Step::Comparing)); }),
            ("live-archived", |s| { fixture(s); archived(s); }),
            ("live-archived-light", |s| { fixture(s); archived(s); s.light = true; s.backup.settling = Some(4); }),
            ("live-restore-file", |s| { fixture(s); restoring(s); let r = s.backup.restore.as_mut().unwrap(); (r.about, r.file, r.problem) = (None, TextEdit::default(), Some("Choose the backup first.".into())); }),
            ("live-restore", |s| { fixture(s); restoring(s); }),
            ("live-restore-light", |s| { fixture(s); restoring(s); s.light = true; s.backup.restore.as_mut().unwrap().busy = Some(("Restoring, and comparing every file", Default::default())); }),
            ("live-restore-trust", |s| { fixture(s); restoring(s); let r = s.backup.restore.as_mut().unwrap(); r.asks = Some(uanops_core::backup::Unlisted { host: Default::default(), folder: "/home/me/work/orchard".into(),
                about: r.about.clone().unwrap(), links: vec![], starts: vec!["core.hooksPath = .husky".into(), "the Git hook pre-commit".into()] }); }),
            ("live-restored", |s| { fixture(s); (s.page, s.tab) = (10, 0); s.apps[s.sel].on = false; s.backup.back = Some(ui::backup::Back { id: s.apps[s.sel].id.clone(), links: vec!["public/photos".into()], bare: true }); }),
            ("live-unlinked", |s| { fixture(s); unlinked(s); s.deploys.linking = None; }),
            ("live-linking", |s| { fixture(s); unlinked(s); }),
            ("live-deploys-none", |s| { fixture(s); fixture_deploys(s); s.log.0.clear(); s.deploys.now.clear(); let id = s.apps[s.sel].id.clone(); s.deploys.lists.insert(id, Err("Vercel is not signed in where this project lives. Run `vercel login` in its terminal".into())); }),
            ("live-crashed", |s| { fixture(s); s.page = 10; s.sel = 4; s.notice = Some("Could not start Fieldnotes: port 3004 is already in use by something UanOps did not start".into()); }),
            ("live-checking", |s| { s.source = Source::Live; s.apps.iter_mut().for_each(|a| (a.checking, a.on, a.changed) = (true, false, 0)); }),
            ("live-add", |s| { fixture(s); add_form(s); }),
            ("live-add-trust", |s| { fixture(s); add_form(s); s.add.found.as_mut().unwrap().starts = vec!["filter.sync.clean = node tools/sync.js".into(), "core.sshcommand = ./tools/ssh.sh".into()]; }),
            ("live-add-waiting", |s| { fixture(s); add_form(s); s.add = Default::default(); s.distros = vec!["Debian".into()]; s.add.waiting = Some(("Debian".into(), vec![
                uanops_core::registry::Waiting { id: "orchard".into(), name: "Orchard".into(), path: "/home/me/work/orchard".into(), starts: vec!["filter.sync.clean = node tools/sync.js".into(), "core.sshcommand = ./tools/ssh.sh".into()], problem: None },
                uanops_core::registry::Waiting { id: "fieldnotes".into(), name: "Fieldnotes".into(), path: "/home/me/work/fieldnotes".into(), starts: vec![], problem: Some("there is no folder /home/me/work/fieldnotes".into()) },
            ])); s.add.ticks.insert("orchard".into()); }),
            ("live-add-packages", |s| { fixture(s); add_form(s); s.add.found.as_mut().unwrap().packages = true; }),
            ("live-add-many-packages", |s| { fixture(s); s.page = ui::ADD; fixture_found(s, 5); let mut m = s.add.many.take().unwrap(); m.found[1..].iter_mut().for_each(|f| f.packages = true); s.add.list(m, "Projects"); }),
            ("live-first-packages", |s| { first_run(s, true); fixture_found(s, 40); let mut m = s.add.many.take().unwrap(); m.found.iter_mut().for_each(|f| f.packages = true); s.add.list(m, "Projects"); s.light = true; }),
            ("live-add-light", |s| { fixture(s); add_form(s); s.light = true; }),
            ("live-add-folder", |s| { fixture(s); add_form(s); s.add.found = None; s.add.problem = Some("There is no folder ~/work/orchard in Debian.".into()); s.add.path = TextEdit::new("~/work/orchard"); }),
            ("live-empty", |s| { s.source = Source::Live; s.apps.clear(); }),
            ("live-mac", |s| { fixture(s); s.mac = true; }),
            ("live-mac-terminal", |s| { fixture(s); terminals(s); s.mac = true; }),
            ("live-silent", |s| { fixture(s); s.silent = vec!["Ubuntu-24.04".into()]; }),
            ("live-first-run", |s| { first_run(s, true); }),
            ("live-first-run-light", |s| { first_run(s, true); s.light = true; s.distros = vec!["Ubuntu-24.04".into(), "Debian".into()]; }),
            ("live-first-bare", |s| { first_run(s, false); }),
            ("live-first-found", |s| { first_run(s, true); fixture_found(s, 9); }),
            ("live-first-many", |s| { first_run(s, true); fixture_found(s, 40); s.light = true; }),
            ("live-add-many", |s| { fixture(s); s.page = ui::ADD; fixture_found(s, 5); s.add.many.as_mut().unwrap().here = 12; }),
            ("live-failed", |s| s.source = Source::Failed("registry.json: expected a value at line 1".into())),
            ("dashboard", |_| {}),
            ("dashboard-light", |s| s.light = true),
            ("projects", |s| s.page = 1),
            ("projects-light", |s| { s.page = 1; s.light = true; }),
            ("patches", |s| s.page = 2),
            ("patches-light", |s| { s.page = 2; s.light = true; }),
            ("security", |s| s.page = 3),
            ("security-light", |s| { s.page = 3; s.light = true; }),
            ("detail", |s| s.page = 10),
            ("detail-stopped", |s| { s.page = 10; s.sel = 3; }),
            ("detail-light", |s| { s.page = 10; s.light = true; }),
            ("detail-logs", |s| { s.page = 10; s.tab = 1; }),
            ("detail-git", |s| { s.page = 10; s.tab = 2; }),
            ("detail-packages", |s| { s.page = 10; s.tab = 3; }),
            ("detail-history", |s| { s.page = 10; s.tab = 4; }),
            ("detail-settings", |s| { s.page = 10; s.tab = 5; }),
        ],
        fonts: fonts!["Inter-Regular.ttf", "Inter-Medium.ttf", "Inter-SemiBold.ttf", "JetBrainsMonoNL-Regular.ttf", "JetBrainsMonoNL-Bold.ttf"],
        families: ("Inter", "ui-monospace"),
        setup: Some(live::setup),
        poll: Some(|s, t, tx| {
            let changed = live::poll(s, t, tx);
            ui::finder::sync(s);
            ui::trail::sync(s);
            let changed = ui::copy::sync(s, tx) || changed;
            ui::terminal::sync(s, tx) || changed
        }),
        on_key: Some(ui::finder::on_key),
        min_size: Some(crate::place::SMALLEST),
        ..AppSpec::new("UanOps", crate::place::SIZE, start, view)
    }).on_ime(ui::terminal::on_ime);
    // A picture or a look at the sample data has nothing to do with where the person's window is.
    if std::env::args().len() > 1 {
        return app.run();
    }
    rune::run_windows(move |displays| {
        let app = app.on_placement(|_, p, _| { crate::place::keep(&p); false });
        let spec = rune::WindowSpec::from_app("main", app);
        [match crate::place::start(displays) { Some(p) => spec.window_placement(p), None => spec }]
    });
}
