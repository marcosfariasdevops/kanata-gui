//! The conversion of a text preset (#47, ADR 0030): what converts behaves as the text did in kanata's input simulator and
//! passes `kanata --check`; what the model lacks is refused, with every reason.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kanata_gui_convert::{Reason, convert};
use kanata_gui_core::check::{CheckOutcome, check_text};
use kanata_gui_core::kbd::generate;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::SequenceInputMode;
use kanata_gui_core::preset::{Action, Hold, LayerId, MacroStep, Modifier, Preset, TapHoldVariant};

const KANATA: &str = "/usr/local/bin/kanata";
/// Upstream's input simulator, built from the same tag beside kanata (containers/ci.Containerfile).
const SIMULATOR: &str = "/usr/local/bin/kanata_simulated_input";

/// A text with every kind of action the model has, on keys `caps a s d f j k l`, over three layers. The transparent keys of the
/// layers after the base one fall to the base layer, as the generated config has it.
const WITHIN: &str = "\
(defcfg process-unmapped-keys yes delegate-to-first-layer yes)
(defvar tap 200 hold 200)
(defalias
  nav (layer-while-held nav)
  cap (tap-hold $tap $hold esc lctl)
  one (one-shot-press 500 lsft)
  greet (macro h i 50 spc w))
(defsrc caps a s d f j k l)
(deflayer base @cap @nav b @one @greet j (layer-switch alt) XX)
(deflayer nav _ _ 1 C-S-a _ left _ _)
(deflayer alt _ _ _ _ _ _ (layer-switch base) _)
";

