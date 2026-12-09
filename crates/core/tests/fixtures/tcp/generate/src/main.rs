//! Writes the fixture lines by serialising upstream's own protocol types (`third_party/kanata/tcp_protocol`, the
//! pinned tag), so the bytes are exactly what kanata's `as_bytes` produces. Usage: `tcp-fixtures <output dir>`.

use kanata_tcp_protocol::{ClientMessage, ServerMessage, ServerResponse};
use std::{env, fs, path::Path};

fn main() {
    let dir = env::args()
        .nth(1)
        .expect("usage: tcp-fixtures <output dir>");
    let dir = Path::new(&dir);
    for (name, message) in server_messages() {
        write(dir, name, &message.as_bytes());
    }
    for (name, message) in server_responses() {
        write(dir, name, &message.as_bytes());
    }
    for (name, message) in client_messages() {
        let mut line = serde_json::to_vec(&message).expect("ClientMessage serializes");
        line.push(b'\n');
        write(dir, name, &line);
    }
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn server_messages() -> Vec<(&'static str, ServerMessage)> {
    vec![
        (
            "layer_change_base",
            ServerMessage::LayerChange { new: "base".into() },
        ),
        (
            "layer_change_nav",
            ServerMessage::LayerChange { new: "nav".into() },
        ),
        (
            "layer_names",
            ServerMessage::LayerNames {
                names: strings(&["base", "nav"]),
            },
        ),
        (
            "current_layer_name",
            ServerMessage::CurrentLayerName { name: "nav".into() },
        ),
        (
            "current_layer_info",
            ServerMessage::CurrentLayerInfo {
                name: "nav".into(),
                cfg_text: "(deflayer nav\n  a b\n)".into(),
            },
        ),
        (
            "config_file_reload",
            ServerMessage::ConfigFileReload {
                new: "/home/user/.config/kanata-gui/active.kbd".into(),
            },
        ),
        (
            "error",
            ServerMessage::Error {
                msg: "unknown virtual/fake key: nope".into(),
            },
        ),
        // The version, the protocol number and the capability list kanata 1.12.0 sends in its Hello handler.
        (
            "hello_ok",
            ServerMessage::HelloOk {
                version: "1.12.0".into(),
                protocol: 1,
                capabilities: strings(&[
                    "reload",
                    "layer-names",
                    "fake-key-names",
                    "layer-change",
                    "hold-activated",
                    "tap-activated",
                    "current-layer-name",
                    "current-layer-info",
                    "fake-key",
                    "set-mouse",
                ]),
            },
        ),
        (
            "hello_ok_old",
            ServerMessage::HelloOk {
                version: "1.11.0".into(),
                protocol: 1,
                capabilities: strings(&["reload"]),
            },
        ),
        (
            "reload_result_ok",
            ServerMessage::ReloadResult {
                ok: true,
                timeout_ms: None,
            },
        ),
        (
            "reload_result_failed",
            ServerMessage::ReloadResult {
                ok: false,
                timeout_ms: None,
            },
        ),
        (
            "reload_result_timeout",
            ServerMessage::ReloadResult {
                ok: false,
                timeout_ms: Some(5000),
            },
        ),
        // Messages the app does not use; it must ignore them.
        (
            "hold_activated",
            ServerMessage::HoldActivated { key: "caps".into() },
        ),
        (
            "message_push",
            ServerMessage::MessagePush {
                message: serde_json::json!(["hello", 1]),
            },
        ),
    ]
}

fn server_responses() -> Vec<(&'static str, ServerResponse)> {
    vec![
        ("status_ok", ServerResponse::Ok),
        (
            "status_error",
            ServerResponse::Error {
                msg: "Failed to parse the config: bad syntax".into(),
            },
        ),
        // What a kanata that does not know Hello answers before it closes the connection.
        (
            "deserialize_error",
            ServerResponse::Error {
                msg: "Failed to deserialize command: unknown variant `Hello`".into(),
            },
        ),
    ]
}

fn client_messages() -> Vec<(&'static str, ClientMessage)> {
    vec![
        ("client_hello", ClientMessage::Hello {}),
        (
            "client_request_layer_names",
            ClientMessage::RequestLayerNames {},
        ),
        (
            "client_request_current_layer_name",
            ClientMessage::RequestCurrentLayerName {},
        ),
        (
            "client_request_current_layer_info",
            ClientMessage::RequestCurrentLayerInfo {},
        ),
        (
            "client_change_layer",
            ClientMessage::ChangeLayer { new: "nav".into() },
        ),
        (
            "client_reload",
            ClientMessage::Reload {
                wait: Some(true),
                timeout_ms: Some(5000),
            },
        ),
    ]
}

fn write(dir: &Path, name: &str, bytes: &[u8]) {
    fs::create_dir_all(dir).expect("create the output dir");
    fs::write(dir.join(format!("{name}.jsonl")), bytes).expect("write a fixture");
}
