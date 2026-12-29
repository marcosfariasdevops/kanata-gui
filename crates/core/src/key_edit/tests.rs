use super::*;
use crate::keyboard::{KeyboardView, Mappings};
use crate::layout::{Layout, LayoutId};
use crate::preset::{Preset, TapHoldTimings, TapHoldVariant};
use crate::xkb::{Labels, Names};

fn labels() -> Labels {
    Labels::compute(&Names::fallback()).unwrap()
}

const KEY_A: u16 = 30;
const KEY_B: u16 = 48;
const KEY_CAPSLOCK: u16 = 58;

/// A preset with the layers base and nav, a key of each set.
fn preset() -> (Preset, LayerId) {
    let mut p = Preset::new(LayoutId::Ansi);
    let nav = p.add_layer("nav").unwrap();
    p.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav });
    p.layers[1].keys.insert(KEY_A, Action::NoOp);
    (p, nav)
}

fn view(preset: &Preset, layer: Option<LayerId>) -> KeyboardView {
    KeyboardView::new(
        &Layout::builtin(LayoutId::Ansi),
        &labels(),
        Mappings::Preset { preset, layer },
    )
}

fn every_action(nav: LayerId) -> Vec<Action> {
    vec![
        Action::Key { code: KEY_B },
        Action::KeyWithMods {
            mods: [Modifier::LeftCtrl, Modifier::RightAlt].into(),
            code: KEY_B,
        },
        Action::NoOp,
        Action::LayerWhileHeld { layer: nav },
        Action::LayerSwitch { layer: nav },
        Action::TapHold {
            variant: TapHoldVariant::TapHoldPress,
            tap: KEY_B,
            hold: Hold::Modifier {
                modifier: Modifier::RightShift,
            },
            tap_timeout: Some(150),
            hold_timeout: None,
            prior_idle: None,
        },
        Action::TapHold {
            variant: TapHoldVariant::TapHoldRelease,
            tap: KEY_B,
            hold: Hold::Layer { layer: nav },
            tap_timeout: None,
            hold_timeout: Some(300),
            prior_idle: None,
        },
        Action::TapHold {
            variant: TapHoldVariant::TapHoldOppositeHand,
            tap: KEY_A,
            hold: Hold::Modifier {
                modifier: Modifier::LeftShift,
            },
            tap_timeout: None,
            hold_timeout: Some(180),
            prior_idle: Some(150),
        },
        Action::TapHold {
            variant: TapHoldVariant::TapHoldOppositeHandRelease,
            tap: KEY_A,
            hold: Hold::Layer { layer: nav },
            tap_timeout: Some(0),
            hold_timeout: None,
            prior_idle: None,
        },
        Action::TapDance {
            steps: vec![
                MacroStep::Key { code: KEY_A },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftCtrl].into(),
                    code: KEY_B,
                },
            ],
            timeout: Some(300),
        },
        Action::CapsWord {
            toggle: false,
            timeout: None,
        },
        Action::CapsWord {
            toggle: true,
            timeout: Some(1200),
        },
        Action::Macro {
            steps: vec![
                MacroStep::Key { code: KEY_B },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftCtrl, Modifier::LeftShift].into(),
                    code: KEY_A,
                },
                MacroStep::Delay { ms: 250 },
            ],
        },
        Action::OneShot {
            effect: Hold::Modifier {
                modifier: Modifier::LeftShift,
            },
            timeout: None,
        },
        Action::OneShot {
            effect: Hold::Layer { layer: nav },
            timeout: Some(900),
        },
        Action::Unicode { codepoint: 0x1F686 },
        Action::MouseButton {
            button: MouseButton::Forward,
        },
        Action::MouseWheel {
            direction: MouseDirection::Left,
            interval: None,
            distance: Some(240),
        },
        Action::MouseMove {
            direction: MouseDirection::Down,
            interval: Some(3),
            distance: None,
        },
        Action::Passthrough,
    ]
}

#[test]
fn every_action_survives_the_choice_and_json() {
    let (_, nav) = preset();
    for action in every_action(nav) {
        let choice = Choice::of(&action);
        assert_eq!(choice.action(), Some(action.clone()), "{action:?}");
        let json = serde_json::to_string(&choice.action().unwrap()).unwrap();
        assert_eq!(serde_json::from_str::<Action>(&json).unwrap(), action);
    }
}

