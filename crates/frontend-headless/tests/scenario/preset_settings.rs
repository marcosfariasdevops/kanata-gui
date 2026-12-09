//! The settings of a preset (#31): `process-unmapped-keys`, the keyboards to leave alone and the tap-hold timings are
//! changes like a key's, applied on trial and kept. The first is read by a reload, the second only by a start, which the
//! apply does by restarting the unit; the keyboards come from the machine, and an excluded one that is gone stays listed.

use std::fs;

use kanata_gui_core::activate::DEFAULT_ACTIVE_FILE;
use kanata_gui_core::defcfg_options::{RawOption, parse_raw};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::revert::{self, Class};
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{
    Answered, Changes, DefcfgOptions, DetectMode, Event, MouseTimings, PresetSettings, RepeatRate,
    Settings, TapHoldTimings,
};

use crate::common::Frontend;

const KEYBOARD: &str = "AT Translated Set 2 keyboard";
const OTHER: &str = "Keychron K2";

fn settings(
    app: &mut Frontend,
    what: &str,
    wanted: impl Fn(&PresetSettings) -> bool,
) -> PresetSettings {
    app.until(what, |e| match e {
        Event::PresetSettings(Some(view)) if wanted(view) => Some((**view).clone()),
        _ => None,
    })
}

/// The settings the session sent last, which came while kanata started.
fn current(app: &Frontend) -> PresetSettings {
    app.ui
        .seen()
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::PresetSettings(Some(view)) => Some((**view).clone()),
            _ => None,
        })
        .expect("the settings of an app preset were sent")
}

fn changes(app: &mut Frontend, what: &str, wanted: impl Fn(&Changes) -> bool) -> Changes {
    app.until(what, |e| match e {
        Event::Changes(c) if wanted(c) => Some(c.clone()),
        _ => None,
    })
}

/// kanata runs the default preset, which can be edited.
fn running(world: &World) -> Frontend {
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
    app
}

/// Applies the changes on trial and keeps them; the class the apply had.
fn apply_and_keep(app: &mut Frontend, world: &World) -> Class {
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "the apply works");
    changes(app, "the countdown", |c| c.revert_in.is_some());
    let class = revert::read(&world.dirs().state).unwrap().unwrap().class;
    app.ui.keep_changes();
    let kept = app.until("an answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(kept, Answered::Kept);
    changes(app, "no change", |c| c.revert_in.is_none() && !c.unapplied);
    class
}

fn active(world: &World) -> String {
    fs::read_to_string(world.dirs().state.join(DEFAULT_ACTIVE_FILE)).unwrap()
}

fn saved(world: &World) -> Preset {
    let Loaded::App(preset) = Store::open(&world.dirs().config)
        .unwrap()
        .load("default")
        .unwrap()
    else {
        panic!("the default preset is an app preset");
    };
    preset
}

#[test]
fn the_page_lists_the_machines_keyboards_and_an_excluded_one_that_is_gone() {
    let world = World::new(hold);
    let mut app = running(&world);
    let first = current(&app);
    let names: Vec<_> = first.keyboards.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(names, [KEYBOARD, OTHER]);
    assert!(first.keyboards.iter().all(|k| k.connected && !k.excluded));
    assert!(!first.process_unmapped_keys && !first.keyboards_unreadable);
    assert_eq!(first.tap_hold, TapHoldTimings::default());

    app.ui.exclude_keyboard(OTHER, true);
    settings(&mut app, "the keyboard excluded", |v| {
        v.keyboards.iter().any(|k| k.name == OTHER && k.excluded)
    });
    changes(&mut app, "the unapplied change", |c| c.unapplied);

    // it is unplugged, and the list is read again: it stays, so it can be taken out
    world.keyboards.set(Some(vec![KEYBOARD.to_owned()]));
    app.ui.refresh_keyboards();
    let view = settings(&mut app, "the list read again", |v| {
        v.keyboards.iter().any(|k| k.name == OTHER && !k.connected)
    });
    assert!(view.keyboards.iter().all(|k| k.name != OTHER || k.excluded));
    app.ui.exclude_keyboard(OTHER, false);
    let view = settings(&mut app, "the keyboard gone from the list", |v| {
        v.keyboards.len() == 1
    });
    assert_eq!(view.keyboards[0].name, KEYBOARD);
    changes(&mut app, "no change", |c| !c.unapplied);

    // a list that cannot be read says so
    world.keyboards.set(None);
    app.ui.refresh_keyboards();
    let view = settings(&mut app, "the unreadable list", |v| v.keyboards_unreadable);
    assert_eq!(view.keyboards.len(), 0);
}

