//! The machines projects live on, each connected once and shared.
use crate::host::{AgentHost, Host, LocalHost, wsl};
use crate::registry::HostId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Slot = Arc<Mutex<Option<Arc<AgentHost>>>>;

pub struct Hosts {
    local: Arc<LocalHost>,
    /// One lock per distro: a slow boot holds up only its own projects, and two callers never connect twice.
    wsl: Mutex<HashMap<String, Slot>>,
    /// The distros being connected to, and since when.
    waiting: Mutex<HashMap<String, Instant>>,
    /// The Linux build of this program, for installing into a distro.
    agent: Option<&'static [u8]>,
}

impl Hosts {
    pub fn new(agent: Option<&'static [u8]>) -> Self {
        Self { local: Arc::new(LocalHost::new()), wsl: Mutex::default(), waiting: Mutex::default(), agent }
    }

    /// Connects when needed, and again after a connection was lost.
    pub fn get(&self, id: &HostId) -> Result<Arc<dyn Host>, String> {
        Ok(match id {
            HostId::Local => self.local.clone(),
            HostId::Wsl(d) if std::env::var("WSL_DISTRO_NAME").as_ref() == Ok(d) => self.local.clone(),
            HostId::Wsl(d) => self.distro(d)?,
        })
    }

    /// Only if it can be asked right now: neither connects nor waits for that.
    pub fn at_hand(&self, id: &HostId) -> Option<Arc<dyn Host>> {
        match id {
            HostId::Wsl(d) if std::env::var("WSL_DISTRO_NAME").as_ref() != Ok(d) => {
                let slot = self.wsl.lock().unwrap().get(d)?.clone();
                let host = slot.try_lock().ok()?.as_ref().filter(|h| h.connected())?.clone();
                Some(host)
            }
            _ => Some(self.local.clone()),
        }
    }

    /// Windows shuts a distro down when nothing from Windows is attached to it, and the servers in it with it. This leaves
    /// a small process attached for as long as a server runs there, also after UanOps closes.
    pub fn keep_awake(&self, id: &HostId) {
        if let (true, HostId::Wsl(d), Some(agent)) = (cfg!(windows), id, self.agent)
            && let Ok(h) = self.distro(d)
        {
            wsl::keep_awake(d, agent, h.hello());
        }
    }

    /// Distros that have let a connection wait for at least this long.
    pub fn silent(&self, at_least: Duration) -> Vec<String> {
        let mut all: Vec<String> = self.waiting.lock().unwrap().iter().filter(|(_, since)| since.elapsed() >= at_least).map(|(d, _)| d.clone()).collect();
        all.sort();
        all
    }

    pub fn distro(&self, name: &str) -> Result<Arc<AgentHost>, String> {
        let slot = self.wsl.lock().unwrap().entry(name.into()).or_default().clone();
        let mut slot = slot.lock().unwrap();
        if let Some(h) = slot.as_ref().filter(|h| h.connected()) {
            return Ok(h.clone());
        }
        *slot = None;
        let agent = self.agent.ok_or("this build cannot connect to WSL; build it with tools/build-windows.sh")?;
        self.waiting.lock().unwrap().insert(name.into(), Instant::now());
        let host = wsl::connect(name, agent);
        self.waiting.lock().unwrap().remove(name);
        let host = Arc::new(host?);
        *slot = Some(host.clone());
        Ok(host)
    }
}