#[test]
fn the_panel_opens_on_the_keys_own_action_on_the_shown_layer() {
    let (p, nav) = preset();
    let base = view(&p, None);
    let panel = Panel::open(&base, KEY_CAPSLOCK).unwrap();
    assert_eq!(panel.kanata_name, "caps");
    assert_eq!(panel.layer, "base");
    assert_eq!(panel.choice.kind, Kind::LayerWhileHeld);
    assert_eq!(panel.editor.reset, Message::ResetBase);
    assert_eq!(
        panel.editor.targets,
        [Target {
            id: nav,
            name: "nav".to_owned()
        }]
    );

    // on nav, a key the layer leaves transparent opens on the reset, though the base layer remaps it
    let on_nav = view(&p, Some(nav));
    let caps = Panel::open(&on_nav, KEY_CAPSLOCK).unwrap();
    assert_eq!(
        (caps.choice.kind, caps.layer.as_str()),
        (Kind::Reset, "nav")
    );
    assert_eq!(caps.editor.reset, Message::ResetLayer);
    assert_eq!(caps.editor.targets[0].name, "base");
    assert_eq!(
        Panel::open(&on_nav, KEY_A).unwrap().choice.kind,
        Kind::Disable
    );
    assert!(Panel::open(&on_nav, 999).is_none());
}

#[test]
fn layer_actions_are_offered_only_with_another_layer() {
    let p = Preset::new(LayoutId::Ansi);
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(
        panel.editor.kinds,
        [
            Kind::Reset,
            Kind::Key,
            Kind::KeyWithMods,
            Kind::Macro,
            Kind::Unicode,
            Kind::TapHold,
            Kind::TapDance,
            Kind::OneShot,
            Kind::CapsWord,
            Kind::Leader,
            Kind::MouseButton,
            Kind::MouseWheel,
            Kind::MouseMove,
            Kind::Disable,
        ]
    );
    panel.set_kind(Kind::LayerSwitch);
    assert_eq!(panel.choice.kind, Kind::Reset);
    let (p, _) = preset();
    assert_eq!(
        Panel::open(&view(&p, None), KEY_A)
            .unwrap()
            .editor
            .kinds
            .len(),
        16
    );
}

#[test]
fn a_choice_is_complete_only_with_what_its_kind_needs() {
    let (p, nav) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(panel.action(), Some(Action::Passthrough));
    panel.set_kind(Kind::Key);
    assert_eq!(panel.action(), None, "no output key yet");
    assert!(!panel.pick(999), "a key kanata has no name for");
    assert!(panel.pick(KEY_B));
    assert_eq!(panel.action(), Some(Action::Key { code: KEY_B }));
    panel.set_kind(Kind::KeyWithMods);
    assert_eq!(panel.action(), None, "no modifier yet");
    panel.toggle(Modifier::LeftShift);
    panel.toggle(Modifier::LeftCtrl);
    panel.toggle(Modifier::LeftShift);
    assert_eq!(
        panel.action(),
        Some(Action::KeyWithMods {
            mods: [Modifier::LeftCtrl].into(),
            code: KEY_B
        })
    );
    // a layer kind points at the first other layer, and only at another layer
    panel.set_kind(Kind::LayerSwitch);
    assert_eq!(panel.action(), Some(Action::LayerSwitch { layer: nav }));
    panel.set_layer(LayerId(0));
    assert_eq!(
        panel.choice.layer,
        Some(nav),
        "the shown layer is no target"
    );
    panel.set_kind(Kind::Disable);
    assert_eq!(panel.action(), Some(Action::NoOp));
    // the values of the other kinds stay
    panel.set_kind(Kind::Key);
    assert_eq!(panel.action(), Some(Action::Key { code: KEY_B }));
}

#[test]
fn a_pressed_key_is_its_xkb_keycode_less_eight() {
    let p = Preset::new(LayoutId::Ansi);
    let base = view(&p, None);
    let mut panel = Panel::open(&base, KEY_A).unwrap();
    panel.set_kind(Kind::Key);
    assert!(!panel.press(0), "no keycode, as on a platform without one");
    assert!(panel.press(u32::from(KEY_B) + 8));
    assert_eq!(panel.choice.key, Some(KEY_B));
    assert_eq!(
        panel.output(),
        Some(
            base.keys
                .iter()
                .find(|k| k.code == KEY_B)
                .unwrap()
                .label
                .clone()
        )
    );
}

#[test]
fn the_panel_follows_a_new_view_and_closes_when_its_layer_goes() {
    let (mut p, nav) = preset();
    let mut panel = Panel::open(&view(&p, Some(nav)), KEY_A).unwrap();
    panel.set_kind(Kind::LayerSwitch);
    p.rename_layer(LayerId(0), "main").unwrap();
    assert!(panel.follow(&view(&p, Some(nav))));
    assert_eq!(panel.editor.targets[0].name, "main");
    assert_eq!(panel.choice.kind, Kind::LayerSwitch);
    assert!(!panel.follow(&view(&p, None)), "another layer is shown");
    // the layer a layer action points at goes, another stays: the action points at the first target
    let sym = p.add_layer("sym").unwrap();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::LayerSwitch);
    assert_eq!(panel.choice.layer, Some(nav));
    let mut fewer = p.clone();
    fewer.delete_layer(nav).unwrap();
    assert!(panel.follow(&view(&fewer, None)));
    assert_eq!(panel.action(), Some(Action::LayerSwitch { layer: sym }));
    p.delete_layer(sym).unwrap();
    // the last other layer gone: the layer kinds are no longer offered
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::LayerWhileHeld);
    p.delete_layer(nav).unwrap();
    assert!(panel.follow(&view(&p, None)));
    assert_eq!(panel.choice.kind, Kind::Reset);
}

