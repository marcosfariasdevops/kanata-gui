//! The wire messages, written by hand against `tcp_protocol/src/lib.rs` at the pinned tag (the `third_party/kanata`
//! submodule). Only what ADR 0003 lets the app send is here, and only the server messages the client acts on: any
//! other server message fails to parse and is ignored.

use serde::{Deserialize, Serialize};

/// A message the app sends: one JSON object, one line.
#[derive(Debug, Serialize)]
pub enum ClientMessage {
    Hello {},
    RequestLayerNames {},
    RequestCurrentLayerName {},
    RequestCurrentLayerInfo {},
    ChangeLayer { new: String },
    Reload { wait: bool, timeout_ms: u64 },
}

impl ClientMessage {
    /// The message as it goes on the wire, newline included.
    ///
    /// # Panics
    /// Never: a `ClientMessage` holds only strings, numbers and booleans, which `serde_json` always serialises.
    #[must_use]
    // why: a ClientMessage is an enum of strings, numbers and booleans, which serde_json always serialises
    #[expect(clippy::expect_used, reason = "a ClientMessage always serialises")]
    pub fn to_line(&self) -> String {
        let mut line = serde_json::to_string(self).expect("a ClientMessage serializes");
        line.push('\n');
        line
    }
}

/// An unrequested or requested server message (an externally tagged object such as `{"LayerChange":{"new":"nav"}}`).
#[derive(Debug, Deserialize)]
pub enum ServerMessage {
    LayerChange {
        new: String,
    },
    LayerNames {
        names: Vec<String>,
    },
    CurrentLayerName {
        name: String,
    },
    CurrentLayerInfo {
        name: String,
        cfg_text: String,
    },
    ConfigFileReload {
        new: String,
    },
    Error {
        msg: String,
    },
    HelloOk {
        version: String,
        protocol: u8,
        capabilities: Vec<String>,
    },
    ReloadResult {
        ok: bool,
        timeout_ms: Option<u64>,
    },
}

/// The direct answer to a command: `{"status":"Ok"}` or `{"status":"Error","msg":"..."}`.
#[derive(Debug, Deserialize)]
#[serde(tag = "status")]
pub enum ServerResponse {
    Ok,
    Error { msg: String },
}

/// One line from the server, sorted.
#[derive(Debug)]
pub enum Incoming {
    Message(ServerMessage),
    Response(ServerResponse),
    /// Not JSON, or a message the app does not use.
    Ignored,
}

/// Sorts a line: a `status` key means a [`ServerResponse`], anything else is tried as a [`ServerMessage`].
pub fn parse(line: &str) -> Incoming {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Incoming::Ignored;
    };
    if value.get("status").is_some() {
        serde_json::from_value(value).map_or(Incoming::Ignored, Incoming::Response)
    } else {
        serde_json::from_value(value).map_or(Incoming::Ignored, Incoming::Message)
    }
}
