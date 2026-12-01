//! Writes the fixture lines by serialising upstream's own protocol types (third_party/kanata/tcp_protocol, the pinned
//! tag), so the bytes are exactly what kanata's `as_bytes` produces. Usage: `tcp-fixtures <output dir>`.

use kanata_tcp_protocol::{ClientMessage, ServerMessage, ServerResponse};
use std::{env, fs, path::Path};

fn main() {
    let dir = env::args().nth(1).expect("usage: tcp-fixtures <output dir>");
    let dir = Path::new(&dir);
    let server = |name: &str, message: ServerMessage| write(dir, name, &message.as_bytes());
    let response = |name: &str, message: ServerResponse| write(dir, name, &message.as_bytes());
    let client = |name: &str, message: &ClientMessage| {
        let mut line = serde_json::to_vec(message).expect("ClientMessage serializes");
        line.push(b'\n');
        write(dir, name, &line);
    };
    let strings = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();

    server("layer_change_base", ServerMessage::LayerChange { new: "base".into() });
    server("layer_change_nav", ServerMessage::LayerChange { new: "nav".into() });
    server("layer_names", ServerMessage::LayerNames { names: strings(&["base", "nav"]) });
    server("current_layer_name", ServerMessage::CurrentLayerName { name: "nav".into() });
    server("config_file_reload", ServerMessage::ConfigFileReload { new: "/home/user/.config/kanata-gui/active.kbd".into() });
    server("error", ServerMessage::Error { msg: "unknown virtual/fake key: nope".into() });
    // What kanata 1.12.0 sends for the version, the protocol number and the capability list in its Hello handler.
    server(
        "hello_ok",
        ServerMessage::HelloOk {
            version: "1.12.0".into(),
            protocol: 1,
            capabilities: strings(&[
                "reload", "layer-names", "fake-key-names", "layer-change", "hold-activated", "tap-activated",
                "current-layer-name", "current-layer-info", "fake-key", "set-mouse",
            ]),
        },
    );
    server(
        "hello_ok_old",
        ServerMessage::HelloOk { version: "1.11.0".into(), protocol: 1, capabilities: strings(&["reload"]) },
    );
    server("reload_result_ok", ServerMessage::ReloadResult { ok: true, timeout_ms: None });
    server("reload_result_failed", ServerMessage::ReloadResult { ok: false, timeout_ms: None });
    server("reload_result_timeout", ServerMessage::ReloadResult { ok: false, timeout_ms: Some(5000) });
    // Messages the app does not use; it must ignore them.
    server("hold_activated", ServerMessage::HoldActivated { key: "caps".into() });
    server("message_push", ServerMessage::MessagePush { message: serde_json::json!(["hello", 1]) });
    response("status_ok", ServerResponse::Ok);
    response("status_error", ServerResponse::Error { msg: "Failed to parse the config: bad syntax".into() });
    // What a kanata that does not know Hello answers before it closes the connection.
    response("deserialize_error", ServerResponse::Error { msg: "Failed to deserialize command: unknown variant `Hello`".into() });

    client("client_hello", &ClientMessage::Hello {});
    client("client_request_layer_names", &ClientMessage::RequestLayerNames {});
    client("client_request_current_layer_name", &ClientMessage::RequestCurrentLayerName {});
    client("client_change_layer", &ClientMessage::ChangeLayer { new: "nav".into() });
    client("client_reload", &ClientMessage::Reload { wait: Some(true), timeout_ms: Some(5000) });
}

fn write(dir: &Path, name: &str, bytes: &[u8]) {
    fs::create_dir_all(dir).expect("create the output dir");
    fs::write(dir.join(format!("{name}.jsonl")), bytes).expect("write a fixture");
}