#[test]
fn no_panel_without_an_app_preset() {
    let text = KeyboardView::new(&Layout::builtin(LayoutId::Ansi), &labels(), Mappings::Text);
    assert!(text.editor.is_none());
    assert!(Panel::open(&text, KEY_A).is_none());
    assert_eq!(Panel::modifier_names().len(), MODIFIERS.len());
}

#[test]
fn a_tap_hold_needs_a_tap_key_and_what_it_holds() {
    let (p, nav) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::TapHold);
    assert_eq!(panel.action(), None, "no tap key yet");
    assert!(panel.pick(KEY_B));
    // the first modifier, with the variant of kanata's plain tap-hold and the preset's timings
    assert_eq!(
        panel.action(),
        Some(Action::TapHold {
            variant: TapHoldVariant::TapHold,
            tap: KEY_B,
            hold: Hold::Modifier {
                modifier: Modifier::LeftCtrl
            },
            tap_timeout: None,
            hold_timeout: None,
            prior_idle: None,
        })
    );
    assert!(!panel.wants_layer());
    panel.set_variant(TapHoldVariant::TapHoldRelease);
    panel.set_hold_modifier(Modifier::RightAlt);
    panel.set_tap_timeout(Some(0));
    panel.set_hold_timeout(Some(0));
    assert_eq!(panel.hold_timeout(), 1, "kanata takes no hold timeout of 0");
    assert_eq!(panel.tap_timeout(), 0);
    // a hold of a layer points at the first other layer
    panel.set_hold(HoldChoice::Layer);
    assert!(panel.wants_layer());
    assert_eq!(
        panel.action(),
        Some(Action::TapHold {
            variant: TapHoldVariant::TapHoldRelease,
            tap: KEY_B,
            hold: Hold::Layer { layer: nav },
            tap_timeout: Some(0),
            hold_timeout: Some(1),
            prior_idle: None,
        })
    );
    // the timings go back to the preset's
    panel.set_tap_timeout(None);
    panel.set_hold_timeout(None);
    assert_eq!(
        (panel.tap_timeout(), panel.hold_timeout()),
        (200, 200),
        "the defaults of a preset that sets none"
    );
    // the edit of an existing tap-hold opens on it
    let mut p = p;
    let action = panel.action().unwrap();
    p.layers[0].keys.insert(KEY_A, action.clone());
    let opened = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(opened.choice.kind, Kind::TapHold);
    assert_eq!(opened.action(), Some(action));
}

#[test]
fn a_tap_hold_cannot_hold_a_layer_there_is_none_to_point_at() {
    let p = Preset::new(LayoutId::Ansi);
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(panel.editor.holds, [HoldChoice::Modifier]);
    panel.set_kind(Kind::TapHold);
    panel.set_hold(HoldChoice::Layer);
    assert_eq!(panel.choice.hold, HoldChoice::Modifier);
    assert!(!panel.wants_layer());
}

#[test]
fn the_panel_shows_the_timings_of_the_preset() {
    let mut p = Preset::new(LayoutId::Ansi);
    p.tap_hold = TapHoldTimings {
        tap_timeout: 120,
        hold_timeout: 180,
    };
    let panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!((panel.tap_timeout(), panel.hold_timeout()), (120, 180));
}

#[test]
fn a_macro_is_built_changed_moved_and_cut_step_by_step() {
    let (p, _) = preset();
    let v = view(&p, None);
    let mut panel = Panel::open(&v, KEY_A).unwrap();
    panel.set_kind(Kind::Macro);
    assert!(Kind::Macro.wants_key() && Kind::Macro.wants_modifiers());
    assert_eq!(panel.action(), None, "a macro with no step is not complete");
    assert!(!panel.add_key_step(), "no key is picked");
    assert!(panel.pick(KEY_B));
    assert!(panel.add_key_step());
    panel.toggle(Modifier::LeftShift);
    assert!(panel.pick(KEY_A));
    assert!(panel.add_key_step());
    panel.set_delay(300);
    assert!(panel.add_delay_step());
    assert_eq!(
        panel.action(),
        Some(Action::Macro {
            steps: vec![
                MacroStep::Key { code: KEY_B },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftShift].into(),
                    code: KEY_A
                },
                MacroStep::Delay { ms: 300 },
            ]
        })
    );
    assert_eq!(panel.steps().len(), 3);
    assert_eq!(panel.steps()[2], Message::MacroDelayStep { ms: 300 });
}

