//! The first-run checks as a user meets them (#15): each one fails, says what is missing and is fixed from the page.

use std::fs;

use kanata_gui_core::conflict::Process;
use kanata_gui_core::kanata::locate::{BundledProblem, Located};
use kanata_gui_core::service::Scope;
use kanata_gui_core::service::fake::props;
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_core::text::Message;
use kanata_gui_core::xkb::Names;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Checks, Event, Found, LayoutId, Order, Settings, Source, UinputAccess};

use crate::common::Frontend;

/// The next checks `wanted` accepts.
fn checks(app: &mut Frontend, what: &str, wanted: impl Fn(&Checks) -> bool) -> Checks {
    app.until(what, |e| match e {
        Event::Checks(c) if wanted(c) => Some((**c).clone()),
        _ => None,
    })
}

fn first(app: &mut Frontend) -> Checks {
    checks(app, "the first checks", |_| true)
}

/// A world where every check passes but the layout, which is guessed until picked.
fn world() -> World {
    let world = World::new(hold);
    world.layout.set(Some(Found {
        source: Source::Kde,
        names: Names::new("de", ""),
    }));
    world
}

#[test]
fn the_checks_come_before_the_window_shows_and_the_layout_is_picked_from_a_guess() {
    let world = world();
    let mut app = Frontend::start(&world);
    let checks_first = first(&mut app);
    assert!(
        !app.ui.window().shown,
        "the frontend knows whether its main page waits before it shows"
    );
    assert!(checks_first.kanata.passed());
    assert_eq!(checks_first.access_message(), Message::CheckAccessReady);
    assert_eq!(checks_first.others_message(), Some(Message::CheckNoOthers));
    assert_eq!(checks_first.layout.chosen, None);
    assert_eq!(checks_first.layout.guess, LayoutId::Iso);
    assert!(!checks_first.passed());
    app.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });

    app.ui.pick_layout(LayoutId::IsoTkl);
    let settings = app.until("the settings", |e| match e {
        Event::Settings(s) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(settings.layout, Some(LayoutId::IsoTkl));
    let after = checks(&mut app, "the picked layout", |c| c.layout.passed());
    assert_eq!(after.layout.current(), LayoutId::IsoTkl);
    assert!(after.passed());
}

#[test]
fn a_chosen_kanata_too_old_offers_the_bundled_one() {
    let world = world();
    world.kanata.set_chosen(Some(Located::TooOld {
        path: "/opt/kanata".into(),
        version: "1.6.0".parse().unwrap(),
        minimum: "1.12.0".parse().unwrap(),
    }));
    let mut app = Frontend::start(&world);
    first(&mut app);
    app.ui.change_settings(Settings {
        kanata: Some("/opt/kanata".into()),
        layout: Some(LayoutId::Iso),
        ..Settings::default()
    });
    let too_old = checks(&mut app, "the chosen kanata refused", |c| {
        !c.busy && !c.kanata.passed()
    });
    assert!(too_old.kanata.offers_bundled());
    assert!(matches!(
        too_old.kanata_message(),
        Message::KanataTooOld { .. }
    ));

    app.ui.use_bundled_kanata();
    let bundled = checks(&mut app, "the bundled kanata", |c| {
        !c.busy && c.kanata.passed()
    });
    assert!(bundled.passed());
}

#[test]
fn a_broken_bundled_kanata_is_a_broken_installation() {
    let world = world();
    world
        .kanata
        .set_bundled(Some(Located::BrokenInstall(BundledProblem::Missing {
            path: "/usr/libexec/kanata-gui/kanata".into(),
        })));
    let mut app = Frontend::start(&world);
    let checks = first(&mut app);
    assert!(!checks.kanata.passed());
    assert!(!checks.kanata.offers_bundled());
    assert!(matches!(
        checks.kanata_message(),
        Message::BundledMissing { .. }
    ));
}

#[test]
fn groups_set_but_not_active_wait_for_a_new_login() {
    let world = world();
    world.access.set(UinputAccess::NeedsRelogin {
        group: "uinput".into(),
    });
    let mut app = Frontend::start(&world);
    let checks = first(&mut app);
    assert_eq!(checks.access_message(), Message::AccessNeedsRelogin);
    assert!(!checks.access.offers_setup());
    assert!(!checks.passed());
}

#[test]
fn a_user_who_is_not_a_member_sets_the_access_up_from_the_checks() {
    let world = world();
    world.access.set(UinputAccess::NotMember);
    let mut app = Frontend::start(&world);
    let before = first(&mut app);
    assert!(before.access.offers_setup());
    app.ui.set_up_access();
    let after = checks(&mut app, "the access after the setup", |c| {
        matches!(c.access.uinput, UinputAccess::NeedsRelogin { .. }) && !c.access.busy
    });
    assert_eq!(after.access_message(), Message::AccessNeedsRelogin);
}

#[test]
fn another_kanata_in_a_user_unit_is_stopped_and_disabled_from_the_page() {
    let world = world();
    world.systemd.add(
        Scope::User,
        "kanata.service",
        props(
            "active",
            "running",
            "success",
            77,
            "enabled",
            "{ path=/usr/bin/kanata ; argv[]=/usr/bin/kanata -c k.kbd ; ignore_errors=no }",
        ),
    );
    let mut app = Frontend::start(&world);
    let before = first(&mut app);
    assert_eq!(before.others.found.len(), 1);
    assert_eq!(
        before.others.found[0].stop_unit.as_deref(),
        Some("kanata.service")
    );
    assert_eq!(before.others_message(), None);

    app.ui.stop_other_kanata("kanata.service");
    let after = checks(&mut app, "no other kanata", |c| {
        !c.busy && c.others.found.is_empty()
    });
    assert_eq!(after.stop_failed, None);
    let calls = world.systemd.calls();
    assert!(
        calls.iter().any(|c| c.ends_with("stop kanata.service")),
        "{calls:?}"
    );
    assert!(
        calls.iter().any(|c| c.ends_with("disable kanata.service")),
        "{calls:?}"
    );
}

#[test]
fn a_system_unit_or_a_root_process_gets_an_explanation_and_the_command() {
    let world = world();
    world.systemd.add(
        Scope::System,
        "kanata.service",
        props(
            "active",
            "running",
            "success",
            88,
            "enabled",
            "{ path=/usr/local/bin/kanata ; argv[]=/usr/local/bin/kanata ; ignore_errors=no }",
        ),
    );
    world.processes.set(vec![Process {
        pid: 99,
        comm: "kanata".into(),
        uid: Some(0),
        ..Process::default()
    }]);
    let mut app = Frontend::start(&world);
    let checks = first(&mut app);
    assert_eq!(checks.others.found.len(), 2);
    for other in &checks.others.found {
        assert_eq!(other.stop_unit, None);
        assert!(
            other
                .command
                .as_deref()
                .is_some_and(|c| c.starts_with("sudo "))
        );
    }
    assert!(matches!(
        checks.others.found[0].message,
        Message::ConflictSystemUnit { .. }
    ));
    assert!(matches!(
        checks.others.found[1].message,
        Message::ConflictProcessRoot { pid: 99 }
    ));
}

#[test]
fn kanatas_own_config_is_noticed_when_the_checks_run_again() {
    let world = world();
    let mut app = Frontend::start(&world);
    assert_eq!(first(&mut app).config_message(), None);
    let dir = world.dirs().kanata_config;
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("kanata.kbd"), "(defsrc)").unwrap();
    app.ui.check_again();
    let again = checks(&mut app, "the config noticed", |c| c.config.is_some());
    assert_eq!(again.config, Some(dir.join("kanata.kbd")));
}

