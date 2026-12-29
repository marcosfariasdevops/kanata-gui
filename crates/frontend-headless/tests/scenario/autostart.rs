//! Start at login, start with the tray only and close to the tray (#26,
//! [ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)): the autostart seam and the tray are the fakes of the world,
//! which record the calls and raise the answers a desktop would.

use kanata_gui_core::text::Message;
use kanata_gui_headless::Headless;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{AutostartState, Event, LoginUnit, Order, Start, TrayEvent};

use crate::common::Frontend;

/// The state of the app's start at login, once it is told.
fn autostart(app: &mut Frontend, what: &str, wanted: impl Fn(&AutostartState) -> bool) {
    app.until(what, |e| match e {
        Event::Autostart(state) if wanted(state) => Some(()),
        _ => None,
    });
}

/// A frontend started as the flags `start` say.
fn started(world: &World, start: Start) -> Frontend {
    let mut parts = world.parts();
    parts.start = start;
    Frontend {
        ui: Headless::start(parts),
    }
}

fn unit_at_login(app: &mut Frontend, what: &str, wanted: impl Fn(&LoginUnit) -> bool) -> LoginUnit {
    app.until(what, |e| match e {
        Event::UnitAtLogin(unit) if wanted(unit) => Some(unit.clone()),
        _ => None,
    })
}

#[test]
fn start_at_login_is_set_with_the_command_that_carries_the_autostart_flag() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    autostart(&mut app, "the state at start-up", |s| {
        *s == AutostartState::Disabled
    });

    app.ui.set_autostart(true);
    autostart(&mut app, "it on", |s| *s == AutostartState::Enabled);
    let calls = world.autostart.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0);
    assert_eq!(calls[0].1.argv(), ["kanata-gui-fake", "--autostart"]);

    app.ui.set_autostart(false);
    autostart(&mut app, "it off", |s| *s == AutostartState::Disabled);
    assert!(!world.autostart.calls()[1].0);
}

#[test]
fn a_start_the_desktop_has_not_answered_shows_pending_and_then_its_answer() {
    let world = World::new(hold);
    world.autostart.hold_answers();
    let mut app = Frontend::start(&world);
    autostart(&mut app, "the state at start-up", |s| {
        *s == AutostartState::Disabled
    });

    app.ui.set_autostart(true);
    autostart(&mut app, "pending", |s| *s == AutostartState::Pending);
    world.autostart.answer(AutostartState::Enabled);
    autostart(&mut app, "the answer", |s| *s == AutostartState::Enabled);

    // a refusal comes with its reason
    app.ui.set_autostart(false);
    autostart(&mut app, "pending again", |s| *s == AutostartState::Pending);
    world.autostart.answer(AutostartState::Failed {
        was: false,
        why: Message::AutostartRefused,
    });
    autostart(&mut app, "the refusal", |s| {
        *s == AutostartState::Failed {
            was: false,
            why: Message::AutostartRefused,
        }
    });
}

#[test]
fn a_desktop_that_cannot_start_apps_says_so() {
    let world = World::new(hold);
    world
        .autostart
        .preset(AutostartState::Unavailable(Message::AutostartNoPortal));
    let mut app = Frontend::start(&world);
    autostart(&mut app, "unavailable", |s| {
        *s == AutostartState::Unavailable(Message::AutostartNoPortal)
    });
}

#[test]
fn kanata_at_login_is_independent_of_the_apps_and_needs_no_start_first() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    let at_start = unit_at_login(&mut app, "the state at start-up", |_| true);
    assert_eq!(
        at_start,
        LoginUnit {
            enabled: false,
            note: None
        }
    );

    // kanata never ran from the app: the config the unit needs is written as a start writes it, and nothing starts
    let config = world
        .dirs()
        .state
        .join(kanata_gui_core::activate::DEFAULT_ACTIVE_FILE);
    assert!(!config.exists());
    app.ui.set_kanata_at_login(true);
    let enabled = unit_at_login(&mut app, "the unit enabled", |u| u.enabled);
    assert_eq!(enabled.note, None);
    assert!(config.is_file());

    app.ui.set_kanata_at_login(false);
    unit_at_login(&mut app, "the unit disabled", |u| !u.enabled);
    // the app's own start at login was never touched
    assert_eq!(world.autostart.calls(), Vec::new());
}