#[test]
fn a_macros_steps_are_moved_changed_and_cut() {
    let (p, _) = preset();
    let v = view(&p, None);
    let mut panel = Panel::open(&v, KEY_A).unwrap();
    panel.set_kind(Kind::Macro);
    assert!(panel.pick(KEY_B));
    assert!(panel.add_key_step());
    panel.toggle(Modifier::LeftShift);
    assert!(panel.pick(KEY_A));
    assert!(panel.add_key_step());
    panel.set_delay(300);
    assert!(panel.add_delay_step());
    panel.toggle(Modifier::LeftShift);

    // a step is moved earlier or later, not past an end
    assert!(panel.move_step(2, false));
    assert!(!panel.move_step(0, false) && !panel.move_step(2, true));
    assert!(!panel.move_step(9, false) && !panel.move_step(9, true));
    assert_eq!(panel.choice.steps[1], MacroStep::Delay { ms: 300 });
    assert!(panel.move_step(0, true));
    assert_eq!(panel.choice.steps[1], MacroStep::Key { code: KEY_B });

    // a key step takes the key and modifiers now set, a delay the delay now set
    assert!(panel.pick(KEY_CAPSLOCK));
    assert!(panel.change_step(1));
    assert_eq!(panel.choice.steps[1], MacroStep::Key { code: KEY_CAPSLOCK });
    panel.set_delay(40);
    assert!(panel.change_step(0));
    assert_eq!(panel.choice.steps[0], MacroStep::Delay { ms: 40 });
    assert!(!panel.change_step(3));

    // a step is cut out
    assert!(panel.remove_step(0));
    assert!(!panel.remove_step(2));
    assert_eq!(panel.choice.steps.len(), 2);
    // and the macro survives a panel opened on it
    let mut p = p;
    p.layers[0].keys.insert(KEY_A, panel.action().unwrap());
    let opened = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(opened.choice.kind, Kind::Macro);
    assert_eq!(opened.action(), panel.action());
}

#[test]
fn selecting_a_step_loads_it_into_the_fields() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::Macro);
    panel.choice.steps = vec![
        MacroStep::Delay { ms: 420 },
        MacroStep::KeyWithMods {
            mods: [Modifier::LeftShift].into(),
            code: KEY_B,
        },
        MacroStep::Key { code: KEY_A },
    ];
    assert!(panel.select_step(0));
    assert_eq!(panel.choice.delay, 420);
    assert!(panel.select_step(1));
    assert_eq!(panel.choice.key, Some(KEY_B));
    assert_eq!(panel.choice.mods, [Modifier::LeftShift].into());
    assert!(panel.select_step(2));
    assert_eq!(panel.choice.key, Some(KEY_A));
    assert!(panel.choice.mods.is_empty());
    assert!(!panel.select_step(3));
}

#[test]
fn a_macro_stops_at_its_limits() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::Macro);
    assert!(panel.pick(KEY_B));
    for _ in 0..MACRO_MAX_STEPS {
        assert!(!panel.macro_is_full());
        assert!(panel.add_key_step());
    }
    assert!(panel.macro_is_full());
    assert!(!panel.add_key_step() && !panel.add_delay_step());
    assert_eq!(panel.choice.steps.len(), MACRO_MAX_STEPS);
    assert!(panel.action().is_some());
    // a delay is kept from 1 to the longest
    panel.set_delay(0);
    assert_eq!(panel.choice.delay, 1);
    panel.set_delay(u16::MAX);
    assert_eq!(panel.choice.delay, MACRO_MAX_DELAY_MS);
    assert_eq!(
        Panel::macro_limits(),
        Message::MacroLimits {
            steps: 32,
            delay: 5000
        }
    );
}

#[test]
fn a_one_shot_needs_only_what_it_applies() {
    let (p, nav) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::OneShot);
    assert!(!panel.choice.kind.wants_key());
    // the first modifier, with the preset's timeout
    assert_eq!(
        panel.action(),
        Some(Action::OneShot {
            effect: Hold::Modifier {
                modifier: Modifier::LeftCtrl
            },
            timeout: None,
        })
    );
    assert!(!panel.wants_layer());
    panel.set_hold_modifier(Modifier::RightShift);
    panel.set_one_shot_timeout(Some(0));
    assert_eq!(panel.one_shot_timeout(), 1, "kanata takes no timeout of 0");
    // a layer is the first other layer
    panel.set_hold(HoldChoice::Layer);
    assert!(panel.wants_layer());
    assert_eq!(
        panel.action(),
        Some(Action::OneShot {
            effect: Hold::Layer { layer: nav },
            timeout: Some(1),
        })
    );
    // back to the preset's timeout
    panel.set_one_shot_timeout(None);
    assert_eq!(panel.one_shot_timeout(), 500);
    // the edit of an existing one-shot opens on it
    let mut p = p;
    let action = panel.action().unwrap();
    p.layers[0].keys.insert(KEY_A, action.clone());
    let opened = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(opened.choice.kind, Kind::OneShot);
    assert_eq!(opened.action(), Some(action));
    // and the key goes back to its default
    let mut opened = opened;
    opened.set_kind(Kind::Reset);
    assert_eq!(opened.action(), Some(Action::Passthrough));
}

