use super::*;
use crate::kbd::generate;
use crate::layout::{Layout, LayoutId};
use crate::preset::{LayerId, SCHEMA};
use crate::text::english;

/// A preset with keys on both sides of every key a template names, and a second layer.
fn busy(layout: LayoutId) -> Preset {
    let mut p = Preset::new(layout);
    for code in [2, 30, 31, 35, 36, 39, 40, 57, 58] {
        p.layers[0].keys.insert(code, Action::Key { code: 45 });
    }
    p.layers[0].keys.insert(3, Action::NoOp);
    p.layers.push(crate::preset::Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: [(35, Action::NoOp), (58, Action::Key { code: 1 })].into(),
    });
    p
}

#[test]
fn every_key_a_template_names_is_on_every_layout() {
    for id in LayoutId::ALL {
        let layout = Layout::builtin(id);
        for template in Template::ALL {
            let preset = template.preset(id);
            for code in template.keys() {
                assert!(
                    layout.keys.iter().any(|k| k.code == code),
                    "{template:?} names the key {code}, which {id:?} has not"
                );
            }
            // the keys of a layer it adds are on the layout too, or generating would refuse the preset
            assert!(generate(&preset).is_ok(), "{template:?} on {id:?}");
            assert_eq!(preset.schema, SCHEMA);
            let json = serde_json::to_string(&preset).unwrap();
            assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), preset);
        }
    }
}

#[test]
fn a_template_sets_only_the_keys_it_names() {
    for template in Template::ALL {
        let before = busy(LayoutId::Iso);
        let mut after = before.clone();
        template.apply(&mut after);
        let named = template.keys();
        // every key of the base layer it does not name is as it was
        for code in (0..=255_u16).filter(|c| !named.contains(c)) {
            assert_eq!(
                after.layers[0].keys.get(&code),
                before.layers[0].keys.get(&code),
                "{template:?} changed the key {code}"
            );
        }
        for code in &named {
            assert_ne!(
                after.layers[0].keys.get(code),
                before.layers[0].keys.get(code),
                "{template:?} left the key {code}"
            );
        }
        // the layers there were are as they were; a template with a layer adds one
        assert_eq!(after.layers[1..before.layers.len()], before.layers[1..]);
        let added = after.layers.len() - before.layers.len();
        let layered = matches!(
            template,
            Template::NavigationLayer | Template::SpaceLayer | Template::NumbersLayer
        );
        assert_eq!(added, usize::from(layered));
        assert_eq!(after.layout, before.layout);
        assert_eq!(after.tap_hold, before.tap_hold);
        assert_eq!(after.one_shot_timeout, before.one_shot_timeout);
    }
}

#[test]
fn caps_is_esc_on_tap_and_ctrl_on_hold() {
    let p = Template::CapsEscCtrl.preset(LayoutId::Ansi);
    assert_eq!(
        p.layers[0].keys.get(&58),
        Some(&Action::TapHold {
            variant: TapHoldVariant::TapHold,
            tap: 1,
            hold: Hold::Modifier {
                modifier: Modifier::LeftCtrl
            },
            tap_timeout: None,
            hold_timeout: None,
            prior_idle: None,
        })
    );
    assert_eq!(p.layers[0].keys.len(), 1);
}

#[test]
fn the_home_row_holds_the_modifiers_mirrored_and_taps_its_own_key() {
    let p = Template::HomeRowMods.preset(LayoutId::Iso);
    let held = |code: u16| match p.layers[0].keys.get(&code) {
        Some(Action::TapHold {
            variant: TapHoldVariant::TapHoldRelease,
            tap,
            hold: Hold::Modifier { modifier },
            ..
        }) => {
            assert_eq!(*tap, code, "the key taps itself");
            *modifier
        }
        other => panic!("{code}: {other:?}"),
    };
    // A S D F, then J K L ;
    let left = [30, 31, 32, 33].map(held);
    let right = [36, 37, 38, 39].map(held);
    assert_eq!(
        left,
        [
            Modifier::LeftMeta,
            Modifier::LeftAlt,
            Modifier::LeftCtrl,
            Modifier::LeftShift
        ]
    );
    assert_eq!(
        right,
        [
            Modifier::RightShift,
            Modifier::RightCtrl,
            Modifier::LeftAlt,
            Modifier::RightMeta
        ]
    );
    assert_eq!(p.layers[0].keys.len(), 8);
    // Right Alt is AltGr on ISO and ABNT2, so no key holds it
    assert!(!p.layers[0].keys.values().any(|a| matches!(
        a,
        Action::TapHold {
            hold: Hold::Modifier {
                modifier: Modifier::RightAlt
            },
            ..
        }
    )));
    // each key has its own timings, whatever the preset's
    assert!(p.layers[0].keys.values().all(|a| matches!(
        a,
        Action::TapHold {
            tap_timeout: Some(150),
            hold_timeout: Some(200),
            ..
        }
    )));
}

