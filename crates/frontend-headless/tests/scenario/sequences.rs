//! The leader key and the leader sequences of a preset (#70) as a user makes them: a key made the leader key in the key
//! edit panel, a sequence's keys picked in order on the keyboard and its action from the panel, the timeout and the input
//! mode from the preset settings, kept by an apply; a sequence that clashes with another is refused with a reason.

use kanata_gui_core::chords::Picker;
use kanata_gui_core::key_edit::{Kind, Outcome, Panel};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, KeyboardView, PresetSettings, SequenceChange, SequenceInputMode};

use crate::common::Frontend;
use crate::keyboard::apply_and_keep;

const KEY_CAPSLOCK: u16 = 58;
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

/// The change the panel on a new sequence of `keys` gives, with the output key X.
fn new_sequence(view: &KeyboardView, keys: &[u16]) -> SequenceChange {
    let mut panel = Panel::new_sequence(view, keys.to_vec()).unwrap();
    panel.set_kind(Kind::Key);
    panel.pick(KEY_X);
    let Some(Outcome::Sequence(change)) = panel.outcome() else {
        panic!("the panel gives a sequence change");
    };
    change
}

#[test]
fn a_leader_key_and_a_sequence_are_made_changed_and_kept() {
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("leader", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let view = keyboard(&mut app, "the preset's keyboard", |v| v.editor.is_some());
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });

    // J then K picked in order, then X from the panel: there is no leader key yet
    let mut picker = Picker::sequence();
    assert!(picker.click(&view, KEY_J) && picker.click(&view, KEY_K));
    app.ui.change_sequence(new_sequence(&view, picker.keys()));
    let added = keyboard(&mut app, "the sequence added", |v| v.sequences.len() == 1);
    assert_eq!(added.sequences[0].sequence.keys, [KEY_J, KEY_K]);
    assert_eq!(added.sequences_note, Some(Message::SequencesNoLeader));

    // Caps Lock made the leader key in the key edit panel
    let mut caps = Panel::open(&added, KEY_CAPSLOCK).unwrap();
    caps.set_kind(Kind::Leader);
    let Some(Outcome::Key { code, action }) = caps.outcome() else {
        panic!("the panel gives a key change");
    };
    app.ui.set_key(code, action);
    let led = keyboard(&mut app, "the leader key", |v| v.sequences_note.is_none());

    // J alone starts the sequence J K: refused, with why
    app.ui.change_sequence(new_sequence(&led, &[KEY_J]));
    let refused = app.until("the refusal", |e| match e {
        Event::SequenceRefused(m) => Some(m.clone()),
        _ => None,
    });
    assert_eq!(refused, Message::SequenceKeysTaken);

    // the timeout and the input mode from the preset settings
    app.ui.change_sequence(SequenceChange::Timeout(600));
    app.ui.change_sequence(SequenceChange::InputMode(
        SequenceInputMode::VisibleBackspaced,
    ));
    let set = settings(&mut app, |s| {
        s.sequence_input_mode == SequenceInputMode::VisibleBackspaced
    });
    assert_eq!(set.sequence_timeout, 600);

    let saved = apply_and_keep(&mut app, &world, "leader");
    assert_eq!(saved.layers[0].keys[&KEY_CAPSLOCK], Action::Leader);
    assert_eq!(saved.sequences.len(), 1);
    assert_eq!(saved.sequences[0].action, Action::Key { code: KEY_X });
    assert_eq!(saved.sequence_timeout, 600);

    app.ui.change_sequence(SequenceChange::Remove { at: 0 });
    keyboard(&mut app, "the sequence removed", |v| v.sequences.is_empty());
}