#[test]
fn the_panel_shows_the_one_shot_timeout_of_the_preset() {
    let mut p = Preset::new(LayoutId::Ansi);
    p.one_shot_timeout = 750;
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::OneShot);
    assert_eq!(panel.one_shot_timeout(), 750);
}

#[test]
fn own_timings_are_those_of_the_kind_only() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert!(!panel.has_own_timings());
    // a one-shot's timeout does not count for a tap-hold, nor a tap-hold's for a one-shot
    panel.set_kind(Kind::OneShot);
    panel.set_one_shot_timeout(Some(300));
    assert!(panel.has_own_timings());
    panel.set_kind(Kind::TapHold);
    assert!(!panel.has_own_timings());
    panel.set_hold_timeout(Some(300));
    assert!(panel.has_own_timings());
    panel.set_kind(Kind::OneShot);
    panel.set_one_shot_timeout(None);
    assert!(!panel.has_own_timings());
    panel.set_kind(Kind::Key);
    assert!(!panel.has_own_timings());
}

#[test]
fn a_tap_hold_can_be_an_opposite_hand_that_waits_for_typing_to_pause() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::TapHold);
    assert!(panel.pick(KEY_A));
    panel.set_variant(TapHoldVariant::TapHoldOppositeHand);
    panel.set_prior_idle(150);
    assert!(panel.has_own_timings());
    assert!(matches!(
        panel.action(),
        Some(Action::TapHold {
            variant: TapHoldVariant::TapHoldOppositeHand,
            prior_idle: Some(150),
            ..
        })
    ));
    // 0 turns it off, which is not a time of its own
    panel.set_prior_idle(0);
    assert_eq!(panel.choice.prior_idle, None);
    assert!(!panel.has_own_timings());
    assert_eq!(
        variant_message(TapHoldVariant::TapHoldOppositeHand),
        Message::VariantTapHoldOppositeHand
    );
}

#[test]
fn a_tap_dance_is_built_from_two_or_more_keys_and_no_delay() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::TapDance);
    assert!(!panel.has_delays());
    assert_eq!(panel.action(), None, "no steps yet");
    assert!(panel.pick(KEY_A));
    assert!(panel.add_key_step());
    assert_eq!(panel.action(), None, "one tap is no dance");
    assert!(panel.pick(KEY_B));
    panel.toggle(Modifier::LeftCtrl);
    assert!(panel.add_key_step());
    assert_eq!(
        panel.action(),
        Some(Action::TapDance {
            steps: vec![
                MacroStep::Key { code: KEY_A },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftCtrl].into(),
                    code: KEY_B
                }
            ],
            timeout: None,
        })
    );
    assert!(!panel.add_delay_step(), "a tap-dance has no delays");
    assert_eq!(panel.dance_timeout(), crate::preset::TAP_DANCE_TIMEOUT);
    panel.set_dance_timeout(Some(0));
    assert_eq!(panel.dance_timeout(), 1);
    assert!(panel.has_own_timings());
    // moved and cut like a macro's, and apart from the macro's own steps
    assert!(panel.move_step(0, true));
    assert_eq!(panel.choice.steps, []);
    assert!(panel.remove_step(0));
    assert_eq!(panel.action(), None);
    // it stops at its most
    for _ in 0..TAP_DANCE_MAX_STEPS {
        panel.add_key_step();
    }
    assert!(panel.macro_is_full());
    assert!(!panel.add_key_step());
    assert_eq!(panel.choice.dance.len(), TAP_DANCE_MAX_STEPS);
}

#[test]
fn a_caps_word_is_complete_and_keeps_its_toggle_and_timeout() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    panel.set_kind(Kind::CapsWord);
    assert!(!panel.wants_layer() && !Kind::CapsWord.wants_key());
    assert_eq!(
        panel.action(),
        Some(Action::CapsWord {
            toggle: false,
            timeout: None
        })
    );
    assert_eq!(panel.caps_timeout(), crate::preset::CAPS_WORD_TIMEOUT);
    panel.set_caps_toggle(true);
    panel.set_caps_timeout(Some(0));
    assert_eq!(
        panel.action(),
        Some(Action::CapsWord {
            toggle: true,
            timeout: Some(1)
        })
    );
    assert!(panel.has_own_timings());
}