#[test]
fn process_unmapped_keys_is_a_reload_and_an_exclusion_is_a_restart() {
    let world = World::new(hold);
    let mut app = running(&world);

    app.ui.set_unmapped_keys(true);
    let view = settings(&mut app, "the setting on", |v| v.process_unmapped_keys);
    assert!(!view.unmapped_keys_forced);
    let c = changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert!(c.offers_apply());
    assert_eq!(apply_and_keep(&mut app, &world), Class::Reload);
    assert!(active(&world).contains("process-unmapped-keys yes"));
    assert!(saved(&world).process_unmapped_keys);

    app.ui.exclude_keyboard(OTHER, true);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Restart);
    let config = active(&world);
    assert!(
        config.contains(&format!("linux-dev-names-exclude (\"{OTHER}\")")),
        "{config}"
    );
    assert!(config.contains("process-unmapped-keys yes"), "{config}");
    let preset = saved(&world);
    assert!(preset.excluded_devices.contains(OTHER));

    // taking it out is a restart again
    app.ui.exclude_keyboard(OTHER, false);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Restart);
    assert!(!active(&world).contains("linux-dev-names-exclude"));
    assert!(saved(&world).excluded_devices.is_empty());
}

#[test]
fn the_tap_hold_timings_are_kept_with_the_preset_and_a_hold_timeout_of_zero_is_raised() {
    let world = World::new(hold);
    let mut app = running(&world);
    app.ui.set_tap_hold_timings(TapHoldTimings {
        tap_timeout: 120,
        hold_timeout: 0,
    });
    let view = settings(&mut app, "the timings", |v| v.tap_hold.tap_timeout == 120);
    assert_eq!(view.tap_hold.hold_timeout, 1);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    apply_and_keep(&mut app, &world);
    let preset = saved(&world);
    assert_eq!(
        (preset.tap_hold.tap_timeout, preset.tap_hold.hold_timeout),
        (120, 1)
    );
}

#[test]
fn the_one_shot_timeout_is_kept_with_the_preset_and_zero_is_raised() {
    let world = World::new(hold);
    let mut app = running(&world);
    assert_eq!(current(&app).one_shot_timeout, 500);
    app.ui.set_one_shot_timeout(0);
    let view = settings(&mut app, "the timeout", |v| v.one_shot_timeout == 1);
    assert_eq!(view.one_shot_timeout, 1);
    app.ui.set_one_shot_timeout(750);
    settings(&mut app, "the timeout", |v| v.one_shot_timeout == 750);
    apply_and_keep(&mut app, &world);
    assert_eq!(saved(&world).one_shot_timeout, 750);
}

#[test]
fn the_mouse_values_are_kept_with_the_preset_and_brought_into_range() {
    let world = World::new(hold);
    let mut app = running(&world);
    assert_eq!(current(&app).mouse, MouseTimings::default());
    app.ui.set_mouse_timings(MouseTimings {
        wheel_interval: 0,
        wheel_distance: 240,
        move_interval: 5,
        move_distance: u16::MAX,
    });
    let view = settings(&mut app, "the mouse values", |v| {
        v.mouse.wheel_distance == 240
    });
    assert_eq!(
        (view.mouse.wheel_interval, view.mouse.move_distance),
        (1, 30000)
    );
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    apply_and_keep(&mut app, &world);
    let mouse = saved(&world).mouse;
    assert_eq!(
        mouse,
        MouseTimings {
            wheel_interval: 1,
            wheel_distance: 240,
            move_interval: 5,
            move_distance: 30000,
        }
    );
}

#[test]
fn a_keyboard_whose_name_a_config_cannot_hold_is_listed_and_never_excluded() {
    let world = World::new(hold);
    world
        .keyboards
        .set(Some(vec!["two\nlines".to_owned(), KEYBOARD.to_owned()]));
    let mut app = running(&world);
    let view = current(&app);
    let odd = view
        .keyboards
        .iter()
        .find(|k| k.name == "two\nlines")
        .unwrap();
    assert!(!odd.excludable);

    app.ui.exclude_keyboard("two\nlines", true);
    // a change that is made after it shows the refusal changed nothing
    app.ui.exclude_keyboard(KEYBOARD, true);
    let view = settings(&mut app, "the other keyboard excluded", |v| {
        v.keyboards.iter().any(|k| k.name == KEYBOARD && k.excluded)
    });
    assert!(
        view.keyboards
            .iter()
            .all(|k| k.name != "two\nlines" || !k.excluded)
    );
}

