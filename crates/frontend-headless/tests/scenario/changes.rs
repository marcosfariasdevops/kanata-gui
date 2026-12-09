//! Changing a key, applying the change on trial and answering the countdown (#65, ADR 0012): Keep saves it, Revert and
//! the timer take it back, and the timer does so with the frontend gone.

use std::fs;

use kanata_gui_core::activate::DEFAULT_ACTIVE_FILE;
use kanata_gui_core::kbd;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::revert;
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Answered, Changes, Event, Order, QuitNote, Settings};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;

fn changes(app: &mut Frontend, what: &str, wanted: impl Fn(&Changes) -> bool) -> Changes {
    app.until(what, |e| match e {
        Event::Changes(c) if wanted(c) => Some(c.clone()),
        _ => None,
    })
}

fn answered(app: &mut Frontend) -> Answered {
    app.until("an answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    })
}

/// kanata runs the default preset; the key is changed and applied, and the countdown runs.
fn applied(world: &World) -> Frontend {
    let mut app = Frontend::start(world);
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");
    changes(&mut app, "an editable preset", |c| {
        c.editable && !c.unapplied
    });
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    let c = changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert!(c.offers_apply() && !c.offers_keep());
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "the apply works");
    let c = changes(&mut app, "the countdown", |c| c.revert_in.is_some());
    assert!(c.offers_keep() && !c.offers_apply());
    app
}

fn active(world: &World) -> String {
    fs::read_to_string(world.dirs().state.join(DEFAULT_ACTIVE_FILE)).unwrap()
}

fn default_config() -> String {
    kbd::generate(&Preset::new(LayoutId::Ansi)).unwrap()
}

#[test]
fn keep_saves_the_change_in_the_preset() {
    let world = World::new(hold);
    let mut app = applied(&world);
    assert_ne!(active(&world), default_config());

    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    changes(&mut app, "no countdown and no change", |c| {
        c.revert_in.is_none() && !c.unapplied
    });
    let Loaded::App(saved) = Store::open(&world.dirs().config)
        .unwrap()
        .load("default")
        .unwrap()
    else {
        panic!("the default preset is an app preset");
    };
    assert_eq!(saved.layers[0].keys.get(&KEY_CAPSLOCK), Some(&Action::NoOp));
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
}

#[test]
fn revert_takes_the_change_back_and_leaves_it_unapplied() {
    let world = World::new(hold);
    let mut app = applied(&world);

    app.ui.revert_changes();
    assert_eq!(answered(&mut app), Answered::Reverted);
    changes(&mut app, "the change unapplied again", |c| {
        c.revert_in.is_none() && c.unapplied
    });
    assert_eq!(active(&world), default_config());

    // Discard drops it; closing then asks nothing about changes
    app.ui.discard_changes();
    changes(&mut app, "no change", |c| !c.unapplied);
    app.ui.close_window();
    let order = app.until("the quit order", |e| match e {
        Event::Window(order @ (Order::Quit { .. } | Order::ConfirmQuit(_))) => Some(order.clone()),
        _ => None,
    });
    assert_ne!(order, Order::ConfirmQuit(QuitNote::UnappliedChanges));
}

#[test]
fn closing_with_unapplied_changes_asks_first() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    app.ui.start_kanata();
    changes(&mut app, "an editable preset", |c| c.editable);
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.close_window();
    app.until("the question", |e| match e {
        Event::Window(Order::ConfirmQuit(QuitNote::UnappliedChanges)) => Some(()),
        _ => None,
    });
}

#[test]
fn the_timer_reverts_the_change_after_the_frontend_quit() {
    let world = World::new(hold);
    let mut app = applied(&world);
    app.ui.choose_quit();
    app.until("the quit question", |e| match e {
        Event::Window(Order::ConfirmQuit(_)) => Some(()),
        _ => None,
    });
    app.ui.confirm_quit();
    app.until("the quit", |e| match e {
        Event::Window(Order::Quit { code: 0 }) => Some(()),
        _ => None,
    });
    drop(app);

    // no frontend is left; the user manager runs kanata-gui-ctl when the timer fires
    assert!(world.fire_revert());
    assert_eq!(active(&world), default_config());
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);

    // the next frontend finds the preset as it was, with nothing to answer
    let mut app = Frontend::start(&world);
    let c = changes(&mut app, "the changes", |_| true);
    assert_eq!((c.unapplied, c.revert_in), (false, None));
}

#[test]
fn a_record_whose_timer_was_lost_is_reverted_when_a_frontend_starts() {
    let world = World::new(hold);
    let app = applied(&world);
    drop(app);
    // a logout: the user manager stopped, and the timer with it, before it fired
    assert!(
        world
            .systemd
            .fire(kanata_gui_core::service::REVERT_TIMER)
            .is_some()
    );

    let mut app = Frontend::start(&world);
    assert_eq!(answered(&mut app), Answered::Reverted);
    assert_eq!(active(&world), default_config());
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
}

#[test]
fn keep_in_a_restarted_session_saves_what_runs() {
    let world = World::new(hold);
    let app = applied(&world);
    // the app quits, or is killed, in the middle of the countdown: the record and the timer stay
    drop(app);
    assert!(revert::read(&world.dirs().state).unwrap().is_some());
    assert_ne!(active(&world), default_config());
    let running = active(&world);

    let mut app = Frontend::start(&world);
    let c = changes(
        &mut app,
        "the countdown the first session left",
        Changes::offers_keep,
    );
    assert!(!c.offers_apply());
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    changes(&mut app, "no countdown and no change", |c| {
        c.revert_in.is_none() && !c.unapplied
    });

    // the stored preset is what runs
    let Loaded::App(saved) = Store::open(&world.dirs().config)
        .unwrap()
        .load("default")
        .unwrap()
    else {
        panic!("the default preset is an app preset");
    };
    assert_eq!(saved.layers[0].keys.get(&KEY_CAPSLOCK), Some(&Action::NoOp));
    assert_eq!(kbd::generate(&saved).unwrap(), running);
    assert_eq!(active(&world), running);
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
    assert!(
        world
            .systemd
            .fire(kanata_gui_core::service::REVERT_TIMER)
            .is_none()
    );
}

#[test]
fn revert_in_a_restarted_session_restores_the_previous_preset() {
    let world = World::new(hold);
    let app = applied(&world);
    drop(app);

    let mut app = Frontend::start(&world);
    changes(
        &mut app,
        "the countdown the first session left",
        Changes::offers_keep,
    );
    app.ui.revert_changes();
    assert_eq!(answered(&mut app), Answered::Reverted);
    assert_eq!(active(&world), default_config());
    let Loaded::App(stored) = Store::open(&world.dirs().config)
        .unwrap()
        .load("default")
        .unwrap()
    else {
        panic!("the default preset is an app preset");
    };
    assert_eq!(stored.layers[0].keys.get(&KEY_CAPSLOCK), None);
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
}