#[test]
fn a_unicode_action_needs_a_character_a_key_may_type() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_B).unwrap();
    panel.set_kind(Kind::Unicode);
    assert!(!panel.choice.kind.wants_key());
    assert_eq!(panel.action(), None, "no character yet");
    assert_eq!(
        (panel.unicode_text(), panel.unicode_code()),
        (String::new(), String::new())
    );
    assert!(panel.set_unicode_text("🚆"));
    assert_eq!(panel.action(), Some(Action::Unicode { codepoint: 0x1F686 }));
    assert_eq!(
        (panel.unicode_text(), panel.unicode_code()),
        ("🚆".to_owned(), "U+1F686".to_owned())
    );
    // the code works as well, and a bad text leaves none chosen
    assert!(panel.set_unicode_text("U+e1"));
    assert_eq!(panel.action(), Some(Action::Unicode { codepoint: 0xE1 }));
    assert_eq!(panel.unicode_code(), "U+00E1");
    assert!(!panel.set_unicode_text("ab"));
    assert_eq!(panel.action(), None);
    assert!(!panel.set_unicode_text("U+D800"));
    assert_eq!(panel.action(), None);
    // the panel opens on an existing one
    let mut p = p;
    p.layers[0]
        .keys
        .insert(KEY_B, Action::Unicode { codepoint: 0x263A });
    let opened = Panel::open(&view(&p, None), KEY_B).unwrap();
    assert_eq!(opened.choice.kind, Kind::Unicode);
    assert_eq!(opened.unicode_text(), "☺");
    assert!(!opened.has_own_timings());
}

#[test]
fn the_panel_says_what_a_unicode_action_needs() {
    assert_eq!(Panel::unicode_limitation(), Message::UnicodeLimitation);
}

#[test]
fn a_mouse_button_needs_nothing_but_the_button() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_B).unwrap();
    panel.set_kind(Kind::MouseButton);
    assert_eq!(
        panel.action(),
        Some(Action::MouseButton {
            button: MouseButton::Left
        })
    );
    for button in MouseButton::ALL {
        panel.set_button(button);
        assert_eq!(panel.action(), Some(Action::MouseButton { button }));
    }
    assert!(!Kind::MouseButton.is_pointer());
}

#[test]
fn a_wheel_and_a_pointer_action_take_the_presets_values_or_their_own() {
    let mut p = Preset::new(LayoutId::Ansi);
    p.mouse = MouseTimings {
        wheel_interval: 40,
        wheel_distance: 360,
        move_interval: 7,
        move_distance: 5,
    };
    let mut panel = Panel::open(&view(&p, None), KEY_B).unwrap();
    panel.set_kind(Kind::MouseWheel);
    assert!(panel.choice.kind.is_pointer());
    assert_eq!((panel.mouse_interval(), panel.mouse_distance()), (40, 360));
    assert!(!panel.has_own_timings());
    panel.set_direction(MouseDirection::Right);
    assert_eq!(
        panel.action(),
        Some(Action::MouseWheel {
            direction: MouseDirection::Right,
            interval: None,
            distance: None,
        })
    );
    panel.set_mouse_interval(Some(0));
    panel.set_mouse_distance(Some(u16::MAX));
    assert_eq!(
        (panel.mouse_interval(), panel.mouse_distance()),
        (1, MOUSE_MAX_DISTANCE),
        "kanata takes no interval of 0, and no distance past the limit"
    );
    assert!(panel.has_own_timings());
    // the pointer has values of its own kind
    panel.set_kind(Kind::MouseMove);
    assert_eq!((panel.mouse_interval(), panel.mouse_distance()), (7, 5));
    assert!(!panel.has_own_timings());
    panel.set_mouse_distance(Some(12));
    assert_eq!(
        panel.action(),
        Some(Action::MouseMove {
            direction: MouseDirection::Right,
            interval: None,
            distance: Some(12),
        })
    );
    // back to the preset's
    panel.clear_mouse_timings();
    assert!(!panel.has_own_timings());
    assert_eq!((panel.mouse_interval(), panel.mouse_distance()), (7, 5));
    panel.set_kind(Kind::MouseWheel);
    assert_eq!((panel.mouse_interval(), panel.mouse_distance()), (40, 360));
    // a kind that is not a pointer takes none
    panel.set_kind(Kind::Key);
    panel.set_mouse_interval(Some(9));
    assert!(!panel.has_own_timings());
}

#[test]
fn a_chord_panel_offers_every_layer_and_no_reset_and_gives_a_chord_change() {
    let (mut p, nav) = preset();
    let jk: BTreeSet<u16> = [36, 37].into();
    let v = view(&p, Some(nav));
    let mut panel = Panel::new_chord(&v, &jk).unwrap();
    assert_eq!(panel.title(String::new()), Message::ChordEditTitle);
    assert_eq!(panel.kanata_name, "j k");
    assert!(!panel.editor.kinds.contains(&Kind::Reset));
    assert_eq!(panel.editor.targets.len(), 2);
    assert_eq!(panel.choice.kind, Kind::Key);
    assert_eq!(panel.outcome(), None);
    assert!(panel.pick(KEY_B));
    assert_eq!(panel.take_change(), None, "a chord is not a single key");
    let added = ChordChange::Add {
        keys: jk.clone(),
        action: Action::Key { code: KEY_B },
    };
    assert_eq!(panel.outcome(), Some(Outcome::Chord(added.clone())));

    p.change_chord(added).unwrap();
    let v = view(&p, None);
    let mut open = Panel::open_chord(&v, 0).unwrap();
    assert_eq!(open.choice.kind, Kind::Key);
    open.set_kind(Kind::LayerSwitch);
    open.set_layer(LayerId(0));
    assert_eq!(
        open.outcome(),
        Some(Outcome::Chord(ChordChange::Action {
            at: 0,
            action: Action::LayerSwitch { layer: LayerId(0) }
        }))
    );
    assert!(open.follow(&v));
    assert!(Panel::open_chord(&v, 1).is_none());

    // the chord is gone: the panel closes
    p.change_chord(ChordChange::Remove { at: 0 }).unwrap();
    assert!(!open.follow(&view(&p, None)));
    assert!(panel.follow(&view(&p, None)));
}

