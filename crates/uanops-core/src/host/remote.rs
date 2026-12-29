//! A host reached through an agent: `uanops agent --stdio` at the other end of a pipe, normally in a WSL distro.
//! Calls from different threads share the pipe and run at the same time; replies are matched by id.
use super::{Cancel, Host, Output, Run, Service, ServiceState, Stopped};
use crate::proto::{Hello, Request, Response};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Reply = Result<Value, String>;

/// Calls waiting for a reply, or why the connection ended.
struct Pending {
    waiting: HashMap<u64, Sender<Reply>>,
    next_id: u64,
    closed: Option<String>,
}

pub struct AgentHost {
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    pending: Arc<Mutex<Pending>>,
    child: Mutex<Option<Child>>,
    hello: Hello,
}

/// Slack on top of an operation's own limit before the hub gives up on the agent.
const MARGIN: Duration = Duration::from_secs(10);

impl AgentHost {
    /// `--exec` skips the distro's login shell, so profile scripts cannot print into the protocol stream.
    pub fn wsl(distro: &str, agent_path: &str) -> Result<Self, String> {
        let mut child = super::wsl::exec(distro, &[agent_path, "agent", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("could not start wsl.exe: {e}"))?;
        let (stdout, stdin) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        Self::start(stdout, stdin, Some(child))
    }

    /// Talks to an agent over any pair of pipes.
    pub fn over(reader: impl Read + Send + 'static, writer: impl Write + Send + 'static) -> Result<Self, String> {
        Self::start(reader, writer, None)
    }

    fn start(reader: impl Read + Send + 'static, writer: impl Write + Send + 'static, child: Option<Child>) -> Result<Self, String> {
        let pending = Arc::new(Mutex::new(Pending { waiting: HashMap::new(), next_id: 1, closed: None }));
        let shared = pending.clone();
        std::thread::spawn(move || {
            let why = read_replies(reader, &shared);
            let mut p = shared.lock().unwrap();
            for (_, tx) in p.waiting.drain() {
                let _ = tx.send(Err(why.clone()));
            }
            p.closed = Some(why);
        });
        let mut host = Self { writer: Mutex::new(Some(Box::new(writer))), pending, child: Mutex::new(child), hello: Hello::default() };
        // A stopped distro has to boot first, so the first call gets longer than any other.
        host.hello = host.call("hello", json!({}), Duration::from_secs(60))?;
        // The agent is version-locked to the hub: a mismatch is refused here rather than failing oddly later.
        if (host.hello.protocol, host.hello.version.as_str()) != (crate::PROTOCOL, crate::VERSION) {
            return Err(format!(
                "the agent is version {} (protocol {}) but this is {} (protocol {}); install the matching agent",
                host.hello.version, host.hello.protocol, crate::VERSION, crate::PROTOCOL
            ));
        }
        Ok(host)
    }

    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// False once the pipe has closed; every later call would fail.
    pub fn connected(&self) -> bool {
        self.pending.lock().unwrap().closed.is_none()
    }

    pub fn call<T: DeserializeOwned>(&self, method: &str, params: Value, limit: Duration) -> Result<T, String> {
        self.call_cancellable(method, params, limit, &Cancel::default())
    }

    fn call_cancellable<T: DeserializeOwned>(&self, method: &str, params: Value, limit: Duration, cancel: &Cancel) -> Result<T, String> {
        let (tx, rx) = channel();
        let id = {
            let mut p = self.pending.lock().unwrap();
            if let Some(why) = &p.closed {
                return Err(why.clone());
            }
            let id = p.next_id;
            p.next_id += 1;
            p.waiting.insert(id, tx);
            id
        };
        if let Err(e) = self.send(id, method, params) {
            self.pending.lock().unwrap().waiting.remove(&id);
            return Err(e);
        }
        let deadline = Instant::now() + limit;
        let mut told = false;
        let value = loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(reply) => break reply?,
                Err(RecvTimeoutError::Disconnected) => return Err("the agent connection closed".into()),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    self.pending.lock().unwrap().waiting.remove(&id);
                    return Err(format!("the agent did not answer `{method}` in {} s", limit.as_secs()));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            // The agent still answers the original call, with whatever the command had printed.
            if cancel.is_set() && !told {
                told = true;
                self.send(0, "cancel", json!({ "id": id }))?;
            }
        };
        serde_json::from_value(value).map_err(|e| format!("unexpected reply to `{method}`: {e}"))
    }

    fn send(&self, id: u64, method: &str, params: Value) -> Result<(), String> {
        let mut line = serde_json::to_string(&Request { jsonrpc: "2.0".into(), id, method: method.into(), params }).unwrap();
        line.push('\n');
        let mut writer = self.writer.lock().unwrap();
        let w = writer.as_mut().ok_or("the agent connection is closed")?;
        w.write_all(line.as_bytes()).and_then(|_| w.flush()).map_err(|e| format!("could not reach the agent: {e}"))
    }
}

/// Returns why reading stopped.
fn read_replies(reader: impl Read, pending: &Mutex<Pending>) -> String {
    for line in BufReader::new(reader).lines() {
        let line = match line {
            Ok(l) if l.trim().is_empty() => continue,
            Ok(l) => l,
            Err(e) => return format!("lost the agent connection: {e}"),
        };
        // Anything but a frame means something else is printing to the agent's stdout; stop instead of guessing.
        let Ok(resp) = serde_json::from_str::<Response>(line.trim()) else {
            return format!("the agent sent something unexpected: {:?}", line.chars().take(200).collect::<String>());
        };
        if let Some(tx) = pending.lock().unwrap().waiting.remove(&resp.id) {
            let _ = tx.send(match resp.error {
                Some(e) => Err(e.message),
                None => Ok(resp.result.unwrap_or(Value::Null)),
            });
        }
    }
    "the agent closed the connection".into()
}

