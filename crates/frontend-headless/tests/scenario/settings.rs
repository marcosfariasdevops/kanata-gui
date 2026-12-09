//! The settings as a user sees them: a change outlives the app, and a file the app cannot trust is reported and left
//! as it was.

use std::fs;

use kanata_gui_core::layout::LayoutId;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Problem, Settings};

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
    let text = "version = 2\nport = 22000\n";
    fs::write(&file, text).unwrap();

    let mut app = Frontend::start(&world);
    let problem = app.until("the problem", |e| match e {
        Event::SettingsProblem(problem) => Some(problem.clone()),
        _ => None,
    });
    assert!(matches!(&problem, Problem::Newer { path, found: 2, .. } if *path == file));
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
