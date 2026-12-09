//! The manual check of #59: activate the active preset (the default one in an empty store) on this
//! machine, then print every layer kanata reports until Ctrl+C. It reads the environment the way the
//! app will (#57 owns the real settings): XDG directories, `PATH` and `HOME` for kanata, the UID for
//! the port, and the uinput group from /dev/uinput, /proc/self/status and /etc/group.
//!
//! Usage: `cargo run -p kanata-gui-core --example activate [ansi|iso|abnt2] [preset]`.
//! Stop kanata afterwards with `systemctl --user stop kanata-gui-kanata@default.service`.

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use kanata_gui_core::activate::{Setup, activate};
use kanata_gui_core::kanata::locate::{Located, Version, candidates, locate};
use kanata_gui_core::kanata::tcp::{Event, KanataLink, TcpLink, Timing};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::dbus::DbusSystemd;
use kanata_gui_core::service::{Service, default_port, uinput_access};
use kanata_gui_core::store::Store;

fn xdg(var: &str, home: &str, fallback: &str) -> PathBuf {
    env::var_os(var)
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(home).join(fallback), PathBuf::from)
}

fn uid(proc_status: &str) -> u32 {
    proc_status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|u| u.parse().ok())
        .unwrap_or(0)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let layout = match args.next().as_deref() {
        None | Some("ansi") => LayoutId::Ansi,
        Some("iso") => LayoutId::Iso,
        Some("abnt2") => LayoutId::Abnt2,
        Some(other) => return Err(format!("unknown layout {other}: ansi, iso or abnt2").into()),
    };
    let wanted = args.next();
    let home = env::var("HOME")?;
    let config = xdg("XDG_CONFIG_HOME", &home, ".config");
    let state = xdg("XDG_STATE_HOME", &home, ".local/state");

    let path_var = env::var_os("PATH").unwrap_or_default();
    let kanata = match locate(
        &candidates(&path_var, Some(home.as_ref()), None, None),
        &Version::minimum(),
    ) {
        Located::Found {
            path,
            tcp_server: true,
            ..
        } => path,
        other => return Err(format!("no usable kanata: {other:?}").into()),
    };

    let proc_status = fs::read_to_string("/proc/self/status")?;
    let uinput = uinput_access(
        fs::metadata("/dev/uinput")?.gid(),
        &env::var("USER").unwrap_or_default(),
        &proc_status,
        &fs::read_to_string("/etc/group")?,
    );
    let port = default_port(uid(&proc_status));
    println!(
        "kanata {}, port {port}, uinput {uinput:?}",
        kanata.display()
    );

    let store = Store::open(&config.join("kanata-gui"))?;
    let service = Service::new(DbusSystemd::new(Sandbox::None), config.join("systemd/user"));
    let setup = Setup {
        kanata,
        state_dir: state.join("kanata-gui"),
        instance: kanata_gui_core::instance::InstanceId::Default,
        devices: kanata_gui_core::kbd::Devices::Alone,
        port,
        layout,
        wait: Duration::from_secs(15),
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let (activated, link) = activate(
        &store,
        &service,
        || TcpLink::connect(addr, Timing::default()),
        &setup,
        wanted.as_deref(),
        &uinput,
    )?;
    println!(
        "kanata {} runs preset {} on layer {}; Ctrl+C to quit",
        activated.version, activated.preset, activated.layer
    );
    for event in link.events() {
        match event {
            Event::LayerChange { name } => println!("layer: {name}"),
            Event::Disconnected => println!("kanata disconnected; reconnecting"),
            other => println!("{other:?}"),
        }
    }
    Ok(())
}