#[test]
fn discard_drops_the_settings() {
    let world = World::new(hold);
    let mut app = running(&world);
    app.ui.set_unmapped_keys(true);
    app.ui.exclude_keyboard(OTHER, true);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.discard_changes();
    let view = settings(&mut app, "the settings back", |v| {
        !v.process_unmapped_keys && v.keyboards.iter().all(|k| !k.excluded)
    });
    assert!(!view.keyboards_unreadable);
    changes(&mut app, "no change", |c| !c.unapplied);
}

#[test]
fn a_setting_is_refused_while_a_change_is_on_trial() {
    let world = World::new(hold);
    let mut app = running(&world);
    app.ui.set_key(58, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.apply_changes();
    changes(&mut app, "the countdown", |c| c.revert_in.is_some());
    app.ui.set_unmapped_keys(true);
    app.ui.exclude_keyboard(OTHER, true);
    app.ui.revert_changes();
    app.until("the revert", |e| match e {
        Event::Answered(Answered::Reverted) => Some(()),
        _ => None,
    });
    // nothing was shown with a setting changed
    assert!(app.ui.seen().iter().all(|e| match e {
        Event::PresetSettings(Some(v)) =>
            !v.process_unmapped_keys && v.keyboards.iter().all(|k| !k.excluded),
        _ => true,
    }));
}

fn raw(name: &str, value: &str) -> RawOption {
    RawOption {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

/// The named options of #48 reach the config and the stored preset. The ones kanata reads only when it starts
/// (`linux-continue-if-no-devs-found`, `linux-device-detect-mode`, `allow-hardware-repeat`) restart the unit; the others
/// (`block-unmapped-keys`, `rapid-event-delay`, `linux-x11-repeat-delay-rate`) are read by a reload (ADR 0003).
#[test]
fn the_named_defcfg_options_are_kept_and_the_startup_ones_restart() {
    let world = World::new(hold);
    let mut app = running(&world);
    assert!(current(&app).defcfg.is_default());

    let reloaded = DefcfgOptions {
        block_unmapped_keys: true,
        rapid_event_delay: 20,
        x11_repeat: Some(RepeatRate {
            delay: 400,
            rate: 50,
        }),
        ..DefcfgOptions::default()
    };
    app.ui.set_defcfg_options(reloaded.clone());
    let view = settings(&mut app, "the options", |v| v.defcfg == reloaded);
    // blocking the other keys needs `process-unmapped-keys`, which is then on and cannot be turned off
    assert!(view.process_unmapped_keys && view.unmapped_keys_forced);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Reload);
    let config = active(&world);
    for line in [
        "process-unmapped-keys yes",
        "block-unmapped-keys yes",
        "rapid-event-delay 20",
        "linux-x11-repeat-delay-rate 400,50",
    ] {
        assert!(config.contains(line), "{line}: {config}");
    }
    assert_eq!(saved(&world).defcfg, reloaded);

    let restarted = DefcfgOptions {
        continue_if_no_devs_found: true,
        device_detect_mode: Some(DetectMode::KeyboardOnly),
        drop_hardware_repeat: true,
        ..reloaded
    };
    app.ui.set_defcfg_options(restarted.clone());
    settings(&mut app, "the options", |v| v.defcfg == restarted);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Restart);
    let config = active(&world);
    for line in [
        "linux-continue-if-no-devs-found yes",
        "linux-device-detect-mode keyboard-only",
        "allow-hardware-repeat no",
    ] {
        assert!(config.contains(line), "{line}: {config}");
    }
    assert_eq!(saved(&world).defcfg, restarted);

    // back to kanata's own behaviour: the lines are gone, and `process-unmapped-keys` is the setting's again
    app.ui.set_defcfg_options(DefcfgOptions::default());
    settings(&mut app, "the default options", |v| {
        v.defcfg.is_default() && !v.unmapped_keys_forced
    });
    assert_eq!(apply_and_keep(&mut app, &world), Class::Restart);
    let config = active(&world);
    assert!(
        !config.contains("block-unmapped-keys") && !config.contains("linux-device-detect-mode"),
        "{config}"
    );
    assert!(saved(&world).defcfg.is_default());
}

/// A raw option is written as given and applied; a raw option of a kind that is read only at start restarts, another
/// reloads.
#[test]
fn a_raw_defcfg_option_is_written_as_given() {
    let world = World::new(hold);
    let mut app = running(&world);
    let options = DefcfgOptions {
        raw: parse_raw("log-layer-changes no").unwrap(),
        ..DefcfgOptions::default()
    };
    app.ui.set_defcfg_options(options.clone());
    settings(&mut app, "the raw option", |v| v.defcfg == options);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Reload);
    assert!(active(&world).contains("\n  log-layer-changes no\n"));
    assert_eq!(saved(&world).defcfg.raw, [raw("log-layer-changes", "no")]);

    let options = DefcfgOptions {
        raw: parse_raw("log-layer-changes no\nlinux-use-trackpoint-property yes").unwrap(),
        ..DefcfgOptions::default()
    };
    app.ui.set_defcfg_options(options.clone());
    settings(&mut app, "the second raw option", |v| v.defcfg == options);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    assert_eq!(apply_and_keep(&mut app, &world), Class::Restart);
    assert!(active(&world).contains("\n  linux-use-trackpoint-property yes\n"));
}