#[test]
fn an_autostarted_run_with_a_tray_host_keeps_its_window_hidden() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = started(
        &world,
        Start {
            autostart: true,
            minimized: false,
        },
    );
    app.until("the end of the start-up", |e| {
        matches!(e, Event::Installation(_)).then_some(())
    });
    assert!(!app.ui.window().shown);
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::Window(Order::Show))),
        "{:#?}",
        app.ui.seen()
    );
    // the tray is the app: it shows kanata's state
    assert!(world.tray.last().is_some());
}

#[test]
fn a_hidden_run_shows_its_window_when_the_tray_host_goes() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = started(
        &world,
        Start {
            autostart: true,
            minimized: false,
        },
    );
    app.until("the end of the start-up", |e| {
        matches!(e, Event::Installation(_)).then_some(())
    });
    assert!(!app.ui.window().shown);

    // nothing would show the app any more
    world.tray.set_available(false);
    app.until("the window", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    assert!(app.ui.window().shown);
}

#[test]
fn a_run_whose_tray_host_registers_late_tells_its_start_up_first_and_stays_hidden() {
    let world = World::new(hold);
    let mut app = started(
        &world,
        Start {
            autostart: true,
            minimized: false,
        },
    );
    // the start-up is told whole while the tray is waited for
    app.until("the end of the start-up", |e| {
        matches!(e, Event::Installation(_)).then_some(())
    });
    world.tray.set_available(true);
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert!(!app.ui.window().shown);
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::Window(Order::Show))),
        "{:#?}",
        app.ui.seen()
    );
}

#[test]
fn a_minimized_run_keeps_its_window_hidden_as_an_autostarted_one_does() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = started(
        &world,
        Start {
            autostart: false,
            minimized: true,
        },
    );
    app.until("the end of the start-up", |e| {
        matches!(e, Event::Installation(_)).then_some(())
    });
    assert!(!app.ui.window().shown);
}

#[test]
fn without_a_tray_host_a_minimized_or_autostarted_run_shows_its_window() {
    for start in [
        Start {
            autostart: true,
            minimized: false,
        },
        Start {
            autostart: false,
            minimized: true,
        },
    ] {
        // the fake world's tray has no host until a test says so
        let world = World::new(hold);
        let mut app = started(&world, start);
        app.until("the window", |e| {
            matches!(e, Event::Window(Order::Show)).then_some(())
        });
        assert!(app.ui.window().shown, "{start:?}");
    }
}

#[test]
fn a_plain_launch_shows_its_window_even_with_a_tray_host() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = started(&world, Start::default());
    app.until("the window", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    assert!(app.ui.window().shown);
}

#[test]
fn closing_the_window_keeps_the_app_in_the_tray_while_a_tray_host_exists() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = Frontend::start(&world);
    app.until("the window", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });

    app.ui.close_window();
    app.until("the window hiding", |e| {
        matches!(e, Event::Window(Order::Hide)).then_some(())
    });
    assert!(!app.ui.window().shown);
    assert_eq!(app.ui.window().exit, None);

    // the tray's Open brings it back, and its Quit ends the app
    world.tray.click(TrayEvent::Open);
    app.until("the window raised", |e| {
        matches!(e, Event::Window(Order::Raise(_))).then_some(())
    });
    assert!(app.ui.window().shown);
    world.tray.click(TrayEvent::Quit);
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { .. })).then_some(())
    });
}

#[test]
fn closing_the_window_quits_when_the_tray_host_is_gone() {
    let world = World::new(hold);
    world.tray.set_available(true);
    let mut app = Frontend::start(&world);
    app.until("the window", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });

    // the host went away: nothing would show the app any more
    world.tray.set_available(false);
    app.ui.close_window();
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { .. })).then_some(())
    });
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::Window(Order::Hide)))
    );
}
