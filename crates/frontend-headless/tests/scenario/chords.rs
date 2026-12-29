//! The chords of a preset (#43) as a user makes them: keys picked on the keyboard, an action from the key edit panel,
//! then the timeout, the release and the layers from the list, kept by an apply; a chord the preset cannot hold is refused
//! with a reason.

use std::collections::BTreeSet;

use kanata_gui_core::chords::Picker;
use kanata_gui_core::key_edit::{Kind, Outcome, Panel};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, ChordRelease, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{ChordChange, Event, KeyboardView, PresetSettings};

use crate::common::Frontend;
use crate::keyboard::apply_and_keep;

const KEY_J: u16 = 36;
const KEY_K: u16 = 37;
const KEY_X: u16 = 45;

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

fn settings(app: &mut Frontend, wanted: impl Fn(&PresetSettings) -> bool) -> PresetSettings {
    app.until("the preset settings", |e| match e {
        Event::PresetSettings(Some(view)) if wanted(view) => Some((**view).clone()),
        _ => None,
    })
}

/// The change the key edit panel gives for the chord it is open on, with the action `kind` and the output key X.
fn panel_change(mut panel: Panel, kind: Kind) -> ChordChange {
    panel.set_kind(kind);
    panel.pick(KEY_X);
    let Some(Outcome::Chord(change)) = panel.outcome() else {
        panic!("the panel gives a chord change");
    };
    change
}

#[test]
fn a_chord_is_picked_given_an_action_changed_and_kept() {
    let world = World::new(hold);
    let mut preset = Preset::new(LayoutId::Ansi);
    let nav = preset.add_layer("nav").unwrap();
    Store::open(&world.dirs().config)
        .unwrap()
        .save("chords", &preset)
        .unwrap();
    let mut app = Frontend::start(&world);
    let view = keyboard(&mut app, "the preset's keyboard", |v| {
        v.chord_editor.is_some()
    });
    assert_eq!(view.chords, []);
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });

    // J and K picked on the keyboard, then X from the panel
    let mut picker = Picker::chord();
    assert!(picker.click(&view, KEY_J) && picker.click(&view, KEY_K));
    assert!(picker.ready());
    let keys: BTreeSet<u16> = picker.keys().iter().copied().collect();
    let panel = Panel::new_chord(&view, &keys).unwrap();
    app.ui.change_chord(panel_change(panel, Kind::Key));
    let added = keyboard(&mut app, "the chord added", |v| v.chords.len() == 1);
    assert_eq!(added.chords[0].chord.action, Action::Key { code: KEY_X });
    assert_eq!(added.chords[0].layers, [true, true]);
    assert!(settings(&mut app, PresetSettings::concurrent_tap_hold).concurrent_tap_hold());

    // the same keys again are refused, with why
    let again = Panel::new_chord(&added, &keys).unwrap();
    app.ui.change_chord(panel_change(again, Kind::Key));
    let refused = app.until("the refusal", |e| match e {
        Event::ChordRefused(m) => Some(m.clone()),
        _ => None,
    });
    assert_eq!(refused, kanata_gui_core::text::Message::ChordKeysTaken);

    // its timeout, release and layers from the list, and the idle time from the settings
    app.ui.change_chord(ChordChange::Timeout { at: 0, ms: 70 });
    app.ui.change_chord(ChordChange::Release {
        at: 0,
        release: ChordRelease::AllReleased,
    });
    app.ui.change_chord(ChordChange::Layer {
        at: 0,
        layer: nav,
        on: false,
    });
    app.ui.change_chord(ChordChange::MinIdle(25));
    let changed = keyboard(&mut app, "the chord changed", |v| {
        v.chords.first().is_some_and(|c| c.layers == [true, false])
    });
    assert_eq!(changed.chords[0].chord.timeout, 70);
    assert_eq!(
        settings(&mut app, |s| s.chords_min_idle == 25).chords_min_idle,
        25
    );

    let saved = apply_and_keep(&mut app, &world, "chords");
    assert_eq!(saved.chords.len(), 1);
    assert_eq!(saved.chords[0].release, ChordRelease::AllReleased);
    assert_eq!(saved.chords[0].disabled_layers, [nav].into());
    assert_eq!(saved.chords_min_idle, 25);

    // removed: the list is empty and concurrent-tap-hold is no longer locked on
    app.ui.change_chord(ChordChange::Remove { at: 0 });
    keyboard(&mut app, "the chord removed", |v| v.chords.is_empty());
    assert!(!settings(&mut app, |s| !s.concurrent_tap_hold()).concurrent_tap_hold());
}