/// An option the generator owns, `danger-enable-cmd` and a value that would end the `defcfg` are refused: by the text of
/// the page ([`parse_raw`]) and, should a frontend send one anyway, by the session, which keeps the options it had.
#[test]
fn an_owned_option_and_danger_are_refused_in_the_raw_list() {
    for text in [
        "process-unmapped-keys yes",
        "concurrent-tap-hold yes",
        "linux-dev (/dev/input/event3)",
        "linux-dev-names-include (\"x\")",
        "linux-dev-names-exclude (\"x\")",
        "danger-enable-cmd yes",
        "rapid-event-delay 9",
        "log-layer-changes no\nlog-layer-changes yes",
        "x yes)\n(defcfg danger-enable-cmd yes",
    ] {
        assert!(parse_raw(text).is_err(), "{text:?}");
    }

    let world = World::new(hold);
    let mut app = running(&world);
    for (name, value) in [
        ("linux-dev", "(/dev/input/event3)"),
        ("danger-enable-cmd", "yes"),
        ("x", "yes)\n(defcfg danger-enable-cmd yes"),
    ] {
        app.ui.set_defcfg_options(DefcfgOptions {
            raw: vec![raw(name, value)],
            ..DefcfgOptions::default()
        });
    }
    // each refusal is told, with the words that say why
    for _ in 0..3 {
        let said = app.until("the refusal", |e| match e {
            Event::DefcfgRefused(m) => Some(m.clone()),
            _ => None,
        });
        assert!(
            matches!(
                said,
                Message::RawOptionOwned { .. }
                    | Message::RawOptionDanger { .. }
                    | Message::RawOptionValue { .. }
            ),
            "{said:?}"
        );
    }
    // a change that is made after it shows the refusals changed nothing
    app.ui.set_defcfg_options(DefcfgOptions {
        rapid_event_delay: 9,
        ..DefcfgOptions::default()
    });
    settings(&mut app, "the option after the refusals", |v| {
        v.defcfg.rapid_event_delay == 9
    });
    assert!(app.ui.seen().iter().all(|e| match e {
        Event::PresetSettings(Some(v)) => v.defcfg.raw.is_empty(),
        _ => true,
    }));
}

/// A raw option kanata rejects shows kanata's error and is not applied: the config on disk is as it was, and the
/// change stays unapplied for the user to fix.
#[test]
fn a_raw_option_kanata_rejects_is_shown_and_not_applied() {
    let world = World::new(hold);
    let mut app = running(&world);
    let before = active(&world);
    let options = DefcfgOptions {
        raw: parse_raw("no-such-option yes").unwrap(),
        ..DefcfgOptions::default()
    };
    app.ui.set_defcfg_options(options.clone());
    settings(&mut app, "the raw option", |v| v.defcfg == options);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.apply_changes();
    let said = app.until("the refused apply", |e| match e {
        Event::Applied(Err(e)) => Some(e.message()),
        _ => None,
    });
    assert!(
        matches!(
            &said,
            Message::CheckRefused { diagnostics } if diagnostics.contains("no-such-option")
        ),
        "{said:?}"
    );
    assert_eq!(active(&world), before);
    assert!(saved(&world).defcfg.is_default());
    // still a change, which Discard drops
    changes(&mut app, "the change kept", Changes::offers_apply);
    app.ui.discard_changes();
    settings(&mut app, "the options back", |v| v.defcfg.is_default());
}