/// Closing the pipe is what tells the agent to exit. Servers it started keep running.
impl Drop for AgentHost {
    fn drop(&mut self) {
        self.writer.lock().unwrap().take();
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let end = Instant::now() + Duration::from_secs(2);
            while matches!(child.try_wait(), Ok(None)) {
                if Instant::now() >= end {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

impl Host for AgentHost {
    fn run(&self, run: &Run, cancel: &Cancel) -> Result<Output, String> {
        self.call_cancellable("run", json!(run), Duration::from_millis(run.timeout_ms) + MARGIN, cancel)
    }
    fn read_file(&self, path: &str) -> Result<String, String> {
        self.call("read_file", json!({ "path": path }), MARGIN)
    }
    fn is_dir(&self, path: &str) -> Result<bool, String> {
        self.call("is_dir", json!({ "path": path }), MARGIN)
    }
    fn files(&self, what: &super::files::Files) -> Result<Value, String> {
        // Emptying a large node_modules takes a while.
        self.call("files", json!(what), Duration::from_secs(300))
    }
    fn pack(&self, what: &super::pack::Pack, cancel: &Cancel) -> Result<Value, String> {
        self.call_cancellable("pack", json!(what), Duration::from_secs(4 * 3600), cancel)
    }
    fn port_open(&self, port: u16) -> Result<bool, String> {
        self.call("port_open", json!({ "port": port }), MARGIN)
    }
    fn start(&self, s: &Service) -> Result<ServiceState, String> {
        // The first command also captures the login environment, which can take a while.
        self.call("start", json!(s), MARGIN * 3)
    }
    fn stop(&self, id: &str, grace: Duration) -> Result<Stopped, String> {
        self.call("stop", json!({ "id": id, "grace_ms": grace.as_millis() as u64 }), grace + MARGIN)
    }
    fn services(&self) -> Result<Vec<ServiceState>, String> {
        self.call("services", json!({}), MARGIN)
    }
    fn log(&self, id: &str, max: u64) -> Result<String, String> {
        self.call("log", json!({ "id": id, "max": max }), MARGIN)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::{End, LocalHost};

    fn connected() -> AgentHost {
        let (agent_in, hub_out) = std::io::pipe().unwrap();
        let (hub_in, agent_out) = std::io::pipe().unwrap();
        std::thread::spawn(move || crate::agent::serve(BufReader::new(agent_in), agent_out, LocalHost::new()));
        AgentHost::over(hub_in, hub_out).unwrap()
    }
    fn sh(script: &str) -> Run {
        Run::new(["sh", "-c", script])
    }

    #[test]
    fn a_slow_command_does_not_block_other_calls() {
        let host = connected();
        host.run(&sh("true"), &Cancel::default()).unwrap(); // login environment is now cached
        let (host, cancel) = (&host, &Cancel::default());
        std::thread::scope(|s| {
            let slow = s.spawn(move || host.run(&sh("sleep 1.5; echo slow"), cancel).unwrap());
            std::thread::sleep(Duration::from_millis(100));
            let t = Instant::now();
            assert_eq!(host.run(&sh("echo fast"), cancel).unwrap().stdout, "fast\n");
            host.port_open(9).unwrap();
            assert!(t.elapsed() < Duration::from_secs(1), "waited for the slow command");
            assert_eq!(slow.join().unwrap().stdout, "slow\n");
        });
    }

    #[test]
    fn cancel_reaches_the_command_and_keeps_its_output() {
        let host = connected();
        let cancel = Cancel::default();
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            c.cancel();
        });
        let t = Instant::now();
        host.run(&sh("true"), &Cancel::default()).unwrap();
        let out = host.run(&sh("echo started; sleep 30"), &cancel).unwrap();
        assert_eq!((out.end, out.stdout.as_str()), (End::Cancelled, "started\n"));
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn timeouts_and_errors_come_back_as_such() {
        let host = connected();
        let out = host.run(&sh("sleep 30").timeout(Duration::from_millis(200)), &Cancel::default()).unwrap();
        assert_eq!(out.end, End::TimedOut);
        assert!(host.read_file("/no/such/file").unwrap_err().contains("/no/such/file"));
        assert!(host.call::<Value>("nope", json!({}), MARGIN).unwrap_err().contains("nope"));
    }

    #[test]
    fn a_dead_agent_fails_calls_instead_of_hanging() {
        let (agent_in, hub_out) = std::io::pipe().unwrap();
        let (hub_in, mut agent_out) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            let mut lines = BufReader::new(agent_in).lines();
            lines.next();
            let hello = json!({ "jsonrpc": "2.0", "id": 1, "result": Hello::here() });
            writeln!(agent_out, "{hello}").unwrap();
            lines.next(); // take one request, then die
        });
        let host = AgentHost::over(hub_in, hub_out).unwrap();
        let t = Instant::now();
        assert!(host.port_open(80).is_err());
        assert!(host.port_open(80).is_err());
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_different_version_is_refused() {
        let (agent_in, hub_out) = std::io::pipe().unwrap();
        let (hub_in, mut agent_out) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            BufReader::new(agent_in).lines().next();
            let old = Hello { version: "0.0.1".into(), ..Hello::here() };
            writeln!(agent_out, "{}", json!({ "jsonrpc": "2.0", "id": 1, "result": old })).unwrap();
        });
        let e = AgentHost::over(hub_in, hub_out).err().unwrap();
        assert!(e.contains("0.0.1"), "{e}");
    }
}
