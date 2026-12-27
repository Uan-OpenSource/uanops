//! Newline-delimited JSON-RPC 2.0 between a hub (daemon) and an agent.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Debug)]
pub struct Request {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Response {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    pub fn ok(id: u64, result: Value) -> Self {
        Self { jsonrpc: "2.0".into(), id, result: Some(result), error: None }
    }
    pub fn err(id: u64, code: i64, message: impl Into<String>) -> Self {
        Self { jsonrpc: "2.0".into(), id, result: None, error: Some(RpcError { code, message: message.into() }) }
    }
}

/// The agent's first reply: who it is and where it runs.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Hello {
    pub version: String,
    pub protocol: u32,
    pub os: String,
    pub arch: String,
    pub pid: u32,
    pub distro: Option<String>,
    pub home: Option<String>,
    /// Where UanOps keeps its data there.
    pub data_dir: Option<String>,
}

impl Hello {
    pub fn here() -> Self {
        Self {
            version: crate::VERSION.into(),
            protocol: crate::PROTOCOL,
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            pid: std::process::id(),
            distro: std::env::var("WSL_DISTRO_NAME").ok(),
            home: std::env::var("HOME").ok(),
            data_dir: crate::store::data_dir().ok().map(|d| d.display().to_string()),
        }
    }
}
