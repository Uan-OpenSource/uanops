//! One project: overview, logs, git, packages, history and settings tabs.

use super::*;

const TABS: [&str; 6] = ["Overview", "Logs", "Git", "Packages", "History", "Settings"];

pub fn view(s: &State, p: &Pal) -> El {
    let x = &s.apps[s.sel];
    let mut actions = row().gap(8.0).child(secondary("d-editor", "Editor", p)).child(secondary("d-term", "Terminal", p))
        .child(secondary("d-files", "Files", p)).child(el().w(8.0));
    actions = if x.on {
        actions.child(secondary("d-stop", "Stop", p)).child(secondary("d-restart", "Restart", p)).child(primary("d-open", "Open in browser"))
    } else {
        actions.child(primary("d-start", "Start"))
    };
    let status = if x.on { format!("Running on port {} for {}", x.port, x.up) } else { format!("Stopped, uses port {}", x.port) };
    let head = row().items_center().gap(16.0)
        .child(col().grow(1.0).gap(4.0)
            .child(row().items_center().gap(12.0).child(t(x.name.clone(), inter(21.0, 600.0), p.text)).child(dot(x.on, p))
                .child(body(status, if x.on { p.good } else { p.muted })))
            .child(t(format!("~/Projects/{}", slug(&x.name)), inter(13.0, 400.0), p.muted)))
        .child(actions);

    let mut tabs = row().gap(22.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line);
    for (i, name) in TABS.iter().enumerate() {
        let on = s.tab == i;
        let mut tab = row().key(format!("tab-{i}")).h(36.0).items_center().gap(6.0)
            .border_sides([0.0, 0.0, if on { 2.0 } else { 0.0 }, 0.0], if s.light { p.text } else { lime() })
            .focusable(true).role("tab").label(*name).on_press(move |s: &mut State| s.tab = i)
            .child(t(*name, inter(13.5, if on { 600.0 } else { 500.0 }), if on { p.text } else { p.muted }));
        if i == 3 && x.updates > 0 {
            tab = tab.child(t(x.updates.to_string(), SMALL, p.muted));
        }
        tabs = tabs.child(tab);
    }
    let content = match s.tab {
        1 => logs(x, p),
        2 => git(x, p),
        3 => packages(x, p),
        4 => history(p),
        5 => settings(x, &s.cats[x.cat], p),
        _ => overview(x, &s.cats[x.cat], p),
    };
    col().px(20.0).py(18.0).gap(12.0)
        .child(row().key("back").focusable(true).role("button").label("Back to projects").on_press(|s: &mut State| s.page = 1)
            .child(t("All projects", inter(13.0, 500.0), p.muted)))
        .child(head).child(tabs).child(content.grow(1.0).min_h(0.0))
}

fn slug(name: &str) -> String {
    name.to_lowercase().replace(['(', ')'], "").replace(' ', "-")
}

const OUTPUT: [(&str, &str); 12] = [
    ("1:36:02 PM", "next dev --port 3001"), ("1:36:04 PM", "Ready in 1.9 s"), ("1:36:09 PM", "Compiled / in 640 ms"),
    ("1:36:09 PM", "GET / 200 in 712 ms"), ("1:36:10 PM", "GET /api/items 200 in 48 ms"), ("1:37:44 PM", "Compiled /reports in 390 ms"),
    ("1:37:45 PM", "GET /reports 200 in 431 ms"), ("1:38:12 PM", "Warning: image /hero.png has no sizes set"),
    ("1:41:20 PM", "GET /api/reports/export 500 in 95 ms"), ("1:41:20 PM", "TypeError: rows is not iterable at export.ts:41"),
    ("1:42:03 PM", "Compiled /api/reports/export in 120 ms"), ("1:42:05 PM", "GET /api/reports/export 200 in 88 ms"),
];