/// A temporary directory that is removed when it goes out of scope, a failed assertion included.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("kanata-gui-convert-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let file = self.0.join(name);
        std::fs::write(&file, text).unwrap();
        file
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What kanata sends for `script` (the simulator's key events, `d:j t:50 u:j`) with the config `text`: the events of the output
/// row of the simulator's table, in order.
fn simulate(name: &str, text: &str, script: &str) -> Vec<String> {
    assert!(
        Path::new(SIMULATOR).exists(),
        "{SIMULATOR} is missing: run this in the dev box (sh scripts/dev/box cargo test), which installs it"
    );
    let dir = Scratch::new(name);
    let config = dir.write("config.kbd", text);
    let input = dir.write("input.txt", script);
    let out = std::process::Command::new(SIMULATOR)
        .arg("-c")
        .arg(&config)
        .arg("-s")
        .arg(&input)
        .output()
        .unwrap();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "the simulator failed:\n{all}");
    let row = all
        .lines()
        .map(str::trim_start)
        .find_map(|line| line.strip_prefix("Σout"))
        .unwrap_or_else(|| panic!("no output row in the simulator's table:\n{all}"));
    row.trim_start_matches([' ', '│'])
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn refused(text: &str) -> Vec<Reason> {
    convert(text, LayoutId::Iso).unwrap_err().reasons
}

fn action_reason(reasons: &[Reason], layer: &str, key: &str) -> Option<String> {
    reasons.iter().find_map(|reason| match reason {
        Reason::Action {
            what,
            layer: at,
            key: on,
        } if at == layer && on == key => Some(what.clone()),
        _ => None,
    })
}

#[test]
fn a_text_within_the_model_becomes_the_model_s_actions() {
    let preset = convert(WITHIN, LayoutId::Iso).unwrap();
    assert!(preset.process_unmapped_keys);
    assert_eq!(preset.layers.len(), 3);
    let names: Vec<&str> = preset.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["base", "nav", "alt"]);
    let ids: Vec<LayerId> = preset.layers.iter().map(|l| l.id).collect();
    assert_eq!(ids, [LayerId(0), LayerId(1), LayerId(2)]);

    let base = &preset.layers[0].keys;
    assert_eq!(
        base.get(&58),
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
    assert_eq!(
        base.get(&30),
        Some(&Action::LayerWhileHeld { layer: LayerId(1) })
    );
    assert_eq!(base.get(&31), Some(&Action::Key { code: 48 }));
    assert_eq!(
        base.get(&32),
        Some(&Action::OneShot {
            effect: Hold::Modifier {
                modifier: Modifier::LeftShift
            },
            timeout: None,
        })
    );
    assert_eq!(
        base.get(&33),
        Some(&Action::Macro {
            steps: vec![
                MacroStep::Key { code: 35 },
                MacroStep::Key { code: 23 },
                MacroStep::Delay { ms: 50 },
                MacroStep::Key { code: 57 },
                MacroStep::Key { code: 17 },
            ]
        })
    );
    // j is its own key: passthrough, so no entry
    assert_eq!(base.get(&36), None);
    assert_eq!(
        base.get(&37),
        Some(&Action::LayerSwitch { layer: LayerId(2) })
    );
    assert_eq!(base.get(&38), Some(&Action::NoOp));

    let nav = &preset.layers[1].keys;
    assert_eq!(nav.get(&31), Some(&Action::Key { code: 2 }));
    assert_eq!(
        nav.get(&32),
        Some(&Action::KeyWithMods {
            mods: BTreeSet::from([Modifier::LeftCtrl, Modifier::LeftShift]),
            code: 30,
        })
    );
    assert_eq!(nav.get(&36), Some(&Action::Key { code: 105 }));
    // transparent keys are passthrough
    assert_eq!(nav.get(&58), None);
    assert_eq!(
        preset.layers[2].keys.get(&37),
        Some(&Action::LayerSwitch { layer: LayerId(0) })
    );
}

#[test]
fn the_generated_config_passes_kanatas_check() {
    let preset = convert(WITHIN, LayoutId::Iso).unwrap();
    let text = generate(&preset).unwrap();
    assert!(
        Path::new(KANATA).exists(),
        "{KANATA} is missing: run this in the dev box"
    );
    match check_text(Path::new(KANATA), &text).unwrap() {
        CheckOutcome::Valid { .. } => {}
        other @ CheckOutcome::Invalid { .. } => panic!("{other:?}\n{text}"),
    }
}

#[test]
fn the_generated_config_behaves_as_the_text_did_in_kanatas_simulator() {
    let preset = convert(WITHIN, LayoutId::Iso).unwrap();
    let generated = generate(&preset).unwrap();
    // each script is what a user types: a tap and a hold of the tap-hold, the layer held, the one-shot, the macro, the layer
    // switch and back, and the key that does nothing
    let scripts = [
        ("tap", "d:caps t:50 u:caps t:300"),
        ("hold", "d:caps t:400 u:caps t:50"),
        (
            "layer",
            "d:a t:20 d:j t:20 u:j t:20 d:s t:20 u:s t:20 u:a t:50",
        ),
        ("chord", "d:a t:20 d:d t:20 u:d t:20 u:a t:50"),
        ("one-shot", "d:d t:20 u:d t:20 d:s t:20 u:s t:600"),
        ("macro", "d:f t:20 u:f t:400"),
        (
            "switch",
            "d:k t:20 u:k t:20 d:j t:20 u:j t:20 d:k t:20 u:k t:20 d:j t:20 u:j t:50",
        ),
        ("nothing", "d:l t:20 u:l t:50"),
        ("passthrough", "d:j t:20 u:j t:50"),
    ];
    for (name, script) in scripts {
        let before = simulate(&format!("text-{name}"), WITHIN, script);
        let after = simulate(&format!("app-{name}"), &generated, script);
        assert_eq!(before, after, "{name}: {script}\n{generated}");
        if name != "nothing" {
            assert!(!before.is_empty(), "{name}: the simulator sent nothing");
        }
    }
}

#[test]
fn a_timing_that_is_not_the_default_stays_on_the_key() {
    let text = "(defsrc a b)\n(deflayer base (tap-hold-press 150 250 x lalt) (one-shot-press 300 (layer-while-held other)))\n(deflayer other b a)\n";
    let preset = convert(text, LayoutId::Iso).unwrap();
    assert_eq!(
        preset.layers[0].keys.get(&30),
        Some(&Action::TapHold {
            variant: TapHoldVariant::TapHoldPress,
            tap: 45,
            hold: Hold::Modifier {
                modifier: Modifier::LeftAlt
            },
            tap_timeout: Some(150),
            hold_timeout: Some(250),
            prior_idle: None,
        })
    );
    assert_eq!(
        preset.layers[0].keys.get(&48),
        Some(&Action::OneShot {
            effect: Hold::Layer { layer: LayerId(1) },
            timeout: Some(300),
        })
    );
    assert_eq!(
        preset.layers[1].keys.get(&48),
        Some(&Action::Key { code: 30 })
    );
}

const WITH_OPTIONS: &str = "(defcfg rapid-event-delay 10 allow-hardware-repeat no linux-continue-if-no-devs-found yes sequence-timeout 500 sequence-input-mode hidden-delay-type chords-v2-min-idle 20)\n(defsrc a s)\n(deflayer base s a)\n";

#[test]
fn the_options_the_model_holds_become_the_presets_defcfg() {
    let preset = convert(WITH_OPTIONS, LayoutId::Iso).unwrap();
    assert_eq!(preset.defcfg.rapid_event_delay, 10);
    assert!(preset.defcfg.drop_hardware_repeat);
    assert!(preset.defcfg.continue_if_no_devs_found);
    assert_eq!(preset.sequence_timeout, 500);
    assert_eq!(preset.chords_min_idle, 20);
    assert_eq!(
        preset.sequence_input_mode,
        SequenceInputMode::HiddenDelayType
    );
    assert_eq!(preset.defcfg.raw, []);
    assert!(preset.defcfg.check().is_ok());
}

#[test]
fn a_text_with_options_passes_check_and_behaves_the_same_in_the_simulator() {
    let preset = convert(WITH_OPTIONS, LayoutId::Iso).unwrap();
    let generated = generate(&preset).unwrap();
    match check_text(Path::new(KANATA), &generated).unwrap() {
        CheckOutcome::Valid { .. } => {}
        other @ CheckOutcome::Invalid { .. } => panic!("{other:?}\n{generated}"),
    }
    let script = "d:a t:20 u:a t:20 d:s t:20 u:s t:100";
    let before = simulate("opts-text", WITH_OPTIONS, script);
    let after = simulate("opts-app", &generated, script);
    assert_eq!(before, after, "{generated}");
    assert_ne!(before, [] as [String; 0]);
}

#[test]
fn an_option_set_to_kanatas_default_converts() {
    let text = "(defcfg sequence-timeout 1000)\n(defsrc a)\n(deflayer base b)\n";
    assert!(convert(text, LayoutId::Iso).is_ok());
}

#[test]
fn the_keyboards_to_leave_alone_come_with_the_text() {
    let text = "(defcfg linux-dev-names-exclude (\"Keyboard A\" \"Keyboard B\"))\n(defsrc a)\n(deflayer base b)\n";
    let preset = convert(text, LayoutId::Iso).unwrap();
    assert_eq!(
        preset.excluded_devices,
        BTreeSet::from(["Keyboard A".to_owned(), "Keyboard B".to_owned()])
    );
}

#[test]
fn a_form_the_model_lacks_is_refused_by_name() {
    for form in [
        "defseq",
        "defoverrides",
        "defchordsv2",
        "deffakekeys",
        "include",
    ] {
        let text = format!("(defsrc a)\n(deflayer base a)\n({form} x)\n");
        assert!(
            refused(&text).contains(&Reason::Form(form.to_owned())),
            "{form}"
        );
    }
}

#[test]
fn an_option_the_generator_owns_or_that_is_dangerous_is_refused_by_name() {
    let text =
        "(defcfg danger-enable-cmd yes concurrent-tap-hold yes)\n(defsrc a)\n(deflayer base a)\n";
    let reasons = refused(text);
    assert!(reasons.contains(&Reason::Option("danger-enable-cmd".to_owned())));
    assert!(reasons.contains(&Reason::Option("concurrent-tap-hold".to_owned())));
}

#[test]
fn a_named_option_with_a_value_the_model_cannot_hold_is_refused() {
    let text = "(defcfg linux-device-detect-mode sometimes)\n(defsrc a)\n(deflayer base a)\n";
    assert!(refused(text).contains(&Reason::Option("linux-device-detect-mode".to_owned())));
}

#[test]
fn a_text_kanata_does_not_accept_is_refused_with_its_message() {
    let reasons = refused("(defsrc a)\n(deflayer base nonsense-action)\n");
    assert!(
        matches!(reasons.as_slice(), [Reason::Invalid(message)] if !message.is_empty()),
        "{reasons:?}"
    );
    let reasons = refused("(defsrc a");
    assert!(
        matches!(reasons.as_slice(), [Reason::Invalid(_)]),
        "{reasons:?}"
    );
}

#[test]
fn an_action_the_model_lacks_is_refused_with_its_layer_and_key() {
    let tap_dance = "(defsrc a)\n(deflayer base (tap-dance-eager 200 (a b)))\n";
    assert_eq!(
        action_reason(&refused(tap_dance), "base", "a").as_deref(),
        Some("tap-dance-eager")
    );
    let fork = "(defsrc a s)\n(deflayer base s (fork a b (lsft rsft)))\n";
    assert_eq!(
        action_reason(&refused(fork), "base", "s").as_deref(),
        Some("fork")
    );
    let release = "(defsrc a)\n(deflayer base (one-shot-release 500 lsft))\n";
    assert!(
        action_reason(&refused(release), "base", "a").is_some_and(|what| what.contains("one-shot")),
    );
}

#[test]
fn every_construct_that_blocks_is_named_not_only_the_first() {
    let text = "(defcfg danger-enable-cmd yes)\n(defsrc a s d)\n(deflayer base (tap-dance-eager 200 (a b)) (fork a b (lsft rsft)) d)\n(defoverrides (a) (b))\n";
    let reasons = refused(text);
    assert!(reasons.contains(&Reason::Option("danger-enable-cmd".to_owned())));
    assert!(reasons.contains(&Reason::Form("defoverrides".to_owned())));
    assert!(action_reason(&reasons, "base", "a").is_some());
    assert!(action_reason(&reasons, "base", "s").is_some());
    assert_eq!(action_reason(&reasons, "base", "d"), None);
}

#[test]
fn a_key_the_layout_lacks_or_the_model_cannot_name_is_refused() {
    let reasons = refused("(defsrc a lpar)\n(deflayer base a lpar)\n");
    assert!(
        reasons.contains(&Reason::Key("key 179".to_owned())),
        "{reasons:?}"
    );
}

#[test]
fn a_macro_beyond_the_model_is_refused() {
    let steps = vec!["a"; 40].join(" ");
    let text = format!("(defsrc a)\n(deflayer base (macro {steps}))\n");
    let what = action_reason(&refused(&text), "base", "a").unwrap();
    assert!(what.contains("macro"), "{what}");
}

#[test]
fn a_transparent_key_needs_the_delegation_the_generator_writes_after_a_layer_switch() {
    let text = "(defsrc a b)\n(deflayer base (layer-switch two) b)\n(deflayer two _ b)\n";
    let what = action_reason(&refused(text), "two", "a").unwrap();
    assert!(what.contains("delegate-to-first-layer"), "{what}");
    let delegating = format!("(defcfg delegate-to-first-layer yes)\n{text}");
    assert!(convert(&delegating, LayoutId::Iso).is_ok());
    // with no layer-switch a transparent key falls to the base layer either way
    let held = "(defsrc a b)\n(deflayer base (layer-while-held two) b)\n(deflayer two _ b)\n";
    assert!(convert(held, LayoutId::Iso).is_ok());
}

/// A preset of one key, `f`, with `action`, as the app writes it.
fn one_key(action: Action) -> Preset {
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0].keys.insert(33, action);
    preset
}

