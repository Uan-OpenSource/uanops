//! The agent: serves a [`Host`] over a pipe. Runs inside a WSL distro (or any Unix machine).
//! stdout carries protocol frames only; diagnostics go to stderr.
use crate::host::{Cancel, Host, Run, Service};
use crate::proto::{Hello, Request, Response};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::Mutex;
use std::time::Duration;

/// Serves until the pipe closes. Each request gets its own thread, so a long install never delays a port check or Stop.
/// Closing the pipe cancels commands still running; servers are left running for the next hub to find.
pub fn serve(input: impl BufRead, output: impl Write + Send, host: impl Host) -> std::io::Result<()> {
    let output = Mutex::new(output);
    let running: Mutex<HashMap<u64, Cancel>> = Mutex::default();
    let reply = |resp: Response| {
        let mut line = serde_json::to_string(&resp).unwrap();
        line.push('\n');
        let mut out = output.lock().unwrap();
        // A failed write means the hub is gone; the read side ends the loop.
        let _ = out.write_all(line.as_bytes()).and_then(|_| out.flush());
    };
    std::thread::scope(|scope| {
        let (host, running, reply) = (&host, &running, &reply);
        let mut result = Ok(());
        for line in input.lines() {
            let line = match line {
                Ok(l) if l.trim().is_empty() => continue,
                Ok(l) => l,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            let req = match serde_json::from_str::<Request>(&line) {
                Ok(req) => req,
                Err(e) => {
                    reply(Response::err(0, -32700, format!("parse error: {e}")));
                    continue;
                }
            };
            // A notification: the cancelled call itself sends the reply.
            if req.method == "cancel" {
                if let Some(c) = req.params["id"].as_u64().and_then(|id| running.lock().unwrap().get(&id).cloned()) {
                    c.cancel();
                }
                continue;
            }
            let cancel = Cancel::default();
            running.lock().unwrap().insert(req.id, cancel.clone());
            scope.spawn(move || {
                let resp = match dispatch(host, &req.method, req.params, &cancel) {
                    Ok(v) => Response::ok(req.id, v),
                    Err(e) => Response::err(req.id, -32000, e),
                };
                running.lock().unwrap().remove(&req.id);
                reply(resp);
            });
        }
        running.lock().unwrap().values().for_each(Cancel::cancel);
        result
    })
}

fn params<T: DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("bad parameters: {e}"))
}

#[derive(Deserialize)]
struct Path {
    path: String,
}
#[derive(Deserialize)]
struct Port {
    port: u16,
}
#[derive(Deserialize)]
struct Stop {
    id: String,
    grace_ms: u64,
}
#[derive(Deserialize)]
struct Log {
    id: String,
    max: u64,
}

fn dispatch(host: &impl Host, method: &str, p: Value, cancel: &Cancel) -> Result<Value, String> {
    Ok(match method {
        "hello" => json!(Hello::here()),
        "run" => json!(host.run(&params::<Run>(p)?, cancel)?),
        "read_file" => json!(host.read_file(&params::<Path>(p)?.path)?),
        "is_dir" => json!(host.is_dir(&params::<Path>(p)?.path)?),
        "files" => host.files(&params(p)?)?,
        "pack" => host.pack(&params(p)?, cancel)?,
        "port_open" => json!(host.port_open(params::<Port>(p)?.port)?),
        "start" => json!(host.start(&params::<Service>(p)?)?),
        "stop" => {
            let s: Stop = params(p)?;
            json!(host.stop(&s.id, Duration::from_millis(s.grace_ms))?)
        }
        "services" => json!(host.services()?),
        "log" => {
            let l: Log = params(p)?;
            // A reply is one line in memory at both ends.
            json!(host.log(&l.id, l.max.min(1 << 20))?)
        }
        other => return Err(format!("unknown method `{other}`")),
    })
}

/// Runs until no server started by UanOps is left here. One at a time: a second waits a little, in case the first is just
/// leaving, then goes.
#[cfg(unix)]
pub fn keep_awake(host: &impl Host, dir: &std::path::Path, every: Duration) -> Result<(), String> {
    let path = dir.join("keep-awake.lock");
    let lock = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let end = std::time::Instant::now() + every * 2;
    while lock.try_lock().is_err() {
        if std::time::Instant::now() > end {
            return Ok(());
        }
        std::thread::sleep(every / 10);
    }
    while host.services()?.iter().any(|s| s.alive) {
        std::thread::sleep(every);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::host::LocalHost;
    use std::time::Instant;

    #[test]
    fn keeps_awake_only_while_a_server_runs() {
        let tmp = crate::store::TempDir::new();
        let host = LocalHost::at(&tmp.0);
        let every = Duration::from_millis(100);
        let t = Instant::now();
        keep_awake(&host, &tmp.0, every).unwrap();
        assert!(t.elapsed() < every);
        let s = serde_json::from_value(json!({ "id": "a", "command": "sleep 60", "cwd": tmp.0, "port": 1 })).unwrap();
        host.start(&s).unwrap();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| keep_awake(&host, &tmp.0, every));
            std::thread::sleep(every);
            keep_awake(&host, &tmp.0, every).unwrap(); // the second gives up
            assert!(!first.is_finished());
            host.stop("a", Duration::from_secs(1)).unwrap();
            first.join().unwrap().unwrap();
        });
    }
}
