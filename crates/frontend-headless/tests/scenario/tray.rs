//! The tray (#25): what the session shows for a stopped, a running and a failed kanata, what a click on the item does, and
//! which presets it offers ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md),
//! [ADR 0022](../../../../docs/adr/0022-kept-presets.md)). The tray is the fake of the world: it records what the session
//! shows and raises the clicks a user would.

use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::service::fake::props;
use kanata_gui_core::service::{Scope, UNIT_NAME};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::Message;
use kanata_gui_core::tray::{Entry, Icon, State};
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Answered, Event, Order, PresetRefusal, Settings, TrayEvent};

use crate::common::{Frontend, WAIT};

const KEY_CAPSLOCK: u16 = 58;

/// A store with the default preset and `work`, which remaps a key.
fn two(world: &World) {
    let store = Store::open(&world.dirs().config).unwrap();
    store.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    let mut work = Preset::new(LayoutId::Ansi);
    work.layers[0].keys.insert(KEY_CAPSLOCK, Action::NoOp);
    store.save("work", &work).unwrap();
}

/// The tray's state once `wanted` holds of the one shown last; fails the step after [`WAIT`].
fn shown(world: &World, what: &str, wanted: impl Fn(&State) -> bool) -> State {
    let end = Instant::now() + WAIT;
    loop {
        if let Some(state) = world.tray.last().filter(|state| wanted(state)) {
            return state;
        }
        assert!(
            Instant::now() < end,
            "no {what} within {WAIT:?}; shown: {:#?}",
            world.tray.shown()
        );
        sleep(Duration::from_millis(10));
    }
}

fn presets(state: &State) -> Vec<(&str, bool)> {
    state
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Preset { name, checked, .. } => Some((name.as_str(), *checked)),
            _ => None,
        })
        .collect()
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

#[test]
fn the_tray_follows_kanata_from_stopped_to_running_and_back() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    let off = shown(&world, "the off icon", |s| s.icon == Icon::Off);
    assert!(!off.attention);
    assert_eq!(off.description, Message::UnitStopped);

    world.tray.click(TrayEvent::Toggle);
    let on = shown(&world, "the on icon", |s| s.icon == Icon::On);
    assert!(!on.attention);
    // once the start ended, the tooltip names the preset and the layer and the toggle is offered again
    let on = shown(&world, "the preset and the layer", |s| {
        s.description
            == Message::TrayTooltip {
                preset: "default".to_owned(),
                layer: "base".to_owned(),
            }
            && s.entries.first()
                == Some(&Entry::Toggle {
                    checked: true,
                    enabled: true,
                })
    });
    assert_eq!(presets(&on), vec![("default", true)]);

    world.tray.click(TrayEvent::Toggle);
    shown(&world, "the off icon again", |s| s.icon == Icon::Off);
    app.until("the stop", |e| match e {
        Event::Stopped(r) => Some(r.is_ok()),
        _ => None,
    });
}

#[test]
fn a_failed_kanata_shows_the_failed_icon_and_asks_for_attention() {
    let world = World::new(hold);
    world.systemd.add(
        Scope::User,
        UNIT_NAME,
        props("failed", "failed", "start-limit-hit", 0, "enabled", ""),
    );
    let _app = Frontend::start(&world);
    let failed = shown(&world, "the failed icon", |s| s.icon == Icon::Failed);
    assert!(failed.attention);
    assert_eq!(failed.description, Message::UnitFailed);
}

#[test]
fn open_and_a_click_show_the_window_and_quit_quits() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    shown(&world, "the tray", |_| true);

    for event in [TrayEvent::Open, TrayEvent::Activate] {
        world.tray.click(event);
        let order = app.until("the window raised", |e| match e {
            Event::Window(order @ Order::Raise(_)) => Some(order.clone()),
            _ => None,
        });
        assert_eq!(order, Order::Raise(None));
    }

    world.tray.click(TrayEvent::Quit);
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { code: 0 })).then_some(())
    });
}

#[test]
fn only_the_presets_that_were_kept_are_run_from_the_tray_and_with_no_question() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);

    // started on default: it is offered, work was never kept
    let state = shown(&world, "the running tray", |s| s.icon == Icon::On);
    assert_eq!(presets(&state), vec![("default", true)]);
    world
        .tray
        .click(TrayEvent::Preset(InstanceId::Default, "work".to_owned()));
    let refused = app.until("a refusal", |e| match e {
        Event::PresetRefused(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(refused, PresetRefusal::NotKept("work".to_owned()));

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
    let state = shown(&world, "both offered", |s| presets(s).len() == 2);
    assert_eq!(presets(&state), vec![("default", false), ("work", true)]);
    let remembered = fs::read_to_string(world.dirs().state.join("state.toml")).unwrap();
    assert!(
        remembered.contains("work") && remembered.contains("default"),
        "{remembered}"
    );

    // from the tray the switch is kept at once: nobody answers a countdown
    let before = app.ui.seen().len();
    world
        .tray
        .click(TrayEvent::Preset(InstanceId::Default, "default".to_owned()));
    app.until("the switch from the tray", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    app.until("the keep that follows it", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    // once it ended, both are offered again
    shown(&world, "default active and offered", |s| {
        presets(s) == vec![("default", true), ("work", false)]
            && s.entries.iter().all(|entry| match entry {
                Entry::Preset { enabled, .. } => *enabled,
                _ => true,
            })
    });
    // the window was never offered a countdown for it
    let offered = app.ui.seen()[before..]
        .iter()
        .any(|e| matches!(e, Event::Changes(c) if c.offers_keep()));
    assert!(
        !offered,
        "the countdown of a switch from the tray was published"
    );
}

#[test]
fn the_item_is_taken_off_the_panel_when_the_session_ends() {
    let world = World::new(hold);
    let app = Frontend::start(&world);
    shown(&world, "the tray", |_| true);
    assert_eq!(world.tray.hidden(), 0);
    drop(app);
    assert_eq!(world.tray.hidden(), 1);
}