fn output(from: usize, p: &Pal) -> El {
    col().px(14.0).pb(12.0).gap(7.0).children(OUTPUT[from..].iter().map(|(at, l)| {
        let color = if l.contains(" 500 ") || l.contains("Error") { p.bad } else if l.contains("Warning") { p.warn } else { p.text };
        row().gap(14.0).child(t(*at, inter(12.5, 400.0), p.muted).w(74.0)).child(t(*l, inter(12.5, 400.0), color))
    }))
}

fn overview(x: &App, cat: &str, p: &Pal) -> El {
    let mut todo = panel("Needs attention", "", p);
    let mut any = false;
    let mut job = |out: El, state: &str, color: Color, what: String, act: &str| {
        any = true;
        out.child(line(p).child(row().w(100.0).child(chip(state.into(), color))).child(body(what, p.text).grow(1.0).shrink().truncate())
            .child(link(format!("ov-{state}"), act, p)))
    };
    if x.critical > 0 {
        todo = job(todo, "Critical", p.bad, format!("{} critical vulnerabilities in next, fixed in 16.5.2", x.critical), "Review");
    }
    if x.high > 0 {
        todo = job(todo, "To fix", p.warn, format!("{} high or moderate vulnerabilities", x.high), "Review");
    }
    if x.changed > 0 {
        todo = job(todo, "Uncommitted", p.warn, format!("4 changed files on {} not committed", x.branch), "Commit");
    }
    if x.updates > x.fix() {
        todo = job(todo, "Routine", p.muted, format!("{} other updates", x.updates - x.fix()), "Review");
    }
    if !any {
        todo = todo.child(line(p).child(body("Nothing to do. Packages are current and everything is committed.", p.muted)));
    }
    let out = if x.on { panel("Latest output", "Live", p).child(output(4, p)) }
        else { panel("Latest output", "", p).child(line(p).child(body("Not running. Start it to see output here.", p.muted))) };
    let commits = panel("Recent commits", &x.branch, p)
        .child(line(p).child(body("Fix report export when a filter is empty", p.text).grow(1.0)).child(body("2 hours ago", p.muted)))
        .child(line(p).child(body("Patch and minor updates", p.text).grow(1.0)).child(body("7 Dec", p.muted)))
        .child(line(p).child(body("Add monthly report view", p.text).grow(1.0)).child(body("4 Dec", p.muted)));

    let none = |on: bool, v: String| if on { v } else { "None".into() };
    let about = panel("About", "", p).child(col().px(14.0).pb(8.0).child(facts(p, vec![
        ("Category", cat.into(), p.text), ("Version", "2.4.0".into(), p.text), ("Node", "24.22.1".into(), p.text),
        ("Package manager", "pnpm".into(), p.text), ("Memory", none(x.on, format!("{} MB", x.mem)), p.text),
        ("Process", none(x.on, "48213".into()), p.text), ("Start with UanOps", "Off".into(), p.text),
    ])));
    let mut scripts = panel("Scripts", "", p);
    for name in ["dev", "build", "test", "lint"] {
        scripts = scripts.child(line(p).child(body(name, p.text).grow(1.0)).child(link(format!("run-{name}"), "Run", p)));
    }
    let upkeep = panel("Upkeep", "", p)
        .child(line(p).child(body("Build cache, 212 MB", p.text).grow(1.0)).child(link("up-cache".into(), "Clear", p)))
        .child(line(p).child(body("Dev server lock file", p.text).grow(1.0)).child(link("up-lock".into(), "Delete", p)));
    row().gap(12.0).child(col().grow(1.0).shrink().gap(12.0).child(todo).child(out).child(commits))
        .child(col().w(340.0).gap(12.0).child(about).child(scripts).child(upkeep))
}

fn logs(x: &App, p: &Pal) -> El {
    let tools = row().gap(8.0).child(row().w(300.0).h(32.0).px(12.0).items_center().radius(6.0).fill(p.surface).border(1.0, p.line)
        .child(body("Filter output", p.muted))).child(el().grow(1.0))
        .child(secondary("l-errors", "Errors only", p)).child(secondary("l-save", "Save to file", p));
    let out = if x.on { panel("Output", "Following the end", p).child(output(0, p)) }
        else { panel("Output", "Last run", p).child(line(p).child(body("Stopped by you yesterday.", p.muted))) };
    col().gap(12.0).child(tools).child(out.grow(1.0))
}

