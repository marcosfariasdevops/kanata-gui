//! The global shortcuts (#27): they are registered with the desktop at start-up, and a press turns kanata on or off or moves to
//! the next or the previous preset the way the tray does ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md),
//! [ADR 0022](../../../../docs/adr/0022-kept-presets.md)). The shortcuts are the fake of the world: it records the
//! registration and raises the presses a user would.

use std::thread::sleep;
use std::time::Duration;

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Answered, Event, Settings, ShortcutAction, ShortcutsState};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;

/// A store with the default preset and `work`, which remaps a key.
fn two(world: &World) {
    let store = Store::open(&world.dirs().config).unwrap();
    store.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    let mut work = Preset::new(LayoutId::Ansi);
    work.layers[0].keys.insert(KEY_CAPSLOCK, Action::NoOp);
    store.save("work", &work).unwrap();
}

/// kanata runs the default preset, on ANSI.
fn running(world: &World) -> Frontend {
    let mut app = Frontend::start(world);
    app.until("an editable preset", |e| match e {
        Event::Changes(c) if c.editable => Some(()),
        _ => None,
    });
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    app
}

fn shortcuts(app: &mut Frontend, what: &str, wanted: impl Fn(&ShortcutsState) -> bool) {
    app.until(what, |e| match e {
        Event::Shortcuts(state) if wanted(state) => Some(()),
        _ => None,
    });
}

#[test]
fn the_three_actions_are_registered_at_start_and_the_state_reaches_the_frontend() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    shortcuts(
        &mut app,
        "the shortcuts registered",
        |s| matches!(s, ShortcutsState::Bound(actions) if actions.len() == 3),
    );
    assert_eq!(world.shortcuts.calls(), vec![ShortcutAction::ALL.to_vec()]);

    // the user assigns one in the desktop's settings
    let assigned = ShortcutsState::Bound(vec![
        (ShortcutAction::Toggle, "Ctrl+Alt+K".to_owned()),
        (ShortcutAction::NextPreset, String::new()),
        (ShortcutAction::PreviousPreset, String::new()),
    ]);
    world.shortcuts.change(assigned.clone());
    shortcuts(&mut app, "the assignment", |s| *s == assigned);
}

#[test]
fn a_desktop_with_no_portal_says_so() {
    let world = World::new(hold);
    world
        .shortcuts
        .preset(ShortcutsState::Unavailable(Message::ShortcutsNoPortal));
    let mut app = Frontend::start(&world);
    shortcuts(&mut app, "no shortcuts", |s| {
        *s == ShortcutsState::Unavailable(Message::ShortcutsNoPortal)
    });
}

#[test]
fn the_toggle_shortcut_starts_and_stops_kanata() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    app.until("an editable preset", |e| match e {
        Event::Changes(c) if c.editable => Some(()),
        _ => None,
    });
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });

    world.shortcuts.press(ShortcutAction::Toggle);
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    world.shortcuts.press(ShortcutAction::Toggle);
    app.until("the stop", |e| match e {
        Event::Stopped(r) => Some(r.is_ok()),
        _ => None,
    });
}

#[test]
fn next_and_previous_go_through_the_kept_presets_with_no_countdown() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);

    // work was never kept: there is no other preset to go to
    world.shortcuts.press(ShortcutAction::NextPreset);
    sleep(Duration::from_millis(300));
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::Applied(_) | Event::PresetRefused(_))),
        "a switch to a preset never kept"
    );

    // the window switches to work on trial, and Keep keeps it
    app.ui.switch_preset("work");
    app.until("the switch", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("keep", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });

    // work is the last of the two: next wraps around to default, and with no countdown
    let before = app.ui.seen().len();
    world.shortcuts.press(ShortcutAction::NextPreset);
    app.until("the switch to default", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    app.until("the keep that follows it", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    assert!(
        !app.ui.seen()[before..]
            .iter()
            .any(|e| matches!(e, Event::Changes(c) if c.offers_keep())),
        "the countdown of a switch from a shortcut was published"
    );

    // default is the first: previous wraps around to work
    world.shortcuts.press(ShortcutAction::PreviousPreset);
    app.until("the switch back to work", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    app.until("the keep that follows it", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
}

#[test]
fn a_press_while_a_change_is_on_trial_is_dropped_quietly() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    app.ui.switch_preset("work");
    app.until("the switch", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });

    // a held key presses again and again while the countdown runs: nothing is refused to the window, nothing switches
    let before = app.ui.seen().len();
    for _ in 0..5 {
        world.shortcuts.press(ShortcutAction::NextPreset);
        world.shortcuts.press(ShortcutAction::PreviousPreset);
    }
    sleep(Duration::from_millis(300));
    assert!(
        !app.ui.seen()[before..]
            .iter()
            .any(|e| matches!(e, Event::PresetRefused(_) | Event::Applied(_))),
        "a press during the trial reached the window or switched"
    );
    app.ui.keep_changes();
    app.until("keep", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
}