fn tap_hold(
    variant: TapHoldVariant,
    timings: (Option<u16>, Option<u16>),
    idle: Option<u16>,
) -> Action {
    Action::TapHold {
        variant,
        tap: 30,
        hold: Hold::Modifier {
            modifier: Modifier::LeftShift,
        },
        tap_timeout: timings.0,
        hold_timeout: timings.1,
        prior_idle: idle,
    }
}

/// Every tap-hold variant with prior-idle, tap-dance and caps-word, the way the generator writes them, come back as the
/// action they were made from.
#[test]
fn what_the_generator_writes_converts_back_to_the_same_action() {
    let actions = [
        tap_hold(TapHoldVariant::TapHold, (None, None), None),
        tap_hold(
            TapHoldVariant::TapHoldPress,
            (Some(120), Some(300)),
            Some(150),
        ),
        tap_hold(TapHoldVariant::TapHoldRelease, (None, Some(250)), Some(1)),
        tap_hold(
            TapHoldVariant::TapHoldOppositeHand,
            (None, Some(250)),
            Some(100),
        ),
        tap_hold(
            TapHoldVariant::TapHoldOppositeHandRelease,
            (Some(0), None),
            None,
        ),
        Action::TapDance {
            steps: vec![
                MacroStep::Key { code: 48 },
                MacroStep::KeyWithMods {
                    mods: BTreeSet::from([Modifier::LeftShift]),
                    code: 46,
                },
            ],
            timeout: None,
        },
        Action::TapDance {
            steps: vec![MacroStep::Key { code: 48 }; 3],
            timeout: Some(350),
        },
        Action::CapsWord {
            toggle: false,
            timeout: None,
        },
        Action::CapsWord {
            toggle: true,
            timeout: Some(900),
        },
    ];
    for action in actions {
        let preset = one_key(action.clone());
        let text = generate(&preset).unwrap();
        let back = convert(&text, LayoutId::Iso).unwrap_or_else(|r| panic!("{r:?}\n{text}"));
        assert_eq!(back.layers[0].keys, preset.layers[0].keys, "{text}");
        match check_text(Path::new(KANATA), &generate(&back).unwrap()).unwrap() {
            CheckOutcome::Valid { .. } => {}
            other @ CheckOutcome::Invalid { .. } => panic!("{other:?}\n{text}"),
        }
    }
}

