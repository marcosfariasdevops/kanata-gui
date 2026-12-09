use std::collections::{BTreeMap, VecDeque};

use super::*;
use crate::layout::LayoutId;
use crate::preset::{Layer, Preset};
use crate::xkb::Names;

const KEY_ESC: u16 = 1;
const KEY_1: u16 = 2;
const KEY_2: u16 = 3;
const KEY_Q: u16 = 16;
const KEY_W: u16 = 17;
const KEY_ENTER: u16 = 28;
const KEY_A: u16 = 30;
const KEY_H: u16 = 35;
const KEY_CAPSLOCK: u16 = 58;
const KEY_F1: u16 = 59;
const KEY_LEFT: u16 = 105;

fn us() -> Labels {
    Labels::compute(&Names::fallback()).unwrap()
}

fn key(view: &KeyboardView, code: u16) -> &KeyView {
    view.keys
        .iter()
        .find(|k| k.code == code)
        .unwrap_or_else(|| panic!("no key {code}"))
}

fn english(message: &Message) -> String {
    text::english(message)
}

/// A preset on ANSI: Caps Lock holds the layer `My Nav`, on which H is Left and Q does nothing.
fn nav_preset() -> Preset {
    let mut preset = Preset::new(LayoutId::Ansi);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: LayerId(1) });
    preset.layers.push(Layer {
        id: LayerId(1),
        name: "My Nav".to_owned(),
        keys: BTreeMap::from([
            (KEY_H, Action::Key { code: KEY_LEFT }),
            (KEY_Q, Action::NoOp),
            (KEY_A, Action::Passthrough),
        ]),
    });
    preset
}

#[test]
fn every_layout_has_a_view_key_per_key_inside_its_bounds() {
    let labels = us();
    for id in LayoutId::ALL {
        let layout = Layout::builtin(id);
        let view = KeyboardView::new(&layout, &labels, Mappings::Identity);
        assert_eq!(view.keys.len(), layout.keys.len(), "{id:?}");
        assert!(view.width > 0.0 && view.height > 0.0, "{id:?}");
        for (shown, key) in view.keys.iter().zip(&layout.keys) {
            assert_eq!(
                (shown.code, shown.rect, shown.extra),
                (key.code, key.rect(), key.extra)
            );
            for r in std::iter::once(shown.rect).chain(shown.extra) {
                assert!(r.x >= 0.0 && r.y >= 0.0, "{id:?} key {}", key.code);
                assert!(
                    r.x + r.w <= view.width && r.y + r.h <= view.height,
                    "{id:?} key {}",
                    key.code
                );
            }
        }
    }
}

#[test]
fn every_key_of_every_layout_has_a_label_of_its_own() {
    for id in LayoutId::ALL {
        // the XKB layout that goes with the keyboard: KEY_RO types nothing on a US one
        let names = if format!("{id:?}").starts_with("Abnt2") {
            Names::new("br", "abnt2")
        } else {
            Names::fallback()
        };
        let labels = Labels::compute(&names).unwrap();
        for key in Layout::builtin(id).keys {
            assert!(
                labels.label(key.code).is_some() || named(key.code).is_some(),
                "{id:?}: key {} falls back to kanata's name",
                key.code
            );
        }
    }
}

#[test]
fn a_label_is_what_the_key_types_or_its_name() {
    let labels = us();
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Iso), &labels, Mappings::Identity);
    assert_eq!(english(&key(&view, KEY_Q).label), "Q");
    assert_eq!(english(&key(&view, KEY_ESC).label), "Esc");
    assert_eq!(english(&key(&view, KEY_F1).label), "F1");
    assert_eq!(english(&key(&view, 88).label), "F12");
    assert_eq!(english(&key(&view, KEY_CAPSLOCK).label), "Caps Lock");
    assert!(key(&view, KEY_ENTER).extra.is_some());
    let de = Labels::compute(&Names::new("de", "")).unwrap();
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Iso), &de, Mappings::Identity);
    assert_eq!(english(&key(&view, 21).label), "Z");
}

#[test]
fn without_a_preset_nothing_is_remapped_and_a_key_is_named_by_its_label() {
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), Mappings::Identity);
    assert_eq!((view.layer.as_deref(), view.note.as_ref()), (None, None));
    for key in &view.keys {
        assert!(!key.remapped && key.action.is_none(), "key {}", key.code);
        assert_eq!(key.name, key.label);
    }
}