/// The first-run page offers kanata's own config, which is made a text preset as it is (#66); the page says no more than
/// the config's path, and a name another preset has is not asked here.
#[test]
fn the_config_noticed_on_the_first_run_imports_as_a_text_preset() {
    let world = world();
    let dir = world.dirs().kanata_config;
    fs::create_dir_all(&dir).unwrap();
    let text = "(defsrc caps)\n(deflayer base esc)\n";
    fs::write(dir.join("kanata.kbd"), text).unwrap();
    let mut app = Frontend::start(&world);
    let found = first(&mut app).config.unwrap();
    assert_eq!(found, dir.join("kanata.kbd"));
    app.ui.import_preset(&found);
    let name = app.until("the import", |e| match e {
        Event::PresetImported(name) => Some(name.clone()),
        _ => None,
    });
    assert_eq!(name, "kanata");
    assert_eq!(
        Store::open(&world.dirs().config)
            .unwrap()
            .load("kanata")
            .unwrap(),
        Loaded::Text(text.to_owned())
    );
    // the file is left as it was
    assert_eq!(fs::read_to_string(&found).unwrap(), text);
}

#[test]
fn a_stop_that_fails_says_why_and_the_page_is_not_left_busy() {
    let world = world();
    world.systemd.add(
        Scope::User,
        "kanata.service",
        props(
            "active",
            "running",
            "success",
            77,
            "enabled",
            "{ path=/usr/bin/kanata ; argv[]=/usr/bin/kanata ; ignore_errors=no }",
        ),
    );
    let mut app = Frontend::start(&world);
    first(&mut app);
    // a unit the checks did not offer is not touched
    app.ui.stop_other_kanata("other.service");
    world.systemd.set_unreachable(true);
    app.ui.stop_other_kanata("kanata.service");
    let after = checks(&mut app, "the failed stop", |c| {
        !c.busy && c.stop_failed.is_some()
    });
    assert!(matches!(
        after.stop_failed,
        Some(Message::CheckStopFailed { ref unit, .. }) if unit == "kanata.service"
    ));
    // systemd out of reach: nothing found, and the page says it could not look everywhere
    assert_eq!(after.others_message(), Some(Message::CheckOthersPartial));
    assert!(
        !world
            .systemd
            .calls()
            .iter()
            .any(|c| c.contains("other.service"))
    );
}