#[test]
fn a_tap_dance_in_a_text_behaves_the_same_once_converted() {
    let text = "(defsrc f)\n(deflayer base (tap-dance 200 (a (tap-dance 1 (b)))))\n";
    assert!(
        convert(text, LayoutId::Iso).is_err(),
        "a nested action is not a step"
    );
    let text = "(defsrc f)\n(deflayer base (tap-dance 250 (a S-b c)))\n";
    let preset = convert(text, LayoutId::Iso).unwrap();
    let generated = generate(&preset).unwrap();
    for (name, script) in [
        ("one", "d:f t:20 u:f t:400"),
        ("two", "d:f t:20 u:f t:20 d:f t:20 u:f t:400"),
        (
            "three",
            "d:f t:20 u:f t:20 d:f t:20 u:f t:20 d:f t:20 u:f t:400",
        ),
    ] {
        let before = simulate(&format!("dance-text-{name}"), text, script);
        let after = simulate(&format!("dance-app-{name}"), &generated, script);
        assert_eq!(before, after, "{name}\n{generated}");
        assert!(!before.is_empty(), "{name}");
    }
}

#[test]
fn a_tap_hold_with_prior_idle_behaves_the_same_once_converted() {
    let text = "(defsrc f a)\n(deflayer base (tap-hold-release 200 200 a lsft (require-prior-idle 150)) b)\n";
    let preset = convert(text, LayoutId::Iso).unwrap();
    assert_eq!(
        preset.layers[0].keys.get(&33),
        Some(&tap_hold(
            TapHoldVariant::TapHoldRelease,
            (None, None),
            Some(150)
        ))
    );
    let generated = generate(&preset).unwrap();
    for (name, script) in [
        ("tap", "d:f t:50 u:f t:300"),
        ("hold", "d:f t:400 u:f t:50"),
        (
            "fast",
            "d:a t:20 u:a t:20 d:f t:20 d:a t:20 u:a t:20 u:f t:300",
        ),
        ("roll", "d:f t:20 d:a t:20 u:a t:20 u:f t:300"),
    ] {
        let before = simulate(&format!("idle-text-{name}"), text, script);
        let after = simulate(&format!("idle-app-{name}"), &generated, script);
        assert_eq!(before, after, "{name}\n{generated}");
    }
}

