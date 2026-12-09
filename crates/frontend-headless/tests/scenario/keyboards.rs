//! A preset per keyboard (#45, [ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md)): a claimed keyboard runs
//! a kanata of its own on a preset of its own, a switch of that preset touches no other kanata, one keyboard is never
//! claimed twice, and a release gives the keyboard back to the default kanata.

use std::fs;

use kanata_gui_core::activate::{DEFAULT_ACTIVE_FILE, active_file};
use kanata_gui_core::kbd::{self, Devices};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, InstanceId, KeyboardClaims, OwnKanata, Settings};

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

    // a switch of the keyboard's preset restarts its kanata and no other
    world.systemd.clear_calls();
    app.ui.switch_keyboard_preset(k2.instance, "work");
    claims(&mut app, "the keyboard on work", |k| {
        !k.busy && own(k, K2).is_some_and(|o| o.preset.as_deref() == Some("work"))
    });
    let calls = world.systemd.calls();
    assert!(
        calls
            .iter()
            .all(|c| !c.contains("kanata-gui-kanata@default")),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|c| c == "user restart kanata-gui-kanata@1.service"),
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
