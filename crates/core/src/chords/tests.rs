use super::*;
use crate::kbd::generate;
use crate::keyboard::Mappings;
use crate::layout::{Layout, LayoutId};
use crate::xkb::{Labels, Names};

const KEY_J: u16 = 36;
const KEY_K: u16 = 37;
const KEY_L: u16 = 38;
const KEY_X: u16 = 45;

fn jk() -> BTreeSet<u16> {
    [KEY_J, KEY_K].into()
}

fn with_nav() -> (Preset, LayerId) {
    let mut p = Preset::new(LayoutId::Ansi);
    let nav = p.add_layer("nav").unwrap();
    (p, nav)
}

fn add(p: &mut Preset, keys: BTreeSet<u16>, action: Action) -> Result<bool, ChordError> {
    p.change_chord(ChordChange::Add { keys, action })
}

#[test]
fn a_chord_is_added_changed_and_removed() {
    let (mut p, nav) = with_nav();
    assert_eq!(add(&mut p, jk(), Action::Key { code: KEY_X }), Ok(true));
    assert_eq!(p.chords, [Chord::new(jk(), Action::Key { code: KEY_X })]);

    let at = 0;
    assert_eq!(
        p.change_chord(ChordChange::Action {
            at,
            action: Action::LayerSwitch { layer: nav }
        }),
        Ok(true)
    );
    assert_eq!(
        p.change_chord(ChordChange::Timeout { at, ms: 80 }),
        Ok(true)
    );
    assert_eq!(
        p.change_chord(ChordChange::Timeout { at, ms: 80 }),
        Ok(false)
    );
    let release = ChordRelease::AllReleased;
    assert_eq!(
        p.change_chord(ChordChange::Release { at, release }),
        Ok(true)
    );
    let off = ChordChange::Layer {
        at,
        layer: nav,
        on: false,
    };
    assert_eq!(p.change_chord(off), Ok(true));
    assert_eq!(p.chords[0].disabled_layers, [nav].into());
    assert_eq!(
        (p.chords[0].timeout, p.chords[0].release),
        (80, ChordRelease::AllReleased)
    );
    assert!(generate(&p).is_ok());

    assert_eq!(p.change_chord(ChordChange::MinIdle(40)), Ok(true));
    assert_eq!(p.chords_min_idle, 40);
    assert_eq!(p.change_chord(ChordChange::Remove { at }), Ok(true));
    assert!(p.chords.is_empty());
}

#[test]
fn a_chord_kanata_would_refuse_is_refused() {
    let (mut p, nav) = with_nav();
    let key = Action::Key { code: KEY_X };
    assert_eq!(
        add(&mut p, [KEY_J].into(), key.clone()),
        Err(ChordError::Keys)
    );
    assert_eq!(
        add(&mut p, [KEY_J, 999].into(), key.clone()),
        Err(ChordError::Keys)
    );
    let seven = [16, 17, 18, 19, 20, 21, 22].into();
    assert_eq!(add(&mut p, seven, key.clone()), Err(ChordError::Keys));
    assert_eq!(
        add(&mut p, jk(), Action::Passthrough),
        Err(ChordError::Action)
    );
    let gone = Action::LayerSwitch { layer: LayerId(9) };
    assert_eq!(add(&mut p, jk(), gone), Err(ChordError::Action));
    assert_eq!(add(&mut p, jk(), key.clone()), Ok(true));
    assert_eq!(add(&mut p, jk(), key.clone()), Err(ChordError::Taken));
    let zero = ChordChange::Timeout { at: 0, ms: 0 };
    assert_eq!(p.change_chord(zero), Err(ChordError::Timeout));
    let missing = ChordChange::Layer {
        at: 0,
        layer: LayerId(9),
        on: false,
    };
    assert_eq!(p.change_chord(missing), Err(ChordError::Layer));
    let elsewhere = ChordChange::Timeout { at: 3, ms: 10 };
    assert_eq!(p.change_chord(elsewhere), Err(ChordError::Unknown));
    assert_eq!(
        p.change_chord(ChordChange::Remove { at: 3 }),
        Err(ChordError::Unknown)
    );
    assert_eq!(
        p.change_chord(ChordChange::MinIdle(4)),
        Err(ChordError::Idle)
    );
    // what was refused left the chord as it was
    assert_eq!(p.chords, [Chord::new(jk(), key)]);
    assert!(p.layer_at(nav).is_some());
    assert_ne!(ChordError::Keys.message(), ChordError::Taken.message());
}

