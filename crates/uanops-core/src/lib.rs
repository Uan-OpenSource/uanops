//! UanOps core. No UI dependency.
pub mod add;
pub mod agent;
pub mod browser;
pub mod control;
pub mod events;
pub mod holders;
pub mod host;
pub mod hosts;
mod managers;
pub mod notices;
pub mod packages;
pub mod pages;
mod parents;
pub mod patch;
pub mod project;
pub mod proto;
pub mod leaks;
pub mod lint;
pub mod mcp;
pub mod record;
pub mod registry;
pub mod release;
pub mod schedule;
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
pub const PROTOCOL: u32 = 9;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