#[test]
fn the_opposite_hand_forms_come_with_their_defhands_and_nothing_else_of_kanatas() {
    let own = generate(&one_key(tap_hold(
        TapHoldVariant::TapHoldOppositeHand,
        (None, None),
        None,
    )))
    .unwrap();
    assert!(convert(&own, LayoutId::Iso).is_ok());
    // another split of the keys is not the layout's
    let other = own.replace("(left esc ", "(left ");
    assert_ne!(other, own);
    let reasons = refused(&other);
    assert!(
        reasons
            .iter()
            .any(|r| matches!(r, Reason::Form(form) if form.contains("defhands"))),
        "{reasons:?}"
    );
    // an option the model has no place for
    let tuned = own.replace(
        "(tap-hold-opposite-hand 200 a lsft",
        "(tap-hold-opposite-hand 200 a lsft (same-hand hold)",
    );
    assert_ne!(tuned, own);
    let reasons = refused(&tuned);
    assert!(
        action_reason(&reasons, "base", "f").is_some(),
        "{reasons:?}"
    );
}

#[test]
fn a_tap_dance_that_the_model_lacks_and_a_caps_word_with_its_own_keys_are_refused() {
    let eager = refused("(defsrc f)\n(deflayer base (tap-dance-eager 200 (a b)))\n");
    assert_eq!(
        action_reason(&eager, "base", "f").as_deref(),
        Some("tap-dance-eager")
    );
    let custom = refused("(defsrc f)\n(deflayer base (caps-word-custom 2000 (a b) (c)))\n");
    assert_eq!(
        action_reason(&custom, "base", "f").as_deref(),
        Some("caps-word-custom")
    );
}