fn git(x: &App, p: &Pal) -> El {
    let mut files = panel("Changes", if x.changed > 0 { "4 files" } else { "" }, p);
    if x.changed > 0 {
        for (state, file) in [("Changed", "src/reports/export.ts"), ("Changed", "src/reports/table.tsx"), ("Changed", "package.json"), ("New", "src/reports/filters.ts")] {
            files = files.child(line(p).child(body(state, p.muted).w(70.0)).child(body(file, p.text)));
        }
        files = files.child(line(p).h(52.0).child(row().grow(1.0).h(32.0).px(12.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line)
            .child(body("Describe this change", p.muted))).child(primary("g-commit", "Commit 4 files")));
    } else {
        files = files.child(line(p).child(body("Everything is committed.", p.muted)));
    }
    let mut commits = panel("Commits", &x.branch, p);
    for (what, who, when) in [("Fix report export when a filter is empty", "2 files", "2 hours ago"), ("Patch and minor updates", "2 files", "7 Dec"),
        ("Add monthly report view", "9 files", "4 Dec"), ("Tidy table spacing", "3 files", "2 Dec"), ("Cache report totals", "4 files", "28 Nov")] {
        commits = commits.child(line(p).child(body(what, p.text).grow(1.0)).child(body(who, p.muted).w(60.0)).child(right(90.0, body(when, p.muted))));
    }
    let mut branches = panel("Branches", "", p);
    for (b, note) in [(x.branch.as_str(), "Current"), ("reports-v2", "3 ahead"), ("fix/session-timeout", "Merged")] {
        branches = branches.child(line(p).child(body(b, p.text).grow(1.0)).child(body(note, p.muted)));
    }
    let remote = panel("Remote", "origin", p).child(line(p).child(body("1 commit to push", p.text).grow(1.0)).child(link("g-push".into(), "Push", p)))
        .child(line(p).child(body("Nothing to pull", p.muted).grow(1.0)).child(link("g-pull".into(), "Pull", p)));
    let stash = panel("Stash", "", p).child(line(p).child(body("Nothing stashed", p.muted)));
    row().gap(12.0).child(col().grow(1.0).shrink().gap(12.0).child(files).child(commits))
        .child(col().w(340.0).gap(12.0).child(remote).child(branches).child(stash))
}

fn packages(x: &App, p: &Pal) -> El {
    const W: [f32; 5] = [210.0, 110.0, 110.0, 90.0, 140.0];
    let mut table = panel("Packages", &format!("{} updates of 64 installed", x.updates), p)
        .child(line(p).h(28.0).children(["Package", "Installed", "Latest", "Size", "Security"].iter().zip(W).map(|(n, w)| t(*n, SMALL, p.muted).w(w))));
    let mut rows = vec![];
    if x.critical > 0 {
        rows.push(("next", "16.4.2", "16.5.2", "Minor", format!("{} critical", x.critical), p.bad));
    }
    if x.high > 0 {
        rows.push(("semver", "7.8.5", "7.8.6", "Patch", format!("{} to fix", x.high), p.warn));
    }
    for (n, a, b, z) in [("react", "19.2.4", "19.3.1", "Minor"), ("react-dom", "19.2.4", "19.3.1", "Minor"), ("typescript", "5.9.3", "6.0.1", "Major"),
        ("tailwindcss", "4.2.0", "4.3.5", "Minor"), ("zod", "4.6.5", "4.6.7", "Patch"), ("lucide-react", "1.48.0", "1.56.0", "Minor")] {
        rows.push((n, a, b, z, "Clear".into(), p.muted));
    }
    for (n, a, b, z, risk, color) in rows.into_iter().take(x.updates as usize) {
        table = table.child(line(p).child(t(n, STRONG, p.text).w(W[0])).child(body(a, p.muted).w(W[1])).child(body(b, p.text).w(W[2]))
            .child(body(z, if z == "Major" { p.warn } else { p.muted }).w(W[3])).child(body(risk, color).w(W[4]))
            .child(el().grow(1.0)).child(link(format!("hold-{n}"), "Hold", p)));
    }
    let holds = panel("On hold", "", p).child(line(p).child(body("eslint", p.text).grow(1.0)).child(body("Until 9.40", p.muted)));
    let pins = panel("Overrides", "", p).child(line(p).child(body("6 pinned, 5 stale", p.text).grow(1.0)).child(link("pins".into(), "Clean up", p)));
    let chain = panel("Supply chain", "", p).child(line(p).child(body("Install scripts", p.muted).grow(1.0)).child(body("2 packages", p.text)))
        .child(line(p).child(body("Unsigned", p.muted).grow(1.0)).child(body("None", p.text)))
        .child(line(p).child(body("Lookalike names", p.muted).grow(1.0)).child(body("None", p.text)));
    row().gap(12.0).child(col().grow(1.0).shrink().child(table)).child(col().w(300.0).gap(12.0)
        .child(row().gap(8.0).child(primary("p-update", "Update packages")).child(secondary("p-scan", "Scan", p))).child(holds).child(pins).child(chain))
}

