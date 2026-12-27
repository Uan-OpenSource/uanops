//! The part of the activity worth telling a person who was not looking, what of it was read, and the webhook it can go to.
use crate::events::{Area, Event, How, note};
use crate::packages::{HOUR, Severity, now_ms};
use crate::settings::Webhook;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

/// When it happened and to which project: two servers can end in the same millisecond.
pub type Id = (u64, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Server,
    Update,
    Vulnerability,
    /// Updates UanOps made by itself wait to be tried.
    Ready,
    /// The webhook did not take an alert.
    Alert,
}

const NOT_SENT: &str = "Could not send an alert";

/// None for what is only in the activity: what went well, what was cancelled, and what failed right under a person's hand.
pub fn kind(e: &Event) -> Option<Kind> {
    if e.area == Area::Packages && e.text.starts_with(crate::patch::READY) {
        return Some(Kind::Ready);
    }
    if e.how == How::Done || e.detail == "Cancelled" {
        return None;
    }
    match e.area {
        Area::Servers => Some(Kind::Server),
        Area::Packages => Some(Kind::Update),
        Area::Security if e.severity >= Some(Severity::High) => Some(Kind::Vulnerability),
        Area::Projects if e.text.starts_with(NOT_SENT) => Some(Kind::Alert),
        _ => None,
    }
}
pub fn id(e: &Event) -> Id {
    (e.at_ms, e.project.clone().unwrap_or_default())
}

/// What was read, dismissed and sent. Marks are only ever added, so the window and a command cannot undo each other's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
    /// What happened before UanOps had notifications is not news.
    begun: bool,
    read_to: u64,
    read: BTreeSet<Id>,
    gone_to: u64,
    gone: BTreeSet<Id>,
    sent_to: u64,
}

#[derive(Clone, Debug)]
pub enum Mark {
    Read(Id),
    /// Everything up to this moment.
    ReadTo(u64),
    Gone(Id),
    GoneTo(u64),
}

impl Notices {
    pub fn apply(&mut self, m: &Mark) {
        match m {
            Mark::Read(i) => { self.read.insert(i.clone()); }
            Mark::ReadTo(t) => self.read_to = self.read_to.max(*t),
            Mark::Gone(i) => { self.gone.insert(i.clone()); }
            Mark::GoneTo(t) => self.gone_to = self.gone_to.max(*t),
        }
        let (read, gone) = (self.read_to, self.gone_to);
        self.read.retain(|i| i.0 > read);
        self.gone.retain(|i| i.0 > gone);
    }
    /// Takes over what was marked elsewhere.
    pub fn join(&mut self, other: Notices) {
        self.begun |= other.begun;
        self.sent_to = self.sent_to.max(other.sent_to);
        self.read.extend(other.read);
        self.gone.extend(other.gone);
        self.apply(&Mark::ReadTo(other.read_to));
        self.apply(&Mark::GoneTo(other.gone_to));
    }
    pub fn is_new(&self, e: &Event) -> bool {
        self.begun && e.at_ms > self.read_to && !self.read.contains(&id(e))
    }
    /// Those to show, in the order of `events`.
    pub fn list<'a>(&self, events: &'a [Event]) -> Vec<(&'a Event, Kind)> {
        events.iter().filter(|e| e.at_ms > self.gone_to).filter_map(|e| Some((e, kind(e)?))).filter(|(e, _)| !self.gone.contains(&id(e))).collect()
    }
}

/// Starts counting from now, the first time.
pub fn begin(store: &dyn Store) -> Result<(), String> {
    if store.load_notices()?.begun {
        return Ok(());
    }
    store.change_notices(&mut |n| {
        if !n.begun {
            let now = now_ms();
            (n.begun, n.read_to, n.sent_to) = (true, now, now);
        }
    })
}
pub fn mark(store: &dyn Store, m: &Mark) -> Result<(), String> {
    begin(store)?;
    store.change_notices(&mut |n| n.apply(m))
}

