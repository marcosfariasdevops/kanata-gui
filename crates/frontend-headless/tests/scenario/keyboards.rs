//! A preset per keyboard (#45, [ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md)): a claimed keyboard runs
//! a kanata of its own on a preset of its own, a switch of that preset touches no other kanata, one keyboard is never
//! claimed twice, and a release gives the keyboard back to the default kanata.

use std::fs;

use kanata_gui_core::activate::{DEFAULT_ACTIVE_FILE, active_file};
use kanata_gui_core::kbd::{self, Devices};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::service::fake::FakeSystemd;
use kanata_gui_core::service::{Scope, Systemd};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{
    Answered, Event, InstanceId, KeyboardClaims, OwnKanata, Refused, Settings,
};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;
/// One of the fake machine's two keyboards.
const K2: &str = "Keychron K2";

fn claims(
    app: &mut Frontend,
    what: &str,
    wanted: impl Fn(&KeyboardClaims) -> bool,
) -> KeyboardClaims {
    app.until(what, |e| match e {
        Event::Keyboards(k) if wanted(k) => Some((**k).clone()),
        _ => None,
    })
}

fn own<'a>(claims: &'a KeyboardClaims, name: &str) -> Option<&'a OwnKanata> {
    claims
        .rows
        .iter()
        .find(|row| row.name == name)
        .and_then(|row| row.own.as_ref())
}

fn applied(app: &mut Frontend) -> bool {
    app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    })
}