#[test]
fn the_navigation_layer_is_held_on_caps_with_the_arrows_on_hjkl() {
    let p = Template::NavigationLayer.preset(LayoutId::Abnt2);
    assert_eq!(p.layers.len(), 2);
    assert_eq!(p.layers[1].name, "nav");
    assert_eq!(
        p.layers[0].keys.get(&58),
        Some(&Action::LayerWhileHeld {
            layer: p.layers[1].id
        })
    );
    let nav = &p.layers[1].keys;
    // H left, J down, K up, L right
    assert_eq!(nav.get(&35), Some(&Action::Key { code: 105 }));
    assert_eq!(nav.get(&36), Some(&Action::Key { code: 108 }));
    assert_eq!(nav.get(&37), Some(&Action::Key { code: 103 }));
    assert_eq!(nav.get(&38), Some(&Action::Key { code: 106 }));
    assert_eq!(nav.len(), 4);
}

#[test]
fn caps_and_esc_trade_places() {
    let p = Template::SwapCapsEsc.preset(LayoutId::Ansi);
    let keys: Vec<_> = p.layers[0].keys.iter().collect();
    assert_eq!(
        keys,
        [
            (&1, &Action::Key { code: 58 }),
            (&58, &Action::Key { code: 1 })
        ]
    );
}

#[test]
fn caps_word_ends_on_a_second_press_and_each_shift_is_its_own_one_shot() {
    let p = Template::CapsWord.preset(LayoutId::Ansi);
    assert_eq!(
        p.layers[0].keys.get(&58),
        Some(&Action::CapsWord {
            toggle: true,
            timeout: None
        })
    );
    let p = Template::OneShotShift.preset(LayoutId::Ansi);
    for (code, modifier) in [(42, Modifier::LeftShift), (54, Modifier::RightShift)] {
        assert_eq!(
            p.layers[0].keys.get(&code),
            Some(&Action::OneShot {
                effect: Hold::Modifier { modifier },
                timeout: None
            })
        );
    }
}

#[test]
fn the_space_and_the_numbers_layers_keep_the_key_that_holds_them() {
    for (template, code, name, keys) in [
        (Template::SpaceLayer, 57, "space", 20),
        (Template::NumbersLayer, 15, "num", 10),
    ] {
        let p = template.preset(LayoutId::Abnt2);
        assert_eq!(p.layers.len(), 2);
        assert_eq!(p.layers[1].name, name);
        assert_eq!(p.layers[1].keys.len(), keys, "a key is named twice");
        assert_eq!(
            p.layers[0].keys.get(&code),
            Some(&Action::TapHold {
                variant: TapHoldVariant::TapHoldRelease,
                tap: code,
                hold: Hold::Layer {
                    layer: p.layers[1].id
                },
                tap_timeout: None,
                hold_timeout: None,
                prior_idle: None,
            })
        );
    }
}

#[test]
fn a_second_navigation_layer_takes_another_name() {
    let mut p = Preset::new(LayoutId::Iso);
    Template::NavigationLayer.apply(&mut p);
    Template::NavigationLayer.apply(&mut p);
    let names: Vec<_> = p.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["base", "nav", "nav 2"]);
    // the base layer's Caps Lock holds the layer added last
    assert_eq!(
        p.layers[0].keys.get(&58),
        Some(&Action::LayerWhileHeld {
            layer: p.layers[2].id
        })
    );
}

#[test]
fn every_template_has_a_name_and_a_line_of_its_own() {
    let names: Vec<_> = Template::ALL.map(|t| english(&t.name())).to_vec();
    let lines: Vec<_> = Template::ALL.map(|t| english(&t.about())).to_vec();
    for list in [&names, &lines] {
        assert!(list.iter().all(|text| !text.is_empty()));
        let mut sorted = list.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), Template::ALL.len(), "{list:?}");
    }
    assert!(lines.iter().all(|line| !line.contains('\n')));
    // the home row's line warns of the misfire the variant is known for
    assert!(lines[1].contains("misfire"), "{}", lines[1]);
}

#[test]
fn every_template_name_is_a_name_a_preset_can_have() {
    for template in Template::ALL {
        let name = crate::text::show(&template.name()).text;
        assert!(crate::store::check_name(&name).is_ok(), "{name}");
    }
}