#[test]
fn a_key_panel_gives_the_keys_change() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert!(matches!(
        panel.title(String::new()),
        Message::KeyEditTitleOf { .. }
    ));
    panel.set_kind(Kind::Disable);
    assert_eq!(
        panel.outcome(),
        Some(Outcome::Key {
            code: KEY_A,
            action: Action::NoOp
        })
    );
}

#[test]
fn a_sequence_panel_offers_no_leader_and_gives_a_sequence_change() {
    let (mut p, _) = preset();
    let kj = vec![37, 36];
    let v = view(&p, None);
    assert!(v.editor.as_ref().unwrap().kinds.contains(&Kind::Leader));
    let mut panel = Panel::new_sequence(&v, &kj).unwrap();
    assert_eq!(panel.title(String::new()), Message::SequenceEditTitle);
    assert_eq!(panel.kanata_name, "k j");
    assert!(!panel.editor.kinds.contains(&Kind::Leader));
    assert!(!panel.editor.kinds.contains(&Kind::Reset));
    assert!(panel.pick(KEY_B));
    assert_eq!(panel.take_change(), None, "a sequence is not a single key");
    let added = SequenceChange::Add {
        keys: kj,
        action: Action::Key { code: KEY_B },
    };
    assert_eq!(panel.outcome(), Some(Outcome::Sequence(added.clone())));

    p.change_sequence(added).unwrap();
    let v = view(&p, None);
    assert_eq!(v.sequences_note, Some(Message::SequencesNoLeader));
    let mut open = Panel::open_sequence(&v, 0).unwrap();
    open.set_kind(Kind::Disable);
    assert_eq!(
        open.outcome(),
        Some(Outcome::Sequence(SequenceChange::Action {
            at: 0,
            action: Action::NoOp
        }))
    );
    p.layers[0].keys.insert(KEY_A, Action::Leader);
    let v = view(&p, None);
    assert_eq!(v.sequences_note, None);
    assert!(open.follow(&v));
    let leader = Panel::open(&v, KEY_A).unwrap();
    assert_eq!(leader.choice.kind, Kind::Leader);
    assert_eq!(leader.action(), Some(Action::Leader));
}

#[test]
fn a_recording_makes_steps_of_the_keys_typed_with_the_modifiers_held() {
    const XKB: u32 = 8;
    const KEY_LEFTSHIFT: u16 = 42;
    const KEY_LEFTCTRL: u16 = 29;
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    // not a macro: nothing is recorded
    assert!(!panel.record_press(u32::from(KEY_B) + XKB));
    panel.set_kind(Kind::Macro);
    panel.reset_recorder();
    // b, then Shift+a, then Ctrl alone
    assert!(panel.record_press(u32::from(KEY_B) + XKB));
    assert!(!panel.record_release(u32::from(KEY_B) + XKB));
    assert!(!panel.record_press(u32::from(KEY_LEFTSHIFT) + XKB));
    assert!(panel.record_press(u32::from(KEY_A) + XKB));
    assert!(!panel.record_release(u32::from(KEY_A) + XKB));
    assert!(!panel.record_release(u32::from(KEY_LEFTSHIFT) + XKB));
    assert!(!panel.record_press(u32::from(KEY_LEFTCTRL) + XKB));
    assert!(panel.record_release(u32::from(KEY_LEFTCTRL) + XKB));
    // a keycode with no evdev code is ignored
    assert!(!panel.record_press(3));
    assert_eq!(
        panel.choice.steps,
        [
            MacroStep::Key { code: KEY_B },
            MacroStep::KeyWithMods {
                mods: [Modifier::LeftShift].into(),
                code: KEY_A
            },
            MacroStep::Key { code: KEY_LEFTCTRL },
        ]
    );
    assert_eq!(
        panel.action(),
        Some(Action::Macro {
            steps: panel.choice.steps.clone()
        })
    );
    // a full macro takes no more
    while panel.record_press(u32::from(KEY_B) + XKB) {}
    assert!(panel.macro_is_full());
}

#[test]
fn the_kinds_of_a_section_are_listed_together_and_explained() {
    let (p, _) = preset();
    let editor = Panel::open(&view(&p, None), KEY_A).unwrap().editor;
    let mut sections: Vec<Option<Section>> =
        editor.kinds.iter().map(|kind| kind.section()).collect();
    sections.dedup();
    assert_eq!(
        sections,
        [
            None,
            Some(Section::Keys),
            Some(Section::MoreUses),
            Some(Section::Layers),
            Some(Section::Mouse),
            Some(Section::Off)
        ]
    );
    for kind in &editor.kinds {
        assert_eq!(
            editor.explanation(*kind).is_none(),
            kind.section() == Some(Section::Mouse) || *kind == Kind::Leader,
            "{kind:?}"
        );
    }
    assert_eq!(editor.explanation(Kind::Reset), Some(Message::ResetBase));
}