#[test]
fn the_default_preset_remaps_nothing_and_shows_its_base_layer() {
    let preset = Preset::new(LayoutId::Ansi);
    let mappings = Mappings::Preset {
        preset: &preset,
        layer: None,
    };
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), mappings);
    assert_eq!(view.layer.as_deref(), Some("base"));
    assert!(view.keys.iter().all(|k| !k.remapped));
}

#[test]
fn the_base_layer_shows_its_actions_for_no_layer_or_one_the_preset_lacks() {
    let preset = nav_preset();
    let layout = Layout::builtin(LayoutId::Ansi);
    for layer in [None, Some(LayerId(7))] {
        let view = KeyboardView::new(
            &layout,
            &us(),
            Mappings::Preset {
                preset: &preset,
                layer,
            },
        );
        assert_eq!(view.layer.as_deref(), Some("base"));
        let caps = key(&view, KEY_CAPSLOCK);
        assert!(caps.remapped);
        assert_eq!(english(caps.action.as_ref().unwrap()), "My Nav while held");
        assert_eq!(
            english(&caps.name),
            "Caps Lock, remapped to My Nav while held"
        );
        assert!(!key(&view, KEY_H).remapped);
    }
}

#[test]
fn the_chosen_layer_shows_its_actions_and_the_base_layer_where_it_is_transparent() {
    let preset = nav_preset();
    let mappings = Mappings::Preset {
        preset: &preset,
        layer: Some(LayerId(1)),
    };
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), mappings);
    assert_eq!(view.layer.as_deref(), Some("My Nav"));
    let h = key(&view, KEY_H);
    assert!(h.remapped);
    assert_eq!(english(h.action.as_ref().unwrap()), "←");
    assert_eq!(english(&h.name), "H, remapped to ←");
    assert_eq!(
        english(key(&view, KEY_Q).action.as_ref().unwrap()),
        "Nothing"
    );
    // transparent on the layer: the base layer's action, or the key itself, shown as transparent
    let caps = key(&view, KEY_CAPSLOCK);
    assert!(caps.remapped && caps.transparent);
    assert_eq!(
        english(&caps.name),
        "Caps Lock, remapped to My Nav while held, transparent"
    );
    let a = key(&view, KEY_A);
    assert!(!a.remapped && a.action.is_none() && a.transparent);
    assert_eq!(english(&a.name), "A, transparent");
    assert!(!h.transparent && !key(&view, KEY_Q).transparent);
}

#[test]
fn no_key_of_the_base_layer_is_transparent() {
    let preset = nav_preset();
    let view = KeyboardView::new(
        &Layout::builtin(LayoutId::Ansi),
        &us(),
        Mappings::Preset {
            preset: &preset,
            layer: None,
        },
    );
    assert!(view.keys.iter().all(|k| !k.transparent));
}

#[test]
fn the_tabs_are_the_layers_in_order_and_the_base_layer_stays_first() {
    let mut preset = nav_preset();
    preset.add_layer("sym").unwrap();
    let view = KeyboardView::new(
        &Layout::builtin(LayoutId::Ansi),
        &us(),
        Mappings::Preset {
            preset: &preset,
            layer: Some(LayerId(1)),
        },
    );
    let tabs: Vec<_> = view
        .layers
        .iter()
        .map(|t| {
            (
                t.name.as_str(),
                t.shown,
                t.move_left,
                t.move_right,
                t.deletable,
            )
        })
        .collect();
    assert_eq!(
        tabs,
        [
            ("base", false, None, None, false),
            ("My Nav", true, None, Some(2), true),
            ("sym", false, Some(1), None, true),
        ]
    );
    // Caps Lock points at My Nav: its delete asks first
    assert_eq!(
        view.layers[1]
            .delete_question
            .as_ref()
            .map(english)
            .as_deref(),
        Some("1 key points at My Nav. Deleting the layer resets it.")
    );
    assert_eq!(view.layers[2].delete_question, None);
    assert_eq!(view.layers[0].delete_question, None);
}

#[test]
fn only_an_app_preset_has_tabs() {
    for mappings in [Mappings::Text, Mappings::Identity] {
        let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), mappings);
        assert_eq!(view.layers, Vec::new());
    }
}

