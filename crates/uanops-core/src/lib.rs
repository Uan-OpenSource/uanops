//! UanOps core. No UI dependency.
/// Until people have used it on real Macs.
pub const NEW_ON_MAC: &str = "UanOps on a Mac is new and has had little testing. Try it on a copy of a project first.";

/// Where this program is, for what starts it later. Linux says "(deleted)" once a newer one was put in its place.
pub fn program() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let now = exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map(std::path::PathBuf::from);
    Ok(now.filter(|p| !exe.exists() && p.exists()).unwrap_or(exe))
}

pub mod add;
pub mod alarms;
pub mod along;
pub mod archive;
pub mod backup;
pub mod agent;
pub mod browser;
pub mod builds;
pub mod copies;
pub mod control;
#[cfg(target_os = "linux")]
pub mod desktop;
pub mod events;
pub mod holders;
pub mod host;
pub mod hosts;
mod managers;
pub mod needed;
pub mod notices;
pub mod online;
pub mod packages;
pub mod pages;
mod parents;
pub mod patch;
pub mod project;
pub mod proto;
pub mod leaks;
pub mod lint;
pub mod mcp;
pub mod needs;
pub mod record;
mod refused;
pub mod registry;
pub mod release;
pub mod schedule;
pub mod search;
pub mod settings;
pub mod status;
pub mod store;
pub mod stale;
pub mod tidy;
pub mod tools;
pub mod trust;
pub mod veil;
pub mod vercel;
pub mod wake;
pub mod when;
pub mod workspaces;

/// What the program is called, wherever its name ends up outside of it: folders, tasks, files. The wording in the window and
/// the commands is separate.
pub const NAME: &str = "UanOps";
/// The same where only small letters fit.
pub const SLUG: &str = "uanops";
/// This edition, for people to read. Never for folders or tasks: they would be looked for in another place.
pub const EDITION: &str = "UanOps CE";
/// Its name until December 2026. What a version from then left is taken over: see `store::data_dir`, `host/wsl.rs` and `wake.rs`.
pub(crate) const FORMER_NAME: &str = "HexOps";
pub(crate) const FORMER_SLUG: &str = "hexops";
/// Bumped on any incompatible change to the agent protocol.
pub const PROTOCOL: u32 = 10;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