#[test]
fn a_complete_choice_is_a_change_once() {
    let (p, nav) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    assert_eq!(panel.take_change(), None, "nothing is changed yet");
    // a key picked on a key that does its default remaps it
    assert!(panel.picks_key() && panel.pick(KEY_B));
    assert_eq!(panel.choice.kind, Kind::Key);
    assert_eq!(
        panel.take_change(),
        Some((KEY_A, Action::Key { code: KEY_B }))
    );
    assert_eq!(panel.take_change(), None, "it is on its way");
    // an incomplete choice changes nothing and says what it misses
    panel.set_kind(Kind::KeyWithMods);
    assert_eq!(
        (panel.take_change(), panel.missing()),
        (None, Some(Message::MissingModifier))
    );
    panel.set_kind(Kind::LayerSwitch);
    assert_eq!(
        panel.take_change(),
        Some((KEY_A, Action::LayerSwitch { layer: nav }))
    );
    panel.reset();
    assert_eq!(panel.take_change(), Some((KEY_A, Action::Passthrough)));
    assert_eq!(panel.missing(), None);
}

#[test]
fn an_incomplete_choice_says_what_it_misses() {
    let (p, _) = preset();
    let mut panel = Panel::open(&view(&p, None), KEY_A).unwrap();
    for (kind, missing) in [
        (Kind::Key, Message::MissingKey),
        (Kind::KeyWithMods, Message::MissingKey),
        (Kind::TapHold, Message::MissingKey),
        (Kind::Macro, Message::MissingStep),
        (Kind::TapDance, Message::MissingTaps),
        (Kind::Unicode, Message::MissingCharacter),
    ] {
        panel.set_kind(kind);
        assert_eq!(panel.missing(), Some(missing), "{kind:?}");
    }
    panel.set_kind(Kind::CapsWord);
    assert_eq!(panel.missing(), None);
    assert!(!panel.picks_key());
}

#[test]
fn the_choice_stays_on_the_panels_own_changes_and_takes_those_of_others() {
    let (p, _) = preset();
    let with = |action: Option<Action>| {
        let mut p = p.clone();
        if let Some(action) = action {
            p.layers[0].keys.insert(KEY_A, action);
        }
        view(&p, None)
    };
    let held = |ms| Action::TapHold {
        variant: TapHoldVariant::TapHold,
        tap: KEY_B,
        hold: Hold::Modifier {
            modifier: Modifier::LeftCtrl,
        },
        tap_timeout: None,
        hold_timeout: Some(ms),
        prior_idle: None,
    };
    let mut panel = Panel::open(&with(None), KEY_A).unwrap();
    panel.set_kind(Kind::TapHold);
    panel.pick(KEY_B);
    for ms in [210, 220, 230] {
        panel.set_hold_timeout(Some(ms));
        assert_eq!(panel.take_change(), Some((KEY_A, held(ms))));
    }
    // a view from before the changes, then of an older one, then of the last: the choice is the user's all along
    for shown in [None, Some(held(220)), Some(held(230))] {
        assert!(panel.follow(&with(shown)));
        assert_eq!(panel.choice.hold_timeout, Some(230));
        assert_eq!(panel.take_change(), None);
    }
    // an incomplete choice stays too
    panel.set_kind(Kind::Unicode);
    assert!(panel.follow(&with(Some(held(230)))));
    assert_eq!(panel.choice.kind, Kind::Unicode);
    // a discard: the panel shows what the key does again
    assert!(panel.follow(&with(None)));
    assert_eq!(panel.choice.kind, Kind::Reset);
    assert_eq!(panel.take_change(), None);
}

#[test]
fn the_keys_to_pick_from_are_a_category_or_what_is_searched_for() {
    let (mut p, _) = preset();
    p.layers[0].keys.insert(KEY_A, Action::Key { code: 1 });
    let base = view(&p, None);
    let mut panel = Panel::open(&base, KEY_A).unwrap();
    assert_eq!(panel.category, Category::Editing, "where the output key is");
    assert_eq!(panel.choices()[0].key.code, 1);
    panel.set_search("volume");
    assert!(panel.searches());
    let up = panel.choices()[1].key.clone();
    assert_eq!(up.code, 115);
    assert!(panel.pick(up.code));
    assert_eq!(panel.output(), Some(up.name));
    // the search outlives the view its own change makes
    assert!(panel.take_change().is_some() && panel.follow(&base));
    assert!(panel.searches());
    panel.set_category(Category::Function);
    assert!(!panel.searches());
    assert_eq!(panel.choices().len(), 24);
}