fn history(p: &Pal) -> El {
    let mut out = panel("History", "Starts, patches, deploys and scans", p);
    for (when, kind, what, result, color) in [
        ("Today, 1:48 PM", "Scan", "Two new vulnerabilities found", "Finished", p.text), ("Today, 11:38 AM", "Server", "Restarted after a crash", "Exit code 1", p.bad),
        ("Yesterday", "Deploy", "Preview from main", "Ready in 58 s", p.text), ("7 Dec", "Patch", "11 packages updated", "Checked on disk", p.text),
        ("4 Dec", "Deploy", "Production from main", "Ready in 1 min 12 s", p.text), ("30 Nov", "Patch", "tailwindcss 4.2.0", "Rolled back, build failed", p.warn)] {
        out = out.child(line(p).child(body(when, p.muted).w(130.0)).child(body(kind, p.muted).w(70.0)).child(body(what, p.text).grow(1.0)).child(body(result, color)));
    }
    col().child(out)
}

fn settings(x: &App, cat: &str, p: &Pal) -> El {
    let group = |title: &str, rows: Vec<(&str, &str, String)>| {
        let mut g = panel(title, "", p);
        for (name, help, value) in rows {
            g = g.child(line(p).h(50.0).child(col().grow(1.0).gap(2.0).child(t(name, inter(13.5, 500.0), p.text)).child(t(help, SMALL, p.muted)))
                .child(row().w(190.0).h(30.0).px(11.0).items_center().radius(6.0).fill(p.page).border(1.0, p.line).child(body(value, p.text))));
        }
        g
    };
    let left = col().w(0.0).grow(1.0).gap(12.0)
        .child(group("Running", vec![("Port", "Where the dev server listens", x.port.to_string()), ("Start command", "Run when you press Start", "pnpm dev".into()),
            ("Start with UanOps", "Start this project when UanOps opens", "Off".into()), ("Restart after a crash", "Try again up to three times", "On".into())]))
        .child(group("Git", vec![("Main branch", "Used for push and deploy", "main".into()), ("Pull before starting", "Get the latest changes first", "Off".into())]));
    let side = col().w(0.0).grow(1.0).gap(12.0)
        .child(group("Project", vec![("Name", "Shown everywhere in UanOps", x.name.clone()), ("Category", "Its column on the dashboard", cat.into())]))
        .child(group("Deploy", vec![("Vercel project", "Linked from the project folder", slug(&x.name)), ("Default target", "Used when you press Deploy", "Preview".into())]))
        .child(group("Logs", vec![("Keep output for", "Older output is deleted", "7 days".into())]));
    row().gap(12.0).child(left).child(side)
}