fn answered(app: &mut Frontend) -> Answered {
    app.until("an answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    })
}

/// kanata runs the default preset, and the keyboard K2 runs a kanata of its own.
fn claimed(world: &World) -> (Frontend, Preset, OwnKanata) {
    let (mut app, work) = running(world);
    claims(&mut app, "the keyboards", |k| {
        k.readable && k.rows.iter().any(|row| row.name == K2)
    });
    app.ui.claim_keyboard(K2, true);
    let view = claims(&mut app, "the keyboard's own kanata", |k| {
        !k.busy && own(k, K2).is_some_and(|o| o.running)
    });
    let k2 = own(&view, K2).cloned().unwrap();
    (app, work, k2)
}

/// Whether the fake systemd was asked `call`, as `user <verb> <unit>`.
fn asked(systemd: &FakeSystemd, call: &str) -> bool {
    systemd.calls().iter().any(|c| c == call)
}

fn settings_refused(app: &mut Frontend) -> Refused {
    app.until("a refused setting", |e| match e {
        Event::SettingsRefused(why) => Some(why.clone()),
        _ => None,
    })
}

fn refused(app: &mut Frontend) -> Message {
    app.until("a refusal", |e| match e {
        Event::KeyboardRefused(why) => Some(why.clone()),
        _ => None,
    })
}

/// kanata runs the default preset, on a store with it and `work`, which remaps a key.
fn running(world: &World) -> (Frontend, Preset) {
    let store = Store::open(&world.dirs().config).unwrap();
    store.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    let mut work = Preset::new(LayoutId::Ansi);
    work.layers[0].keys.insert(KEY_CAPSLOCK, Action::NoOp);
    store.save("work", &work).unwrap();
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
    (app, work)
}

#[test]
fn two_kanatas_run_two_presets_and_a_switch_of_one_leaves_the_other() {
    let world = World::new(hold);
    let (mut app, work) = running(&world);
    let state = world.dirs().state;
    let view = claims(&mut app, "the keyboards", |k| {
        k.readable && k.rows.iter().any(|row| row.name == K2)
    });
    assert!(own(&view, K2).is_none());

    // the claim: the default kanata leaves the keyboard, and the keyboard's own runs the default's preset on it
    app.ui.claim_keyboard(K2, true);
    let view = claims(&mut app, "the keyboard's own kanata", |k| {
        !k.busy && own(k, K2).is_some_and(|o| o.running)
    });
    let k2 = own(&view, K2).cloned().unwrap();
    assert_eq!(k2.instance, InstanceId::Keyboard(1));
    let default_text = fs::read_to_string(state.join(DEFAULT_ACTIVE_FILE)).unwrap();
    assert!(
        default_text.contains("  linux-dev-names-exclude (\"Keychron K2\")\n"),
        "{default_text}"
    );
    let own_file = state.join(active_file(k2.instance));
    let own_text = fs::read_to_string(&own_file).unwrap();
    assert!(
        own_text.contains("  linux-dev-names-include (\"Keychron K2\")\n"),
        "{own_text}"
    );
    assert!(
        world
            .dirs()
            .units
            .join("kanata-gui-kanata@1.service.d/port.conf")
            .is_file()
    );

    // a switch of the keyboard's preset shows its kanata and runs on it alone, on trial; Keep keeps it
    world.systemd.clear_calls();
    app.ui.switch_keyboard_preset(k2.instance, "work");
    app.state("the keyboard's kanata shown", |s| s.shown == k2.instance);
    assert!(applied(&mut app), "the switch runs");
    // the keyboard runs work from the apply on; Keep keeps it
    claims(&mut app, "the keyboard on work", |k| {
        !k.busy && own(k, K2).is_some_and(|o| o.preset.as_deref() == Some("work"))
    });
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    let calls = world.systemd.calls();
    assert!(
        calls
            .iter()
            .all(|c| !c.contains("kanata-gui-kanata@default")),
        "{calls:?}"
    );
    assert_eq!(
        fs::read_to_string(state.join(DEFAULT_ACTIVE_FILE)).unwrap(),
        default_text
    );
    assert_eq!(
        fs::read_to_string(&own_file).unwrap(),
        kbd::generate_for(
            &work,
            &Devices::Keyboard {
                name: K2.to_owned()
            }
        )
        .unwrap()
    );

    // one keyboard is never claimed twice
    app.ui.claim_keyboard(K2, true);
    assert_eq!(
        refused(&mut app),
        Message::ClaimTwice {
            name: K2.to_owned()
        }
    );

    // the release gives the keyboard back to the default kanata
    app.ui.claim_keyboard(K2, false);
    claims(&mut app, "the release", |k| !k.busy && own(k, K2).is_none());
    assert!(!own_file.exists());
    let default_text = fs::read_to_string(state.join(DEFAULT_ACTIVE_FILE)).unwrap();
    assert!(!default_text.contains("Keychron K2"), "{default_text}");
    assert!(
        !world
            .dirs()
            .units
            .join("kanata-gui-kanata@1.service.d")
            .exists()
    );
}

/// A text preset cannot leave a keyboard to another kanata: the claim is refused and nothing is written.
#[test]
fn a_claim_is_refused_while_the_default_kanata_runs_a_text_preset() {
    let world = World::new(hold);
    let store = Store::open(&world.dirs().config).unwrap();
    store
        .save_text("text", "(defsrc a)\n(deflayer base b)\n")
        .unwrap();
    fs::create_dir_all(world.dirs().state).unwrap();
    fs::write(
        world.dirs().state.join("state.toml"),
        "version = 1\nactive_preset = \"text\"\n",
    )
    .unwrap();
    let mut app = Frontend::start(&world);
    claims(&mut app, "the keyboards", |k| {
        k.rows.iter().any(|row| row.name == K2)
    });
    app.ui.claim_keyboard(K2, true);
    assert_eq!(refused(&mut app), Message::ClaimTextPreset);
    // the claim was written before its thread ran and is gone again
    let settings =
        fs::read_to_string(world.dirs().config.join("settings.toml")).unwrap_or_default();
    assert!(!settings.contains("[[keyboards]]"), "{settings}");
    assert!(
        !world
            .dirs()
            .state
            .join(active_file(InstanceId::Keyboard(1)))
            .exists()
    );
}

/// A switch of a keyboard's preset is on trial: a revert puts back its preset and its config, and no other kanata's.
#[test]
fn a_reverted_switch_puts_the_keyboards_preset_back() {
    let world = World::new(hold);
    let (mut app, _, k2) = claimed(&world);
    let state = world.dirs().state;
    let own_file = state.join(active_file(k2.instance));
    let before = fs::read_to_string(&own_file).unwrap();
    let default_text = fs::read_to_string(state.join(DEFAULT_ACTIVE_FILE)).unwrap();
    app.ui.switch_keyboard_preset(k2.instance, "work");
    assert!(applied(&mut app), "the switch runs");
    assert_ne!(fs::read_to_string(&own_file).unwrap(), before);

    // one change on trial at a time: no claim, release or other switch meanwhile
    app.ui.claim_keyboard(K2, false);
    assert_eq!(refused(&mut app), Message::ClaimPending);
    // nor a new port, whose restart a revert would undo half way
    app.ui.set_port(Some(k2.port.saturating_add(100)));
    assert_eq!(settings_refused(&mut app), Refused::Pending);

    assert!(world.fire_revert());
    assert_eq!(answered(&mut app), Answered::Reverted);
    claims(&mut app, "the keyboard on default again", |k| {
        own(k, K2).is_some_and(|o| o.preset.as_deref() == Some("default"))
    });
    assert_eq!(fs::read_to_string(&own_file).unwrap(), before);
    assert_eq!(
        fs::read_to_string(state.join(DEFAULT_ACTIVE_FILE)).unwrap(),
        default_text
    );
}

/// Stop, Start and the start at login act on every instance; Start brings a keyboard's kanata back on its own preset.
#[test]
fn stop_start_and_login_act_on_every_instance() {
    let world = World::new(hold);
    let (mut app, work, k2) = claimed(&world);
    app.ui.switch_keyboard_preset(k2.instance, "work");
    assert!(applied(&mut app), "the switch runs");
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);

    app.ui.stop_kanata();
    app.until("the stop", |e| match e {
        Event::Stopped(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(asked(
        &world.systemd,
        "user stop kanata-gui-kanata@1.service"
    ));
    assert!(asked(
        &world.systemd,
        "user stop kanata-gui-kanata@default.service"
    ));

    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");
    claims(&mut app, "both kanatas run", |k| {
        own(k, K2).is_some_and(|o| o.running && o.preset.as_deref() == Some("work"))
    });
    assert_eq!(
        fs::read_to_string(world.dirs().state.join(active_file(k2.instance))).unwrap(),
        kbd::generate_for(
            &work,
            &Devices::Keyboard {
                name: K2.to_owned()
            }
        )
        .unwrap()
    );

    app.ui.set_kanata_at_login(true);
    app.until("the start at login", |e| match e {
        Event::UnitAtLogin(login) => Some(login.enabled),
        _ => None,
    });
    assert!(asked(
        &world.systemd,
        "user enable kanata-gui-kanata@1.service"
    ));
    app.ui.set_kanata_at_login(false);
    app.until("no start at login", |e| match e {
        Event::UnitAtLogin(login) => Some(!login.enabled),
        _ => None,
    });
    assert!(asked(
        &world.systemd,
        "user disable kanata-gui-kanata@1.service"
    ));
}

/// The undo takes every keyboard's instance out with the template.
#[test]
fn undo_takes_out_every_instance() {
    let world = World::new(hold);
    let (mut app, _, _) = claimed(&world);
    app.ui.undo_setup(false);
    app.until("the undo", |e| match e {
        Event::Undone(_) => Some(()),
        _ => None,
    });
    let units = world.dirs().units;
    assert!(!units.join("kanata-gui-kanata@1.service.d").exists());
    assert!(!units.join("kanata-gui-kanata@.service").exists());
    assert!(asked(
        &world.systemd,
        "user disable kanata-gui-kanata@1.service"
    ));
}

/// A claim is refused while a change is on trial, and a text preset cannot run on the default kanata while a keyboard is
/// claimed.
#[test]
fn a_claim_waits_for_the_trial_and_bars_a_text_preset() {
    let world = World::new(hold);
    // the store has the text preset before the session lists it
    let store = Store::open(&world.dirs().config).unwrap();
    store
        .save_text("text", "(defsrc a)\n(deflayer base b)\n")
        .unwrap();
    let (mut app, _, _) = claimed(&world);
    app.ui.switch_preset("text");
    let message = app.until("the refused apply", |e| match e {
        Event::Applied(Err(e)) => Some(e.message()),
        _ => None,
    });
    assert_eq!(message, Message::TextPresetClaimed);

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch runs");
    app.ui.claim_keyboard("AT Translated Set 2 keyboard", true);
    assert_eq!(refused(&mut app), Message::ClaimPending);
}

/// A claim whose kanata does not start is released again: the keyboard is the default kanata's, and nothing of the
/// instance is left.
#[test]
fn a_failed_claim_is_released_again() {
    let world = World::new(hold);
    let (mut app, _) = running(&world);
    claims(&mut app, "the keyboards", |k| {
        k.readable && k.rows.iter().any(|row| row.name == K2)
    });
    world.systemd.set_crashing(true);
    app.ui.claim_keyboard(K2, true);
    assert!(matches!(refused(&mut app), Message::ClaimFailed { .. }));
    world.systemd.set_crashing(false);
    claims(&mut app, "the claim gone", |k| {
        !k.busy && own(k, K2).is_none()
    });
    let settings =
        fs::read_to_string(world.dirs().config.join("settings.toml")).unwrap_or_default();
    assert!(!settings.contains("[[keyboards]]"), "{settings}");
    assert!(
        !world
            .dirs()
            .units
            .join("kanata-gui-kanata@1.service.d")
            .exists()
    );
}

/// At start-up the single unit of an older app becomes the default instance, and a keyboard's instance with no claim
/// is taken out.
#[test]
fn the_start_up_moves_the_old_unit_and_sweeps_the_orphans() {
    let world = World::new(hold);
    let (units, state) = (world.dirs().units, world.dirs().state);
    fs::create_dir_all(&units).unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::write(
        units.join("kanata-gui-kanata.service"),
        "[Service]\nExecStart=/usr/bin/kanata\n",
    )
    .unwrap();
    fs::write(state.join("active.kbd"), "(defsrc a)\n(deflayer base a)\n").unwrap();
    let orphan = units.join("kanata-gui-kanata@3.service.d");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("port.conf"), "[Service]\n").unwrap();
    fs::write(state.join("active@3.kbd"), "(defsrc a)\n").unwrap();
    world.systemd.daemon_reload(Scope::User).unwrap();

    let mut app = Frontend::start(&world);
    claims(&mut app, "the move's end", |k| !k.busy);
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(_) => Some(()),
        _ => None,
    });
    assert!(!units.join("kanata-gui-kanata.service").exists());
    assert!(!state.join("active.kbd").exists());
    assert!(state.join(DEFAULT_ACTIVE_FILE).exists());
    assert!(!orphan.exists());
    assert!(!state.join("active@3.kbd").exists());
}

/// The default kanata cannot take the port of a keyboard's own.
#[test]
fn the_default_port_cannot_be_a_keyboards() {
    let world = World::new(hold);
    let (mut app, _, k2) = claimed(&world);
    app.ui.set_port(Some(k2.port));
    assert_eq!(settings_refused(&mut app), Refused::PortClaimed(k2.port));
}
