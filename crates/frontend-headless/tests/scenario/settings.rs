//! The settings as a user sees them: a change outlives the app, a file the app cannot trust is reported and left as it
//! was, a port another program listens on is refused, and a new port or kanata program restarts a running kanata with
//! the unit rewritten for it.

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::service::unit::PORT_DROPIN;
use kanata_gui_core::service::{TEMPLATE_NAME, UNIT_NAME};
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Link, Problem, Refused, Settings, Unit};

use crate::common::Frontend;

fn settings_event(event: &Event) -> Option<Settings> {
    match event {
        Event::Settings(settings) => Some(settings.clone()),
        _ => None,
    }
}

#[test]
fn a_changed_setting_is_back_after_a_restart() {
    let world = World::new(hold);
    let changed = Settings {
        port: Some(23_000),
        kanata: Some("/opt/kanata".into()),
        layout: Some(LayoutId::Abnt2),
        custom_layout: None,
        follow_layer: false,
        keyboards: Vec::new(),
    };

    let mut app = Frontend::start(&world);
    assert_eq!(
        app.until("the settings at start-up", settings_event),
        Settings::default()
    );
    app.ui.change_settings(changed.clone());
    assert_eq!(app.until("the changed settings", settings_event), changed);
    drop(app);

    let mut app = Frontend::start(&world);
    assert_eq!(
        app.until("the settings after a restart", settings_event),
        changed
    );
}

#[test]
fn a_file_that_cannot_be_trusted_is_reported_and_left_as_it_was() {
    let world = World::new(hold);
    let dir = world.dirs().config;
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.toml");
    let text = "version = 3\nport = 22000\n";
    fs::write(&file, text).unwrap();

    let mut app = Frontend::start(&world);
    let problem = app.until("the problem", |e| match e {
        Event::SettingsProblem(problem) => Some(problem.clone()),
        _ => None,
    });
    assert!(matches!(&problem, Problem::Newer { path, found: 3, .. } if *path == file));
    assert_eq!(
        app.until("the settings at start-up", settings_event),
        Settings::default()
    );

    let changed = Settings {
        port: Some(23_000),
        ..Settings::default()
    };
    app.ui.change_settings(changed.clone());
    assert_eq!(app.until("the changed settings", settings_event), changed);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port()
}

/// The unit the session writes on `world`: the template, then the default instance's port drop-in (ADR 0029).
fn unit_text(world: &World) -> String {
    let units = world.dirs().units;
    let template = fs::read_to_string(units.join(TEMPLATE_NAME)).expect("the template was written");
    let dropin = fs::read_to_string(units.join(format!("{UNIT_NAME}.d/{PORT_DROPIN}")))
        .expect("the drop-in was written");
    template + &dropin
}

/// Starts kanata and waits until it runs and the link is up.
fn running(app: &mut Frontend) {
    app.ui.start_kanata();
    app.state("kanata running and connected", |s| {
        !s.busy && s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });
    app.until("the start's outcome", |e| match e {
        Event::Started(result) => Some(result.is_ok()),
        _ => None,
    });
}

/// After a change of the settings while kanata runs: kanata was started again and the start worked.
fn restarted(app: &mut Frontend) {
    let outcome = app.until("the restart's outcome", |e| match e {
        Event::Started(result) => Some(result.clone()),
        _ => None,
    });
    assert!(outcome.is_ok(), "the restart failed: {outcome:?}");
}

#[test]
fn a_port_another_program_listens_on_is_refused() {
    let world = World::new(hold);
    let taken = TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let port = taken.local_addr().unwrap().port();

    let mut app = Frontend::start(&world);
    let default = app.until("the default port", |e| match e {
        Event::DefaultPort(port) => Some(*port),
        _ => None,
    });
    assert_ne!(default, port);
    app.until("the settings at start-up", settings_event);

    app.ui.set_port(Some(port));
    assert_eq!(
        app.until("the refusal", |e| match e {
            Event::SettingsRefused(refused) => Some(refused.clone()),
            _ => None,
        }),
        Refused::PortTaken(port)
    );
    assert_eq!(
        app.until("the settings as they were", settings_event),
        Settings::default()
    );
    assert!(!world.dirs().config.join("settings.toml").exists());

    drop(taken);
}

#[test]
fn a_new_port_rewrites_the_unit_and_restarts_kanata() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    running(&mut app);
    world.systemd.clear_calls();

    let port = free_port();
    app.ui.set_port(Some(port));
    assert_eq!(app.until("the new port", settings_event).port, Some(port));
    restarted(&mut app);
    assert!(
        unit_text(&world).contains(&format!("KANATA_GUI_PORT={port}\n")),
        "the unit: {}",
        unit_text(&world)
    );
    let calls = world.systemd.calls();
    assert!(
        calls.contains(&"user daemon-reload".to_owned()),
        "{calls:?}"
    );
    assert!(
        calls.contains(&format!("user restart {UNIT_NAME}")),
        "{calls:?}"
    );
    app.state("kanata running again", |s| {
        !s.busy && s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });
}

#[test]
fn a_new_kanata_program_rewrites_the_unit_and_restarts_kanata() {
    let world = World::new(hold);
    let program = Program::new();
    world.kanata.set_chosen(Some(Located::Found {
        path: program.0.clone(),
        version: "1.12.0".parse().unwrap(),
        tcp_server: true,
        bundled_problem: None,
    }));
    let mut app = Frontend::start(&world);
    running(&mut app);
    assert!(!unit_text(&world).contains(program.0.to_str().unwrap()));
    world.systemd.clear_calls();

    app.ui.choose_kanata(&program.0);
    assert_eq!(
        app.until("the chosen program", settings_event).kanata,
        Some(program.0.clone())
    );
    restarted(&mut app);
    assert!(
        unit_text(&world).contains(&format!("ExecStart={} ", program.0.display())),
        "the unit: {}",
        unit_text(&world)
    );
    let calls = world.systemd.calls();
    assert!(
        calls.contains(&format!("user restart {UNIT_NAME}")),
        "{calls:?}"
    );

    // back to the bundled one: kanata restarts again
    app.ui.use_bundled_kanata();
    assert_eq!(
        app.until("the bundled program", settings_event).kanata,
        None
    );
    restarted(&mut app);
    assert!(!unit_text(&world).contains(program.0.to_str().unwrap()));
}

#[test]
fn a_change_while_kanata_is_stopped_starts_nothing() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    app.until("the settings at start-up", settings_event);
    let port = free_port();
    app.ui.set_port(Some(port));
    assert_eq!(app.until("the new port", settings_event).port, Some(port));
    // a later command's answer comes after anything the change set off
    app.ui.check_again();
    app.until("the checks run again", |e| {
        matches!(e, Event::Checks(c) if !c.busy).then_some(())
    });
    assert!(
        !app.ui.seen().iter().any(|e| matches!(e, Event::Started(_))),
        "kanata was started"
    );
    let calls = world.systemd.calls();
    assert!(
        !calls
            .iter()
            .any(|c| c.ends_with(UNIT_NAME) && (c.contains(" start ") || c.contains(" restart "))),
        "{calls:?}"
    );
}

/// A kanata program of its own, in a directory removed when dropped; it passes `--check` as the world's does.
struct Program(PathBuf);

impl Program {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kanata-gui-program-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kanata");
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Self(path)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // why: a leftover temp directory is harmless
        fs::remove_dir_all(self.0.parent().unwrap_or(Path::new("/nonexistent"))).ok();
    }
}