fn view(p: &Preset) -> KeyboardView {
    KeyboardView::new(
        &Layout::builtin(LayoutId::Ansi),
        &Labels::compute(&Names::fallback()).unwrap(),
        Mappings::Preset {
            preset: p,
            layer: None,
        },
    )
}

#[test]
fn the_picker_toggles_a_chords_keys() {
    let (p, _) = with_nav();
    let v = view(&p);
    let mut picker = Picker::chord();
    assert_eq!(picker.words(&v), Message::NoKeysPicked);
    assert!(picker.click(&v, KEY_J));
    assert!(!picker.ready());
    assert!(picker.click(&v, KEY_K));
    assert!(picker.click(&v, KEY_L));
    assert!(picker.click(&v, KEY_L));
    assert!(!picker.click(&v, 999));
    assert!(picker.ready());
    assert_eq!(picker.keys(), [KEY_J, KEY_K]);
    assert_eq!(text::english(&picker.words(&v)), "J + K");
}

fn add_sequence(p: &mut Preset, keys: &[u16], action: Action) -> Result<bool, SequenceError> {
    p.change_sequence(SequenceChange::Add {
        keys: keys.to_vec(),
        action,
    })
}

#[test]
fn a_leader_sequence_is_added_changed_and_removed_and_a_clash_refused() {
    let (mut p, nav) = with_nav();
    let key = Action::Key { code: KEY_X };
    assert_eq!(add_sequence(&mut p, &[KEY_J, KEY_K], key.clone()), Ok(true));
    assert_eq!(
        add_sequence(&mut p, &[KEY_J], key.clone()),
        Err(SequenceError::Taken)
    );
    assert_eq!(
        add_sequence(&mut p, &[KEY_J, KEY_K, KEY_L], key.clone()),
        Err(SequenceError::Taken)
    );
    assert_eq!(add_sequence(&mut p, &[KEY_J, KEY_L], key.clone()), Ok(true));
    assert_eq!(
        add_sequence(&mut p, &[], key.clone()),
        Err(SequenceError::Keys)
    );
    assert_eq!(
        add_sequence(&mut p, &[KEY_K; 9], key.clone()),
        Err(SequenceError::Keys)
    );
    assert_eq!(
        add_sequence(&mut p, &[KEY_K], Action::Leader),
        Err(SequenceError::Action)
    );
    let to_nav = Action::LayerSwitch { layer: nav };
    assert_eq!(
        p.change_sequence(SequenceChange::Action {
            at: 1,
            action: to_nav.clone()
        }),
        Ok(true)
    );
    assert_eq!(p.sequences[1].action, to_nav);
    assert_eq!(
        p.change_sequence(SequenceChange::Timeout(0)),
        Err(SequenceError::Timeout)
    );
    assert_eq!(p.change_sequence(SequenceChange::Timeout(700)), Ok(true));
    let mode = SequenceInputMode::HiddenDelayType;
    assert_eq!(p.change_sequence(SequenceChange::InputMode(mode)), Ok(true));
    p.layers[0].keys.insert(58, Action::Leader);
    assert!(generate(&p).is_ok());
    assert_eq!(
        p.change_sequence(SequenceChange::Remove { at: 0 }),
        Ok(true)
    );
    assert_eq!(
        p.change_sequence(SequenceChange::Remove { at: 5 }),
        Err(SequenceError::Unknown)
    );
    assert_eq!(p.sequences.len(), 1);
    assert_ne!(
        SequenceError::Keys.message(),
        SequenceError::Taken.message()
    );
}

#[test]
fn the_picker_keeps_a_sequences_keys_in_order() {
    let (p, _) = with_nav();
    let v = view(&p);
    let mut picker = Picker::sequence();
    assert!(picker.is_sequence());
    assert!(!picker.ready());
    assert!(picker.click(&v, KEY_K) && picker.click(&v, KEY_J) && picker.click(&v, KEY_K));
    assert_eq!(picker.keys(), [KEY_K, KEY_J, KEY_K]);
    assert!(picker.ready());
    assert_eq!(text::english(&picker.words(&v)), "K, J, K");
}
