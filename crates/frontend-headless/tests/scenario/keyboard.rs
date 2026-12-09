//! The keyboard view as a user sees it: the layout of the settings with every key as its cap says until a preset remaps
//! one, and the tabs of its layers, which the user adds, renames, moves and deletes (#20).

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::LayerId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Answered, Event, KeyboardView, Settings};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn keyboard(
    app: &mut Frontend,
    what: &str,
    wanted: impl Fn(&KeyboardView) -> bool,
) -> KeyboardView {
    app.until(what, |e| match e {
        Event::Keyboard(view) if wanted(view) => Some((**view).clone()),
        _ => None,
    })
}

#[test]
fn shows_the_layout_of_the_settings_then_the_preset_kanata_runs() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);

    // no preset yet: the layout of the settings, nothing remapped
    let first = keyboard(&mut app, "the first keyboard", |_| true);
    assert_eq!((first.keys.len(), first.layer.as_deref()), (104, None));
    assert!(first.keys.iter().all(|k| !k.remapped));
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Iso60),
        ..Settings::default()
    });
    let sixty = keyboard(&mut app, "the 60% keyboard", |v| v.keys.len() == 62);
    assert!(
        sixty
            .keys
            .iter()
            .all(|k| k.rect.x + k.rect.w <= sixty.width)
    );

    // a preset that makes Caps Lock an Esc, on ISO, is what kanata runs
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("caps", &preset)
        .unwrap();
    app.ui.start_kanata();
    let iso = keyboard(&mut app, "the preset's keyboard", |v| v.keys.len() == 105);
    assert_eq!(iso.layer.as_deref(), Some("base"));
    let caps = iso.keys.iter().find(|k| k.code == KEY_CAPSLOCK).unwrap();
    assert!(caps.remapped && caps.action.is_some());
    assert_eq!(iso.keys.iter().filter(|k| k.remapped).count(), 1);
}

#[test]
fn the_layers_change_by_their_tabs_and_are_kept_with_the_preset() {
    const KEY_H: u16 = 35;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("tabs", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let names = |v: &KeyboardView| v.layers.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let first = keyboard(&mut app, "the preset's one tab", |v| names(v) == ["base"]);
    let base = first.layers[0].id;
    assert!(!first.layers[0].deletable && first.layers[0].move_right.is_none());
    // kanata runs the preset, so the changes can be applied
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");

    // a layer added is shown, and a key changed goes to it
    app.ui.add_layer("nav");
    let nav = keyboard(&mut app, "the tab nav", |v| {
        v.layer.as_deref() == Some("nav")
    })
    .layers[1]
        .id;
    app.ui.set_key(KEY_H, Action::NoOp);
    app.ui.add_layer("sym");
    app.ui.rename_layer(nav, "Nav");
    app.ui.move_layer(nav, 2);
    keyboard(&mut app, "nav moved", |v| {
        names(v) == ["base", "sym", "Nav"]
    });

    // Caps Lock holds Nav: its delete asks first; the base layer's tab cannot go
    app.ui.show_layer(base);
    app.ui
        .set_key(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav });
    let asked = keyboard(&mut app, "the question", |v| {
        v.layers.get(2).is_some_and(|t| t.delete_question.is_some())
    });
    assert_eq!(asked.layer.as_deref(), Some("base"));
    let sym: LayerId = asked.layers[1].id;
    app.ui.delete_layer(base);
    app.ui.delete_layer(sym);
    keyboard(&mut app, "sym deleted", |v| names(v) == ["base", "Nav"]);

    // applied and kept: the preset is saved with its layers
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(
            r.as_ref()
                .map(|_| ())
                .map_err(|e| format!("{:?}", e.message())),
        ),
        _ => None,
    });
    assert_eq!(applied, Ok(()), "the apply works");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    let kept = app.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(kept, Answered::Kept);
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("tabs") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(saved.layers.len(), 2);
    assert_eq!(saved.layers[1].name, "Nav");
    assert_eq!(saved.layers[1].keys.get(&KEY_H), Some(&Action::NoOp));
    assert_eq!(
        saved.layers[0].keys.get(&KEY_CAPSLOCK),
        Some(&Action::LayerWhileHeld { layer: nav })
    );
}

/// A kanata that greets the link on its base layer and then reports the layer `nav`.
fn goes_to_nav(conn: &mut kanata_gui_core::kanata::tcp::fake::Conn) {
    conn.handshake();
    conn.send("layer_change_nav");
    conn.hold();
}

#[test]
fn marks_the_tab_of_kanatas_layer_and_shows_it_when_asked_to_follow() {
    let world = World::new(goes_to_nav);
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers.push(kanata_gui_core::preset::Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: std::collections::BTreeMap::new(),
    });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &preset)
        .unwrap();
    let mut app = Frontend::start(&world);
    app.ui.start_kanata();
    // marked, not shown: following is off
    let marked = keyboard(&mut app, "nav marked", |v| {
        v.layers.iter().any(|t| t.active && t.name == "nav")
    });
    assert!(marked.layers[0].shown);

    app.ui.set_follow_layer(true);
    keyboard(&mut app, "nav shown", |v| {
        v.layers
            .iter()
            .any(|t| t.active && t.shown && t.name == "nav")
    });
}
