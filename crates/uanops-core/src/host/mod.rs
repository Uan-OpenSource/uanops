//! Where commands run. Core never shells out directly: everything goes through a [`Host`], so a project inside a
//! WSL distro and one on this machine are handled by the same code.
pub mod files;
pub mod pack;
mod load;
mod local;
#[cfg(unix)]
mod procs;
mod remote;
mod service;
pub(crate) use service::plain;
#[cfg(windows)]
mod windows;
pub mod wsl;

pub use load::Load;
pub use local::LocalHost;
pub use remote::AgentHost;
#[cfg(windows)]
pub use windows::{finish_starts, interrupt, join_terminal};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set from any thread to stop a running command. Clones share one flag.
#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A command to run to completion. There is always a timeout: a hung tool must not hold a worker forever.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    /// Empty with a `log`: only writes the title there.
    pub argv: Vec<String>,
    /// `argv` is one line for the system's shell, where a plain `next build` means the project's own copy.
    #[serde(default)]
    pub shell: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Added to the login environment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Without the person's own variables, which can hold secrets: only what programs need to work.
    #[serde(default)]
    pub bare: bool,
    pub timeout_ms: u64,
    /// Also written, as it is printed, to a log that `Host::log` can read meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<RunLog>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunLog {
    pub id: String,
    /// The line above the output.
    pub title: String,
    /// Begins the log anew instead of adding to it.
    pub fresh: bool,
}

impl Run {
    pub fn new<S: Into<String>>(argv: impl IntoIterator<Item = S>) -> Self {
        Self { argv: argv.into_iter().map(Into::into).collect(), shell: false, cwd: None, env: BTreeMap::new(), bare: false, timeout_ms: 30_000, log: None }
    }
    pub fn script(line: impl Into<String>) -> Self {
        Self { shell: true, ..Self::new([line]) }
    }
    pub fn cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }
    pub fn timeout(mut self, d: Duration) -> Self {
        self.timeout_ms = d.as_millis() as u64;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Exited,
    TimedOut,
    Cancelled,
}

/// What a command printed, however it ended. Output from before a timeout or a cancel is kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Output {
    pub end: End,
    /// None when a signal ended the process, including our own on timeout or cancel.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.end == End::Exited && self.code == Some(0)
    }
}

/// A project's dev server, to be started. `id` names its record and log on the host.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Service {
    pub id: String,
    /// Run by the system's shell, as written in the project's scripts.
    pub command: String,
    /// Run first, in the same session and log; the server starts only if it succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    /// A production server rather than a dev server.
    #[serde(default)]
    pub production: bool,
    pub cwd: String,
    /// Passed on as `PORT`.
    pub port: u16,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// The last server started for a project, running or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceState {
    pub id: String,
    pub cwd: String,
    pub port: u16,
    pub pid: u32,
    pub alive: bool,
    /// Since it was started, by the host's own clock. Only meaningful while alive.
    pub uptime_ms: u64,
    pub memory_kb: u64,
    /// Processor time used since it was started.
    #[serde(default)]
    pub cpu_ms: u64,
    /// UanOps stopped it, or the machine went down. Not alive and not stopped means it ended by itself.
    pub stopped: bool,
    pub production: bool,
    /// Known only to the agent that started it.
    pub exit: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    /// It ignored the request to end and was killed.
    pub forced: bool,
}

pub trait Host: Send + Sync {
    /// Err means the command could not be run at all; a non-zero exit is an `Ok` with its code.
    fn run(&self, run: &Run, cancel: &Cancel) -> Result<Output, String>;
    fn read_file(&self, path: &str) -> Result<String, String>;
    fn is_dir(&self, path: &str) -> Result<bool, String>;
    fn files(&self, what: &files::Files) -> Result<serde_json::Value, String>;
    /// Packs or unpacks a whole project, which can take long.
    fn pack(&self, _what: &pack::Pack, _cancel: &Cancel) -> Result<serde_json::Value, String> {
        Err("projects cannot be packed here".into())
    }
    fn windows(&self) -> bool {
        false
    }
    /// Judged on the host itself: a hub's view of a WSL port lags by a second or two.
    fn port_open(&self, port: u16) -> Result<bool, String>;
    /// Fails if it is already running, if its port is taken, or if it ends straight away.
    fn start(&self, s: &Service) -> Result<ServiceState, String>;
    /// Ok only when every process of the server is gone.
    fn stop(&self, id: &str, grace: Duration) -> Result<Stopped, String>;
    /// Every server this host has a record of.
    fn services(&self) -> Result<Vec<ServiceState>, String>;
    /// The end of the server's output, at most `max` bytes, as plain text.
    fn log(&self, id: &str, max: u64) -> Result<String, String>;
}