/// What has to go to the webhook now, oldest first. Each is handed out once, however many windows ask.
pub fn due(store: &dyn Store, hook: &Webhook, events: &[Event]) -> Result<Vec<Event>, String> {
    let newest = events.iter().map(|e| e.at_ms).max().unwrap_or(0);
    if newest <= store.load_notices()?.sent_to {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    store.change_notices(&mut |n| {
        // Something from days ago that no window was open for would only confuse.
        let from = n.sent_to.max(now_ms().saturating_sub(24 * HOUR));
        out = events.iter().filter(|e| n.begun && e.at_ms > from && hook.wants(e)).cloned().collect();
        n.sent_to = n.sent_to.max(newest);
    })?;
    if hook.url.is_empty() {
        out.clear();
    }
    out.reverse();
    Ok(out)
}

/// Sends one, trying again once, and writes it down when that fails. `project` is its name.
pub fn send(store: &dyn Store, hook: &Webhook, e: &Event, project: &str) {
    let body = message(&hook.url, e, project).to_string();
    let sent = post(&hook.url, &body).or_else(|_| {
        std::thread::sleep(Duration::from_secs(5));
        post(&hook.url, &body)
    });
    if let Err(why) = sent {
        note(store, Area::Projects, e.project.as_deref(), How::Failed, &format!("{NOT_SENT} to {}", hook.host()), &format!("{why}\nIt was: {}", e.text));
    }
}
/// Sends what the webhook has not had yet, for when no window is there to do it.
pub fn send_due(store: &dyn Store, hook: &Webhook) -> Result<(), String> {
    let projects = store.load_registry()?.projects;
    for e in due(store, hook, &store.events())? {
        let id = e.project.as_deref().unwrap_or("");
        send(store, hook, &e, projects.iter().find(|p| p.id == id).map_or(id, |p| &p.name));
    }
    Ok(())
}
const SUMMARY: &str = "Weekly summary";
pub fn send_summary(store: &dyn Store, hook: &Webhook, text: &str) {
    note(store, Area::Projects, None, How::Done, SUMMARY, text);
    send(store, hook, &Event { at_ms: now_ms(), area: Area::Projects, project: None, how: How::Done, text: SUMMARY.into(), detail: text.into(), severity: None }, "");
}
pub fn test(hook: &Webhook) -> Result<(), String> {
    let e = Event { at_ms: now_ms(), area: Area::Projects, project: None, how: How::Done, text: "Test alert from UanOps".into(), detail: String::new(), severity: None };
    post(&hook.url, &message(&hook.url, &e, "").to_string())
}

/// Slack and Discord each want their own form; anything else gets the fields the first HexOps sent.
fn message(url: &str, e: &Event, project: &str) -> Value {
    let title = if project.is_empty() { e.text.clone() } else { format!("{project}: {}", e.text) };
    // A failure's own words can hold paths and the like, which are nobody else's business.
    let more = if e.area == Area::Security || e.text == SUMMARY { e.detail.lines().take(8).collect::<Vec<_>>().join("\n") } else { String::new() };
    let text = if more.is_empty() { title.clone() } else { format!("{title}\n{more}") };
    match Webhook::host_of(url).unwrap_or("") {
        "hooks.slack.com" => json!({ "text": text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }),
        "discord.com" | "discordapp.com" => json!({ "content": text.chars().take(1900).collect::<String>(), "allowed_mentions": { "parse": [] } }),
        _ => json!({
            "severity": match e.severity { Some(s) => s.word(), None if e.how == How::Done => "info", None => "error" },
            "category": match e.area { Area::Security => "security", Area::Servers => "application", _ => "system" },
            "title": title, "message": more, "projectId": e.project, "timestamp": iso(e.at_ms),
        }),
    }
}

/// The address is as good as a password, so curl reads it from here instead of its command line, which others can see.
fn post(url: &str, body: &str) -> Result<(), String> {
    let quoted = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let config = format!("url = \"{}\"\ndata-raw = \"{}\"\n", quoted(url), quoted(body));
    let mut cmd = Command::new("curl");
    cmd.args(["-q", "-sS", "--fail", "--globoff", "--proto", "=http,https", "--max-time", "15", "-A", crate::SLUG, "-H", "Content-Type: application/json", "-K", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not run curl: {e}"))?;
    let wrote = child.stdin.take().unwrap().write_all(config.as_bytes());
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return wrote.map_err(|e| e.to_string());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    let why = why.lines().next().unwrap_or("no answer").trim();
    Err(why.split_once(") ").map_or(why, |x| x.1).to_string())
}

pub(crate) fn iso(ms: u64) -> String {
    let (days, s) = (ms / 86_400_000, ms / 1000 % 86_400);
    // Days since 0000-03-01, in eras of 400 years.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", s / 3600, s / 60 % 60, s % 60, ms % 1000)
}

/// The other way around, for a time in UTC. Parts of a second do not count.
pub(crate) fn ms(iso: &str) -> Option<u64> {
    let n = |from: usize, to: usize| iso.get(from..to)?.parse::<u64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, mp) = if m <= 2 { (y.checked_sub(1)?, m + 9) } else { (y, m - 3) };
    let (era, yoe) = (y / 400, y % 400);
    let days = (era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d).checked_sub(1 + 719_468)?;
    Some((days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_times_it_writes() {
        for t in [0, 951_782_400_000, 1_709_210_096_000, 1_798_000_000_000] {
            assert_eq!(ms(&iso(t)), Some(t));
        }
        assert_eq!((ms("2026-12-23T08:00:00.123Z"), ms("yesterday")), (Some(1_798_012_800_000), None));
    }
    use crate::store::{JsonStore, TempDir};
    use std::io::Read;

    fn event(at_ms: u64, area: Area, how: How, text: &str) -> Event {
        Event { at_ms, area, project: Some("tide".into()), how, text: text.into(), detail: String::new(), severity: None }
    }
    fn hook(url: &str) -> Webhook {
        Webhook { url: url.into(), ..Webhook::default() }
    }

    #[test]
    fn only_what_a_person_may_have_missed_is_told() {
        let k = |area, how| kind(&event(1, area, how, "x"));
        assert_eq!(k(Area::Servers, How::Failed), Some(Kind::Server));
        assert_eq!(k(Area::Packages, How::Warn), Some(Kind::Update));
        assert_eq!((k(Area::Packages, How::Done), k(Area::Git, How::Failed), k(Area::Security, How::Warn)), (None, None, None));
        let of = |s| kind(&Event { severity: Some(s), ..event(1, Area::Security, How::Warn, "1 new vulnerability published") });
        assert_eq!((of(Severity::Moderate), of(Severity::High)), (None, Some(Kind::Vulnerability)));
        assert_eq!(kind(&Event { detail: "Cancelled".into(), ..event(1, Area::Packages, How::Warn, "x") }), None);
    }

    #[test]
    fn marks_add_up_wherever_they_were_made() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        begin(&d).unwrap();
        let t = now_ms() + 10;
        let all: Vec<Event> = [t + 2, t + 1, t, 5].map(|at| event(at, Area::Servers, How::Failed, "Ended by itself")).into();
        let news = |n: &Notices| n.list(&all).iter().filter(|(e, _)| n.is_new(e)).map(|(e, _)| e.at_ms - t).collect::<Vec<_>>();
        let mut window = d.load_notices().unwrap();
        assert_eq!((news(&window), window.list(&all).len()), (vec![2, 1, 0], 4), "what is from before is listed, but not new");
        window.apply(&Mark::Read(id(&all[0])));
        mark(&d, &Mark::Gone(id(&all[1]))).unwrap();
        window.join(d.load_notices().unwrap());
        assert_eq!(news(&window), [0]);
        window.apply(&Mark::ReadTo(t + 2));
        assert!(news(&window).is_empty() && window.read.is_empty() && window.list(&all).len() == 3);
        window.apply(&Mark::GoneTo(t + 2));
        assert!(window.list(&all).is_empty());
    }

    #[test]
    fn each_alert_goes_out_once_and_never_a_backlog() {
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        begin(&d).unwrap();
        let t = now_ms() + 10;
        let bad = |s| Event { severity: Some(s), ..event(t + 3, Area::Security, How::Warn, "1 new vulnerability published") };
        let mut all = vec![bad(Severity::Critical), bad(Severity::High), event(t + 2, Area::Packages, How::Failed, "Did not update x"), event(t + 1, Area::Servers, How::Failed, "Ended by itself"), event(5, Area::Servers, How::Failed, "old")];
        let on = hook("https://example.com/x");
        let texts = |v: Vec<Event>| v.into_iter().map(|e| (e.area, e.severity)).collect::<Vec<_>>();
        assert_eq!(texts(due(&d, &on, &all).unwrap()), [(Area::Servers, None), (Area::Security, Some(Severity::Critical))]);
        assert!(due(&d, &on, &all).unwrap().is_empty());
        all.insert(0, event(t + 4, Area::Servers, How::Failed, "Ended by itself"));
        assert!(due(&d, &hook(""), &all).unwrap().is_empty() && due(&d, &on, &all).unwrap().is_empty(), "turning it on does not send what is past");
        all.insert(0, event(t + 5, Area::Servers, How::Failed, "Ended by itself"));
        assert!(due(&d, &Webhook { crashes: false, ..on }, &all).unwrap().is_empty());
    }

    #[test]
    fn every_service_gets_the_form_it_reads() {
        let e = Event { severity: Some(Severity::Critical), detail: "critical in next: <b>".into(), ..event(1_772_323_199_004, Area::Security, How::Warn, "1 new vulnerability published") };
        assert_eq!(message("https://hooks.slack.com/services/a", &e, "Tide")["text"], "Tide: 1 new vulnerability published\ncritical in next: &lt;b&gt;");
        assert!(message("https://discord.com/api/webhooks/1/a", &e, "Tide")["content"].as_str().unwrap().starts_with("Tide: "));
        let m = message("https://hooks.slack.com.example.com/", &e, "Tide");
        assert_eq!((&m["severity"], &m["projectId"], &m["timestamp"]), (&json!("critical"), &json!("tide"), &json!("2026-02-28T23:59:59.004Z")));
        let crash = Event { detail: "/home/me/secret".into(), ..event(1, Area::Servers, How::Failed, "Ended by itself") };
        assert!(!message("https://example.com", &crash, "Tide").to_string().contains("secret"));
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn an_alert_arrives_as_written_and_a_refusal_is_noted_without_the_address() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got = std::thread::spawn(move || {
            let mut all = Vec::new();
            for answer in ["204 No Content", "404 Not Found", "404 Not Found"] {
                let (mut s, _) = l.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                let (mut text, mut b) = (Vec::new(), [0; 4096]);
                while let Ok(n @ 1..) = s.read(&mut b) {
                    text.extend(&b[..n]);
                    if text.ends_with(b"}") { break; }
                }
                write!(s, "HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                all.push(String::from_utf8(text).unwrap());
            }
            all
        });
        let tmp = TempDir::new();
        let d = JsonStore::new(&tmp.0);
        let e = event(7, Area::Servers, How::Failed, "Ended \"by\\itself\" [1-3] ü");
        let h = hook(&format!("http://127.0.0.1:{port}/token-abc"));
        send(&d, &h, &e, "Tide");
        assert!(d.events().is_empty());
        send(&d, &h, &e, "Tide");
        let got = got.join().unwrap();
        assert!(got[0].starts_with("POST /token-abc ") && got[0].contains("application/json"));
        let body: Value = serde_json::from_str(got[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["title"], "Tide: Ended \"by\\itself\" [1-3] ü");
        let told = &d.events()[0];
        assert!(kind(told) == Some(Kind::Alert) && told.text.ends_with("127.0.0.1") && told.detail.contains("404"), "{told:?}");
        assert!(!format!("{told:?}").contains("token-abc"));
    }
}
