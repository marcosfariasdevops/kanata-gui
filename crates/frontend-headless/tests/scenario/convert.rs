//! Converting a text preset to an app preset (#47, ADR 0030): a text within the model becomes a new app preset and the text
//! preset stays as it was; a text outside it is refused with every reason and nothing is saved.

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::{Kind, Loaded, Store};
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{ConvertRefused, Event, PresetRefusal, Settings};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn store(world: &World) -> Store {
    Store::open(&world.dirs().config).unwrap()
}

/// A frontend on a store with the default app preset, on the ANSI layout.
fn start(world: &World) -> Frontend {
    store(world)
        .save("default", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let app = Frontend::start(world);
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    app
}

fn converted(app: &mut Frontend) -> (String, String) {
    app.until("the conversion", |e| match e {
        Event::PresetConverted { from, name } => Some((from.clone(), name.clone())),
        _ => None,
    })
}

#[test]
fn a_text_preset_within_the_model_becomes_a_new_app_preset_and_stays() {
    let world = World::new(hold);
    let text = "(defsrc caps)\n(deflayer base esc)\n";
    let mut app = start(&world);
    store(&world).save_text("work", text).unwrap();

    app.ui.convert_preset("work");
    assert_eq!(
        converted(&mut app),
        ("work".to_owned(), "work 2".to_owned())
    );
    let list = app.until("both listed", |e| match e {
        Event::Presets(list) if list.get("work 2").is_some() => Some((**list).clone()),
        _ => None,
    });
    assert_eq!(list.get("work").unwrap().kind, Kind::Text);
    assert_eq!(list.get("work 2").unwrap().kind, Kind::App);

    // the text preset is as it was; the app preset has the text's meaning
    assert_eq!(
        store(&world).load("work").unwrap(),
        Loaded::Text(text.to_owned())
    );
    let Loaded::App(preset) = store(&world).load("work 2").unwrap() else {
        panic!("the converted preset is an app preset");
    };
    assert_eq!(
        preset.layers[0].keys.get(&KEY_CAPSLOCK),
        Some(&Action::Key { code: KEY_ESC })
    );

    // another conversion takes the next free name
    app.ui.convert_preset("work");
    assert_eq!(
        converted(&mut app),
        ("work".to_owned(), "work 3".to_owned())
    );
}

#[test]
fn a_text_preset_outside_the_model_is_refused_with_every_reason_and_nothing_is_saved() {
    let world = World::new(hold);
    let text = "(defcfg concurrent-tap-hold yes)\n(defsrc a)\n(deflayer base (tap-dance-eager 200 (a b)))\n";
    let mut app = start(&world);
    store(&world).save_text("blocked", text).unwrap();

    app.ui.convert_preset("blocked");
    let refusal: ConvertRefused = app.until("the refusal", |e| match e {
        Event::ConvertRefused(refusal) => Some(refusal.clone()),
        _ => None,
    });
    assert_eq!(refusal.name, "blocked");
    assert_eq!(
        refusal.reasons,
        vec![
            Message::ConvertOption {
                option: "concurrent-tap-hold".to_owned()
            },
            Message::ConvertAction {
                what: "tap-dance-eager".to_owned(),
                layer: "base".to_owned(),
                key: "a".to_owned(),
            },
        ]
    );
    assert_eq!(
        refusal.message(),
        Message::ConvertRefusedIntro {
            name: "blocked".to_owned()
        }
    );
    assert_eq!(store(&world).list().unwrap().len(), 2, "nothing was saved");
    assert_eq!(
        store(&world).load("blocked").unwrap(),
        Loaded::Text(text.to_owned())
    );
}

#[test]
fn only_a_text_preset_that_exists_converts() {
    let world = World::new(hold);
    let mut app = start(&world);

    app.ui.convert_preset("default");
    let refusal = app.until("a refusal", |e| match e {
        Event::PresetRefused(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(refusal, PresetRefusal::NotText("default".to_owned()));
    app.ui.convert_preset("missing");
    let refusal = app.until("a refusal", |e| match e {
        Event::PresetRefused(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(refusal, PresetRefusal::NotFound("missing".to_owned()));
}