#[test]
fn a_chord_names_its_modifiers_in_kanatas_order_and_a_switch_its_layer() {
    let mut preset = nav_preset();
    preset.layers[0].keys.insert(
        KEY_A,
        Action::KeyWithMods {
            mods: [Modifier::LeftShift, Modifier::RightAlt, Modifier::LeftCtrl].into(),
            code: KEY_W,
        },
    );
    preset.layers[0]
        .keys
        .insert(KEY_1, Action::LayerSwitch { layer: LayerId(1) });
    preset.layers[0]
        .keys
        .insert(KEY_2, Action::LayerSwitch { layer: LayerId(9) });
    let mappings = Mappings::Preset {
        preset: &preset,
        layer: None,
    };
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), mappings);
    let action = |code| english(key(&view, code).action.as_ref().unwrap());
    assert_eq!(action(KEY_A), "Ctrl+Shift+AltGr+W");
    assert_eq!(action(KEY_1), "To layer My Nav");
    // a layer the preset lacks is named by its id
    assert_eq!(action(KEY_2), "To layer 9");
}

#[test]
fn a_text_preset_shows_no_actions_and_says_why() {
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Iso), &us(), Mappings::Text);
    assert_eq!(view.note, Some(Message::KeyboardTextPreset));
    assert!(view.keys.iter().all(|k| !k.remapped));
}

#[test]
fn the_arrow_keys_move_to_the_key_beside_above_and_below() {
    let view = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), Mappings::Identity);
    let at = |code| view.keys.iter().position(|k| k.code == code).unwrap();
    let q = view.keys[at(KEY_Q)].neighbours;
    assert_eq!(q.right, Some(at(KEY_W)));
    assert_eq!(q.left, Some(at(15)));
    assert_eq!(q.down, Some(at(KEY_A)));
    // 1 and 2 are as far from Q: the first in the row wins
    assert_eq!(q.up, Some(at(KEY_1)));
    assert_eq!(view.keys[at(KEY_ESC)].neighbours.left, None);
    assert_eq!(view.keys[at(KEY_ESC)].neighbours.up, None);
}

#[test]
fn every_key_of_every_layout_is_reachable_with_the_arrow_keys() {
    let labels = us();
    for id in LayoutId::ALL {
        let view = KeyboardView::new(&Layout::builtin(id), &labels, Mappings::Identity);
        let mut seen = vec![false; view.keys.len()];
        let mut queue = VecDeque::from([0]);
        seen[0] = true;
        while let Some(at) = queue.pop_front() {
            let n = view.keys[at].neighbours;
            for next in [n.left, n.right, n.up, n.down].into_iter().flatten() {
                if !seen[next] {
                    seen[next] = true;
                    queue.push_back(next);
                }
            }
        }
        let missed: Vec<u16> = view
            .keys
            .iter()
            .zip(&seen)
            .filter(|(_, s)| !**s)
            .map(|(k, _)| k.code)
            .collect();
        assert!(missed.is_empty(), "{id:?}: unreachable keys {missed:?}");
    }
}

#[test]
fn the_chords_are_listed_with_their_keys_action_layers_and_tap_hold_warning() {
    let mut preset = nav_preset();
    preset.layers[1].keys.insert(
        KEY_W,
        Action::TapHold {
            variant: crate::preset::TapHoldVariant::TapHold,
            tap: KEY_W,
            hold: Hold::Modifier {
                modifier: Modifier::LeftShift,
            },
            tap_timeout: None,
            hold_timeout: None,
            prior_idle: None,
        },
    );
    let mut plain = Chord::new([KEY_Q, KEY_A].into(), Action::Key { code: KEY_ESC });
    plain.disabled_layers.insert(LayerId(1));
    preset.chords = vec![
        plain,
        Chord::new(
            [KEY_Q, KEY_W].into(),
            Action::LayerSwitch { layer: LayerId(1) },
        ),
    ];
    let view = KeyboardView::new(
        &Layout::builtin(LayoutId::Ansi),
        &us(),
        Mappings::Preset {
            preset: &preset,
            layer: None,
        },
    );
    assert_eq!(view.chords.len(), 2);
    assert_eq!(english(&view.chords[0].keys), "Q + A");
    assert_eq!(english(&view.chords[0].action), "Esc");
    assert_eq!(view.chords[0].layers, [true, false]);
    assert_eq!(view.chords[0].warning, None);
    assert_eq!(
        view.chords[1].warning,
        Some(Message::ChordTapHold {
            key: "W".to_owned()
        })
    );
    let editor = view.chord_editor.unwrap();
    assert_eq!(editor.targets.len(), 2);
    assert!(!editor.kinds.contains(&Kind::Reset));

    let identity = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &us(), Mappings::Identity);
    assert!(identity.chords.is_empty() && identity.chord_editor.is_none());
}
