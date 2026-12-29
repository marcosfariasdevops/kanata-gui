//! Runs the real kanata (the pinned one the dev box and CI install) on generated files.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

use kanata_gui_core::check::{CheckOutcome, check_file, check_text};
use kanata_gui_core::edits::Edits;
use kanata_gui_core::kanata::PINNED_VERSION;
use kanata_gui_core::kanata::locate::Version;
use kanata_gui_core::kbd::generate;
use kanata_gui_core::key_edit::{Kind, Panel};
use kanata_gui_core::keyboard::{KeyboardView, Mappings};
use kanata_gui_core::layout::Layout;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{
    Action, Chord, ChordRelease, Hold, Layer, LayerId, MACRO_MAX_DELAY_MS, MACRO_MAX_STEPS,
    MOUSE_MAX_DISTANCE, MacroStep, Modifier, MouseButton, MouseDirection, MouseTimings, Preset,
    Sequence, SequenceInputMode, TapHoldTimings, TapHoldVariant,
};
use kanata_gui_core::presets;
use kanata_gui_core::store::Store;
use kanata_gui_core::templates::Template;
use kanata_gui_core::xkb::{Labels, Names};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const KANATA: &str = "/usr/local/bin/kanata";
/// Upstream's input simulator, built from the same tag beside kanata (containers/ci.Containerfile).
const SIMULATOR: &str = "/usr/local/bin/kanata_simulated_input";

fn kanata() -> &'static Path {
    let p = Path::new(KANATA);
    assert!(
        p.exists(),
        "{KANATA} is missing: run this in the dev box (sh scripts/dev/box cargo test), which installs the pinned kanata"
    );
    p
}

/// A temporary directory that is removed when it goes out of scope, a failed assertion included.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("kanata-gui-it-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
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

/// A preset with every action on its first keys (codes 1..5 exist in every layout).
fn busy(layout: LayoutId) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0].keys = BTreeMap::from([
        (2, Action::Key { code: 30 }),
        (
            3,
            Action::KeyWithMods {
                mods: [Modifier::LeftCtrl, Modifier::RightAlt].into(),
                code: 31,
            },
        ),
        (4, Action::NoOp),
        (5, Action::LayerWhileHeld { layer: LayerId(1) }),
        (6, Action::LayerSwitch { layer: LayerId(1) }),
    ]);
    p.layers.push(Layer {
        id: LayerId(1),
        name: "Fn layer".to_owned(),
        keys: BTreeMap::from([
            (6, Action::LayerSwitch { layer: LayerId(0) }),
            (2, Action::NoOp),
        ]),
    });
    // Names that need sanitising or de-duplicating: the real binary has to accept the identifiers.
    for (id, name) in [(2, "123"), (3, "esc"), (4, "Fn layer"), (5, "  ")] {
        p.layers.push(Layer {
            id: LayerId(id),
            name: name.to_owned(),
            keys: BTreeMap::from([(
                7,
                Action::LayerWhileHeld {
                    layer: LayerId(id - 1),
                },
            )]),
        });
    }
    p
}

#[test]
fn the_binary_is_the_pinned_version() {
    let out = std::process::Command::new(kanata())
        .arg("--version")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let found = Version::from_output(&text).unwrap_or_else(|| panic!("unreadable version: {text}"));
    assert_eq!(
        found,
        PINNED_VERSION.parse().unwrap(),
        "{KANATA} is not the pinned kanata"
    );
}

#[test]
fn generated_files_pass_kanata_check_for_every_layout() {
    let dir = Scratch::new("ok");
    for id in LayoutId::ALL {
        for (label, preset) in [("empty", Preset::new(id)), ("busy", busy(id))] {
            let text = generate(&preset).unwrap();
            let file = dir.write(&format!("{id:?}-{label}.kbd"), &text);
            match check_file(kanata(), &file).unwrap() {
                CheckOutcome::Valid { log } => {
                    // No warnings at all; the fixed defcfg also removes kanata's "no defcfg" one.
                    assert!(
                        !log.lines().any(|l| l.contains("WARN")),
                        "{id:?} {label}: {log}"
                    );
                }
                other @ CheckOutcome::Invalid { .. } => panic!("{id:?} {label}: {other:?}\n{text}"),
            }
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {label} on stdin"
            );
        }
    }
}

#[test]
fn every_change_to_the_layers_passes_kanata_check() {
    let mut p = busy(LayoutId::Ansi);
    let check = |p: &Preset, step: &str| {
        let text = generate(p).unwrap();
        assert!(
            matches!(
                check_text(kanata(), &text).unwrap(),
                CheckOutcome::Valid { .. }
            ),
            "after {step}:\n{text}"
        );
    };
    let added = p.add_layer("(new) \"layer\"").unwrap();
    p.layers[0]
        .keys
        .insert(8, Action::LayerSwitch { layer: added });
    check(&p, "an add");
    p.rename_layer(added, "Fn layer 2").unwrap();
    check(&p, "a rename");
    let last = p.layers.len() - 1;
    p.move_layer(added, 1).unwrap();
    check(&p, "a move");
    p.move_layer(added, last).unwrap();
    check(&p, "a move back");
    assert_eq!(p.delete_layer(LayerId(1)).unwrap(), 3);
    check(&p, "a delete that resets keys");
    assert_eq!(p.delete_layer(added).unwrap(), 1);
    check(&p, "a delete");
}

/// Every action the key edit panel (#19) offers, set through the panel on the base layer and on another layer, passes
/// kanata --check, and the preset keeps it through JSON.
#[test]
fn every_action_of_the_key_edit_panel_passes_kanata_check() {
    let labels = Labels::compute(&Names::fallback()).unwrap();
    let mut edits = Edits::new("panel".to_owned(), Preset::new(LayoutId::Iso));
    let nav = edits.change_layers(|p| p.add_layer("nav")).unwrap();
    let kinds = [
        Kind::Key,
        Kind::KeyWithMods,
        Kind::Macro,
        Kind::OneShot,
        Kind::TapDance,
        Kind::CapsWord,
        Kind::Unicode,
        Kind::MouseButton,
        Kind::MouseWheel,
        Kind::MouseMove,
        Kind::Disable,
        Kind::LayerWhileHeld,
        Kind::LayerSwitch,
        Kind::Reset,
    ];
    for (layer, first) in [(LayerId(0), 2_u16), (nav, 16)] {
        for (code, kind) in (first..).zip(kinds) {
            let view = KeyboardView::new(
                &Layout::builtin(LayoutId::Iso),
                &labels,
                Mappings::Preset {
                    preset: edits.edited(),
                    layer: Some(layer),
                },
            );
            let mut panel = Panel::open(&view, code).unwrap();
            panel.set_kind(kind);
            // a key picked on the default remaps it
            assert!(kind == Kind::Reset || panel.pick(30));
            panel.toggle(Modifier::LeftShift);
            if kind == Kind::Macro {
                assert!(panel.add_key_step() && panel.add_delay_step());
            }
            if kind == Kind::TapDance {
                assert!(panel.add_key_step() && panel.add_key_step());
            }
            if kind == Kind::Unicode {
                assert!(panel.set_unicode_text("U+1F686"));
            }
            let action = panel.action().unwrap();
            // a reset of a key that has no action yet changes nothing
            assert!(
                edits.set(layer, code, &action) || kind == Kind::Reset,
                "{kind:?}"
            );
            let json = serde_json::to_string(edits.edited()).unwrap();
            assert_eq!(
                &serde_json::from_str::<Preset>(&json).unwrap(),
                edits.edited()
            );
            let text = generate(edits.edited()).unwrap();
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{kind:?} on {layer:?}:\n{text}"
            );
        }
    }
    assert_eq!(edits.edited().layers[1].keys.len(), 13);
}

/// A Unicode character (a letter, a symbol kanata would have to quote, an emoji, the greatest codepoint) and every mouse
/// action, with the preset's values, with a key's own and with the least and the greatest of each, passes kanata --check
/// on every layout, and survives JSON.
#[test]
fn every_unicode_and_mouse_action_passes_kanata_check() {
    let mut actions = Vec::new();
    for codepoint in [
        0x20, 0x22, 0x28, 0x29, 0x3B, 0xE1, 0x263A, 0x1F686, 0x10_FFFF,
    ] {
        actions.push(Action::Unicode { codepoint });
    }
    for button in MouseButton::ALL {
        actions.push(Action::MouseButton { button });
    }
    for direction in MouseDirection::ALL {
        for (interval, distance) in [
            (None, None),
            (Some(1), Some(1)),
            (Some(u16::MAX), Some(MOUSE_MAX_DISTANCE)),
        ] {
            actions.push(Action::MouseWheel {
                direction,
                interval,
                distance,
            });
            actions.push(Action::MouseMove {
                direction,
                interval,
                distance,
            });
        }
    }
    for id in LayoutId::ALL {
        for mouse in [
            MouseTimings::default(),
            MouseTimings {
                wheel_interval: 1,
                wheel_distance: MOUSE_MAX_DISTANCE,
                move_interval: u16::MAX,
                move_distance: 1,
            },
        ] {
            let mut p = Preset::new(id);
            p.mouse = mouse;
            let layout = Layout::builtin(id);
            assert!(layout.keys.len() >= actions.len(), "{id:?}");
            for (key, action) in layout.keys.iter().zip(&actions) {
                p.layers[0].keys.insert(key.code, action.clone());
            }
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
            let text = generate(&p).unwrap();
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {mouse:?}:\n{text}"
            );
        }
    }
}

#[test]
fn the_golden_files_pass_kanata_check() {
    let dir = Scratch::new("golden");
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut n = 0;
    for entry in std::fs::read_dir(golden).unwrap() {
        let path = entry.unwrap().path();
        match check_file(kanata(), &path).unwrap() {
            CheckOutcome::Valid { .. } => n += 1,
            other @ CheckOutcome::Invalid { .. } => panic!("{}: {other:?}", path.display()),
        }
    }
    assert!(n >= 2, "only {n} golden files");
    drop(dir);
}

#[test]
fn a_broken_file_fails_with_diagnostics() {
    let dir = Scratch::new("bad");
    let mut text = generate(&busy(LayoutId::Ansi)).unwrap();
    text.push_str("\n(deflayer oops (nosuch-action))\n");
    let file = dir.write("broken.kbd", &text);
    match check_file(kanata(), &file).unwrap() {
        CheckOutcome::Invalid { diagnostics } => {
            assert!(!diagnostics.trim().is_empty(), "no diagnostics");
        }
        other @ CheckOutcome::Valid { .. } => panic!("{other:?}"),
    }
    assert!(matches!(
        check_text(kanata(), &text).unwrap(),
        CheckOutcome::Invalid { .. }
    ));
}

/// The bundled kanata is built without `cmd` (ADR 0023): its `--check` refuses a text that uses it, with or without
/// `danger-enable-cmd`, so such a text never runs on it, whatever the scan of the text says.
#[test]
fn the_kanata_without_cmd_refuses_a_text_that_uses_it() {
    let dir = Scratch::new("cmd");
    for (name, text) in [
        ("plain.kbd", "(defsrc a)\n(deflayer base (cmd true))\n"),
        (
            "enabled.kbd",
            "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n",
        ),
    ] {
        assert!(
            kanata_gui_core::text_preset::dangers(text)
                .contains(&kanata_gui_core::text_preset::Danger::Cmd)
        );
        match check_file(kanata(), &dir.write(name, text)).unwrap() {
            CheckOutcome::Invalid { diagnostics } => {
                assert!(diagnostics.contains("cmd is not enabled"), "{diagnostics}");
            }
            other @ CheckOutcome::Valid { .. } => panic!("{name}: {other:?}"),
        }
    }
}

/// A .kbd imported as a text preset (#66) is kept as it was written, and kanata accepts the stored text: a plain config,
/// one with `linux-dev` options, and one that uses `cmd` (flagged by the scan; the kanata without `cmd` refuses it). One
/// with `include` is not imported, so it is never checked.
#[test]
fn an_imported_kbd_is_stored_as_written_and_judged_by_kanata() {
    let dir = Scratch::new("import");
    let store = Store::open(&dir.0.join("config")).unwrap();
    let plain = "(defcfg linux-dev /dev/input/event0)\n(defsrc caps)\n(deflayer base esc)\n";
    let cmd = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";
    for (file, text, passes) in [("plain.kbd", plain, true), ("cmd.kbd", cmd, false)] {
        let path = dir.write(file, text);
        let list = list_after(&store);
        presets::import(&store, &list, &path, None, "x").unwrap();
        let name = file.trim_end_matches(".kbd");
        let stored = presets::open_text(&store, &list_after(&store), name).unwrap();
        assert_eq!(stored, text);
        let outcome = check_text(kanata(), &stored).unwrap();
        assert_eq!(
            matches!(outcome, CheckOutcome::Valid { .. }),
            passes,
            "{name}: {outcome:?}"
        );
    }
    let path = dir.write(
        "inc.kbd",
        "(include other.kbd)\n(defsrc a)\n(deflayer base b)\n",
    );
    let list = list_after(&store);
    assert_eq!(
        presets::import(&store, &list, &path, None, "x"),
        Err(presets::Refusal::ImportInclude)
    );
}

fn list_after(store: &Store) -> presets::List {
    presets::List::read(store, None, None, false).unwrap()
}

/// A preset with the layers base and nav on ISO. J (36) is a tap-hold that taps A (30) and holds nav; nav makes K (37) an
/// X (45).
fn tap_hold_on_j(variant: TapHoldVariant, hold: Hold) -> Preset {
    let mut p = Preset::new(LayoutId::Iso);
    let nav = p.add_layer("nav").unwrap();
    p.layers[0].keys.insert(
        36,
        Action::TapHold {
            variant,
            tap: 30,
            hold: match hold {
                Hold::Layer { .. } => Hold::Layer { layer: nav },
                modifier @ Hold::Modifier { .. } => modifier,
            },
            tap_timeout: None,
            hold_timeout: None,
            prior_idle: None,
        },
    );
    p.layers[1].keys.insert(37, Action::Key { code: 45 });
    p
}

/// The variants that decide by time and by the keys pressed and released, which the simulator tests below tell apart
/// by K's press and release; the opposite-hand ones are told apart by the hand of the key ([`TapHoldVariant::needs_hands`]).
const BY_KEYS: [TapHoldVariant; 3] = [
    TapHoldVariant::TapHold,
    TapHoldVariant::TapHoldPress,
    TapHoldVariant::TapHoldRelease,
];

/// Checks the tap-hold on J of `tap_hold_on_j` on `layout`, with the key's own timings, and that it survives JSON.
fn check_tap_hold(
    layout: LayoutId,
    variant: TapHoldVariant,
    hold: Hold,
    own: (Option<u16>, Option<u16>, Option<u16>),
) {
    let mut p = tap_hold_on_j(variant, hold);
    p.layout = layout;
    if let Some(Action::TapHold {
        tap_timeout,
        hold_timeout,
        prior_idle,
        ..
    }) = p.layers[0].keys.get_mut(&36)
    {
        (*tap_timeout, *hold_timeout, *prior_idle) = own;
    }
    p.tap_hold = TapHoldTimings {
        tap_timeout: 150,
        hold_timeout: 250,
    };
    let json = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
    let text = generate(&p).unwrap();
    assert!(
        matches!(
            check_text(kanata(), &text).unwrap(),
            CheckOutcome::Valid { .. }
        ),
        "{layout:?} {variant:?} {hold:?} {own:?}:\n{text}"
    );
}

/// Every variant, holding a modifier or a layer, with the preset's timings and with the key's own (the least ones
/// included), passes kanata --check on every layout, and survives JSON.
#[test]
fn every_tap_hold_passes_kanata_check() {
    let holds = [
        Hold::Modifier {
            modifier: Modifier::RightAlt,
        },
        Hold::Layer { layer: LayerId(1) },
    ];
    let timings = [
        (None, None, None),
        (Some(0), Some(1), Some(0)),
        (Some(65535), Some(65535), Some(65535)),
    ];
    for id in LayoutId::ALL {
        for variant in TapHoldVariant::ALL {
            for hold in holds {
                for own in timings {
                    check_tap_hold(id, variant, hold, own);
                }
            }
        }
    }
}

/// What kanata sends for `script` (the simulator's key events, `d:j t:50 u:j`) with the config `text`: the events of
/// the output row of the simulator's table, `↓A` for a press and `↑A` for a release, in order.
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

#[test]
fn a_tap_gives_the_tap_action_and_a_hold_the_hold_action_in_kanatas_simulator() {
    // J taps A or holds nav, where K is an X. The decision is what each variant does with K's press
    let layer = Hold::Layer { layer: LayerId(1) };
    for variant in BY_KEYS {
        let text = generate(&tap_hold_on_j(variant, layer)).unwrap();
        let tap = simulate("tap", &text, "d:j t:50 u:j t:300");
        assert_eq!(tap, ["↓A", "↑A"], "{variant:?} tapped: {text}");
        let held = simulate("hold", &text, "d:j t:500 d:k t:20 u:k t:20 u:j t:50");
        assert!(
            held.iter().any(|e| e == "↓X") && !held.iter().any(|e| e == "↓A" || e == "↓K"),
            "{variant:?} held: {held:?}\n{text}"
        );
    }
    // another key's press makes a tap-hold-press a hold at once, and its release one of a tap-hold-release; the plain
    // tap-hold waits for its time and taps
    let early = "d:j t:20 d:k t:20 u:k t:20 u:j t:300";
    for variant in [TapHoldVariant::TapHoldPress, TapHoldVariant::TapHoldRelease] {
        let text = generate(&tap_hold_on_j(variant, layer)).unwrap();
        let events = simulate("early", &text, early);
        assert!(
            events.iter().any(|e| e == "↓X"),
            "{variant:?}: {events:?}\n{text}"
        );
    }
    // J is released before K: a release-variant taps (K was only pressed), a press-variant held already
    let overlap = "d:j t:20 d:k t:20 u:j t:20 u:k t:300";
    let press = generate(&tap_hold_on_j(TapHoldVariant::TapHoldPress, layer)).unwrap();
    let events = simulate("overlap-press", &press, overlap);
    assert!(
        events.iter().any(|e| e == "↓X") && !events.iter().any(|e| e == "↓A"),
        "press: {events:?}\n{press}"
    );
    let release = generate(&tap_hold_on_j(TapHoldVariant::TapHoldRelease, layer)).unwrap();
    let events = simulate("overlap-release", &release, overlap);
    assert!(
        events.iter().any(|e| e == "↓A") && !events.iter().any(|e| e == "↓X"),
        "release: {events:?}\n{release}"
    );
    let text = generate(&tap_hold_on_j(TapHoldVariant::TapHold, layer)).unwrap();
    let events = simulate("plain", &text, early);
    assert!(
        events.iter().any(|e| e == "↓A") && !events.iter().any(|e| e == "↓X"),
        "{events:?}\n{text}"
    );
    // a modifier held: left Ctrl comes out, and the tap action does not
    let ctrl = Hold::Modifier {
        modifier: Modifier::LeftCtrl,
    };
    let text = generate(&tap_hold_on_j(TapHoldVariant::TapHold, ctrl)).unwrap();
    let held = simulate("modifier", &text, "d:j t:500 u:j t:50");
    assert!(
        held.iter().any(|e| e == "↓‹⎈") && !held.iter().any(|e| e == "↓A"),
        "{held:?}\n{text}"
    );
}

/// A preset with the layers base and nav on ISO. J (36), a key of the right hand, is a tap-hold of `variant` that taps A and
/// holds nav, with `prior_idle`; nav makes D (32), a key of the left hand, and K (37), another of the right, an X (45).
fn by_hand_on_j(variant: TapHoldVariant, prior_idle: Option<u16>) -> Preset {
    let mut p = tap_hold_on_j(variant, Hold::Layer { layer: LayerId(1) });
    if let Some(Action::TapHold {
        prior_idle: idle, ..
    }) = p.layers[0].keys.get_mut(&36)
    {
        *idle = prior_idle;
    }
    p.layers[1].keys.insert(32, Action::Key { code: 45 });
    p
}

/// The opposite-hand variants hold for a key of the other hand, taken from the layout's halves, and tap for one of the
/// same hand, in kanata's simulator; and the config of each passes kanata --check on every layout.
#[test]
fn an_opposite_hand_holds_for_the_other_hand_and_taps_for_the_same_hand_in_kanatas_simulator() {
    for variant in [
        TapHoldVariant::TapHoldOppositeHand,
        TapHoldVariant::TapHoldOppositeHandRelease,
    ] {
        for id in LayoutId::ALL {
            let mut p = by_hand_on_j(variant, Some(120));
            p.layout = id;
            let text = generate(&p).unwrap();
            assert!(text.contains("(defhands\n"), "{id:?}:\n{text}");
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {variant:?}:\n{text}"
            );
        }
        let text = generate(&by_hand_on_j(variant, None)).unwrap();
        // D is the left hand's: J holds
        let other = simulate("other-hand", &text, "d:j t:20 d:d t:20 u:d t:20 u:j t:300");
        assert_eq!(pressed(&other), ["X"], "{variant:?}: {other:?}\n{text}");
        // K is the right hand's, with J: J taps
        let same = simulate("same-hand", &text, "d:j t:20 d:k t:20 u:k t:20 u:j t:300");
        assert_eq!(pressed(&same), ["A", "K"], "{variant:?}: {same:?}\n{text}");
    }
}

/// A key pressed shortly before the tap-hold makes it a tap at once, so a roll over a release-variant does not hold; with no
/// prior-idle time the same keys are a hold.
#[test]
fn a_prior_idle_makes_a_key_typed_just_before_a_tap_in_kanatas_simulator() {
    let roll = "d:k t:20 u:k t:20 d:j t:20 d:k t:20 u:k t:20 u:j t:300";
    let with = generate(&by_hand_on_j(TapHoldVariant::TapHoldRelease, Some(150))).unwrap();
    let events = simulate("idle", &with, roll);
    assert_eq!(pressed(&events), ["K", "A", "K"], "{events:?}\n{with}");
    let without = generate(&by_hand_on_j(TapHoldVariant::TapHoldRelease, None)).unwrap();
    let events = simulate("no-idle", &without, roll);
    assert_eq!(pressed(&events), ["K", "X"], "{events:?}\n{without}");
}

/// A tap-dance on J of a preset on `layout`.
fn tap_dance_on_j(layout: LayoutId, steps: Vec<MacroStep>, timeout: Option<u16>) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0]
        .keys
        .insert(36, Action::TapDance { steps, timeout });
    p
}

/// A tap-dance of the fewest and of the most steps, with modifiers and digits, and with the least and the longest timeout,
/// passes kanata --check on every layout and survives JSON.
#[test]
fn every_tap_dance_passes_kanata_check() {
    let key = |code| MacroStep::Key { code };
    let cases = [
        ("two keys", vec![key(30), key(48)]),
        (
            "modifiers",
            vec![
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftCtrl, Modifier::RightShift].into(),
                    code: 46,
                },
                key(1),
            ],
        ),
        ("digits", (2..=9).map(key).collect()),
    ];
    for id in LayoutId::ALL {
        for (label, steps) in &cases {
            for timeout in [None, Some(1), Some(65535)] {
                let p = tap_dance_on_j(id, steps.clone(), timeout);
                let json = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
                let text = generate(&p).unwrap();
                assert!(
                    matches!(
                        check_text(kanata(), &text).unwrap(),
                        CheckOutcome::Valid { .. }
                    ),
                    "{id:?} {label} {timeout:?}:\n{text}"
                );
            }
        }
    }
}

#[test]
fn a_tap_dance_types_the_key_of_its_count_of_taps_in_kanatas_simulator() {
    let text = generate(&tap_dance_on_j(
        LayoutId::Iso,
        vec![
            MacroStep::Key { code: 30 },
            MacroStep::Key { code: 48 },
            MacroStep::KeyWithMods {
                mods: [Modifier::LeftShift].into(),
                code: 46,
            },
        ],
        None,
    ))
    .unwrap();
    let once = simulate("dance-1", &text, "d:j t:20 u:j t:400");
    assert_eq!(pressed(&once), ["A"], "{once:?}\n{text}");
    let twice = simulate("dance-2", &text, "d:j t:20 u:j t:20 d:j t:20 u:j t:400");
    assert_eq!(pressed(&twice), ["B"], "{twice:?}\n{text}");
    let thrice = simulate(
        "dance-3",
        &text,
        "d:j t:20 u:j t:20 d:j t:20 u:j t:20 d:j t:20 u:j t:400",
    );
    assert_eq!(pressed(&thrice), ["C"], "{thrice:?}\n{text}");
    assert!(thrice.iter().any(|e| e == "↓‹⇧"), "{thrice:?}");
}

/// A caps-word on J of a preset on `layout`.
fn caps_word_on_j(layout: LayoutId, toggle: bool, timeout: Option<u16>) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0]
        .keys
        .insert(36, Action::CapsWord { toggle, timeout });
    p
}

#[test]
fn every_caps_word_passes_kanata_check() {
    for id in LayoutId::ALL {
        for toggle in [false, true] {
            for timeout in [None, Some(1), Some(65535)] {
                let p = caps_word_on_j(id, toggle, timeout);
                let json = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
                let text = generate(&p).unwrap();
                assert!(
                    matches!(
                        check_text(kanata(), &text).unwrap(),
                        CheckOutcome::Valid { .. }
                    ),
                    "{id:?} {toggle} {timeout:?}:\n{text}"
                );
            }
        }
    }
}

#[test]
fn a_caps_word_shifts_the_letters_until_it_ends_in_kanatas_simulator() {
    let shifted = |events: &[String]| events.iter().any(|e| e == "↓‹⇧");
    // the letter after it has Shift, and a space ends it
    let text = generate(&caps_word_on_j(LayoutId::Iso, false, None)).unwrap();
    let events = simulate("caps-on", &text, "d:j t:20 u:j t:50 d:a t:20 u:a t:200");
    assert!(shifted(&events), "{events:?}\n{text}");
    let ended = simulate(
        "caps-space",
        &text,
        "d:j t:20 u:j t:50 d:spc t:20 u:spc t:50 d:a t:20 u:a t:200",
    );
    assert!(!shifted(&ended), "{ended:?}\n{text}");
    // pressing it again keeps it on, or with the toggle ends it
    let again = "d:j t:20 u:j t:50 d:j t:20 u:j t:50 d:a t:20 u:a t:200";
    assert!(shifted(&simulate("caps-again", &text, again)));
    let toggle = generate(&caps_word_on_j(LayoutId::Iso, true, None)).unwrap();
    let events = simulate("caps-toggle", &toggle, again);
    assert!(!shifted(&events), "{events:?}\n{toggle}");
    // with no key for its timeout it ends
    let short = generate(&caps_word_on_j(LayoutId::Iso, false, Some(100))).unwrap();
    let events = simulate(
        "caps-timeout",
        &short,
        "d:j t:20 u:j t:600 d:a t:20 u:a t:200",
    );
    assert!(!shifted(&events), "{events:?}\n{short}");
}

/// A preset with the layers base and nav on ISO. J (36) is a one-shot of `effect`; nav makes K (37) an X (45).
fn one_shot_on_j(effect: Hold, timeout: Option<u16>) -> Preset {
    let mut p = Preset::new(LayoutId::Iso);
    let nav = p.add_layer("nav").unwrap();
    p.layers[0].keys.insert(
        36,
        Action::OneShot {
            effect: match effect {
                Hold::Layer { .. } => Hold::Layer { layer: nav },
                modifier @ Hold::Modifier { .. } => modifier,
            },
            timeout,
        },
    );
    p.layers[1].keys.insert(37, Action::Key { code: 45 });
    p
}

/// A one-shot of every modifier and of a layer, with the preset's timeout and with the key's own (the least and the
/// greatest included), passes kanata --check on every layout, and survives JSON.
#[test]
fn every_one_shot_passes_kanata_check() {
    let mut effects = vec![Hold::Layer { layer: LayerId(1) }];
    effects.extend(
        [
            Modifier::LeftCtrl,
            Modifier::RightCtrl,
            Modifier::LeftShift,
            Modifier::RightShift,
            Modifier::LeftAlt,
            Modifier::RightAlt,
            Modifier::LeftMeta,
            Modifier::RightMeta,
        ]
        .map(|modifier| Hold::Modifier { modifier }),
    );
    for id in LayoutId::ALL {
        for effect in &effects {
            for own in [None, Some(1), Some(65535)] {
                let mut p = one_shot_on_j(*effect, own);
                p.layout = id;
                p.one_shot_timeout = 800;
                let json = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
                let text = generate(&p).unwrap();
                assert!(
                    matches!(
                        check_text(kanata(), &text).unwrap(),
                        CheckOutcome::Valid { .. }
                    ),
                    "{id:?} {effect:?} {own:?}:\n{text}"
                );
            }
        }
    }
}

#[test]
fn a_one_shot_modifier_applies_to_the_next_key_only_in_kanatas_simulator() {
    let shift = Hold::Modifier {
        modifier: Modifier::LeftShift,
    };
    let text = generate(&one_shot_on_j(shift, None)).unwrap();
    // J, then K twice: the first K has the Shift, the second does not
    let events = simulate(
        "one-shot-mod",
        &text,
        "d:j t:20 u:j t:50 d:k t:20 u:k t:50 d:k t:20 u:k t:300",
    );
    let at = |what: &str, from: usize| {
        let Some(n) = events[from..].iter().position(|e| e == what) else {
            panic!("no {what} from {from} in {events:?}\n{text}");
        };
        n + from
    };
    let shift_down = at("↓‹⇧", 0);
    let first_k = at("↓K", 0);
    let shift_up = at("↑‹⇧", 0);
    let second_k = at("↓K", first_k + 1);
    assert!(
        shift_down < first_k,
        "Shift is down before the K: {events:?}"
    );
    assert!(
        shift_up < second_k,
        "Shift is up before the second K: {events:?}"
    );
    assert_eq!(
        events.iter().filter(|e| *e == "↓‹⇧").count(),
        1,
        "{events:?}"
    );
    // J alone sends nothing of its own
    assert!(!events.iter().any(|e| e == "↓J"), "{events:?}");
}

#[test]
fn a_one_shot_layer_applies_to_the_next_key_only_in_kanatas_simulator() {
    let text = generate(&one_shot_on_j(Hold::Layer { layer: LayerId(1) }, None)).unwrap();
    // the first K is on nav (an X), the second is back on base
    let events = simulate(
        "one-shot-layer",
        &text,
        "d:j t:20 u:j t:50 d:k t:20 u:k t:50 d:k t:20 u:k t:300",
    );
    let downs: Vec<&str> = events
        .iter()
        .filter(|e| e.starts_with('↓'))
        .map(String::as_str)
        .collect();
    assert_eq!(downs, ["↓X", "↓K"], "{events:?}\n{text}");
}

/// A one-shot waits as long as its timeout says: kanata holds the modifier meanwhile and lets it go at the timeout, so a
/// key pressed after it is a plain one.
#[test]
fn a_one_shot_ends_after_its_timeout_in_kanatas_simulator() {
    let shift = Hold::Modifier {
        modifier: Modifier::LeftShift,
    };
    for (own, wait, shifted) in [(Some(200), 1000, false), (Some(2000), 1000, true)] {
        let text = generate(&one_shot_on_j(shift, own)).unwrap();
        let script = format!("d:j t:20 u:j t:{wait} d:k t:20 u:k t:300");
        let events = simulate("one-shot-timeout", &text, &script);
        let position = |what: &str| events.iter().position(|e| e == what);
        let (key, shift_up) = (position("↓K"), position("↑‹⇧"));
        assert!(key.is_some() && shift_up.is_some(), "{events:?}\n{text}");
        assert_eq!(
            key < shift_up,
            shifted,
            "{own:?} after {wait} ms: {events:?}\n{text}"
        );
    }
}

/// A macro on J of a preset on `layout`.
fn macro_on_j(layout: LayoutId, steps: Vec<MacroStep>) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0].keys.insert(36, Action::Macro { steps });
    p
}

/// A macro with every kind of step, with the digit keys, with a delay of the least and the longest, and with as many
/// steps as it can have, passes kanata --check on every layout and survives JSON.
#[test]
fn every_macro_passes_kanata_check() {
    let digits = (2..=11).map(|code| MacroStep::Key { code });
    let mut mixed = vec![
        MacroStep::Key { code: 35 },
        MacroStep::KeyWithMods {
            mods: [Modifier::LeftCtrl, Modifier::LeftShift].into(),
            code: 20,
        },
        MacroStep::Delay { ms: 1 },
        MacroStep::KeyWithMods {
            mods: [Modifier::RightAlt].into(),
            code: 2,
        },
        MacroStep::Delay {
            ms: MACRO_MAX_DELAY_MS,
        },
    ];
    mixed.extend(digits.clone());
    let all_modifiers = MacroStep::KeyWithMods {
        mods: [
            Modifier::LeftCtrl,
            Modifier::RightCtrl,
            Modifier::LeftShift,
            Modifier::RightShift,
            Modifier::LeftAlt,
            Modifier::RightAlt,
            Modifier::LeftMeta,
            Modifier::RightMeta,
        ]
        .into(),
        code: 11,
    };
    let cases = [
        ("one key", vec![MacroStep::Key { code: 30 }]),
        ("one delay", vec![MacroStep::Delay { ms: 1 }]),
        ("digits", digits.collect()),
        ("mixed", mixed),
        ("every modifier", vec![all_modifiers]),
        (
            "the most steps",
            vec![MacroStep::Key { code: 30 }; MACRO_MAX_STEPS],
        ),
    ];
    for id in LayoutId::ALL {
        for (label, steps) in &cases {
            let p = macro_on_j(id, steps.clone());
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
            let text = generate(&p).unwrap();
            match check_text(kanata(), &text).unwrap() {
                CheckOutcome::Valid { log } => assert!(
                    !log.lines().any(|l| l.contains("WARN")),
                    "{id:?} {label}: {log}\n{text}"
                ),
                other @ CheckOutcome::Invalid { .. } => panic!("{id:?} {label}: {other:?}\n{text}"),
            }
        }
    }
}

/// Every key kanata has a name for in the table, plain and with Shift, inside a macro: kanata accepts each name there. A
/// macro takes only so many steps, so the keys go into as many macros as it takes, one preset each.
#[test]
fn every_key_name_passes_kanata_check_inside_a_macro() {
    let steps: Vec<MacroStep> = kanata_gui_core::keys::codes()
        .flat_map(|code| {
            [
                MacroStep::Key { code },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftShift].into(),
                    code,
                },
            ]
        })
        .collect();
    assert!(steps.len() > MACRO_MAX_STEPS, "{} steps", steps.len());
    for chunk in steps.chunks(MACRO_MAX_STEPS) {
        let text = generate(&macro_on_j(LayoutId::Iso, chunk.to_vec())).unwrap();
        assert!(
            matches!(
                check_text(kanata(), &text).unwrap(),
                CheckOutcome::Valid { .. }
            ),
            "{text}"
        );
    }
}

/// The keys of the output row of `events` that press a letter or a digit, in order (`↓A` is the press of A): the
/// modifiers and the releases are what the simulator also prints.
fn pressed(events: &[String]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| e.strip_prefix('↓'))
        .filter(|key| key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_macro_types_its_keys_in_order_in_kanatas_simulator() {
    // J types H, I, then the digits 1 and 0 (which a bare 1 or 0 in a macro would have made delays), then a delay
    // between two keys, then Shift and A, then B
    let text = generate(&macro_on_j(
        LayoutId::Iso,
        vec![
            MacroStep::Key { code: 35 },
            MacroStep::Key { code: 23 },
            MacroStep::Key { code: 2 },
            MacroStep::Key { code: 11 },
            MacroStep::Delay { ms: 100 },
            MacroStep::KeyWithMods {
                mods: [Modifier::LeftShift].into(),
                code: 30,
            },
            MacroStep::Key { code: 48 },
        ],
    ))
    .unwrap();
    let events = simulate("macro", &text, "d:j t:20 u:j t:500");
    assert_eq!(
        pressed(&events),
        ["H", "I", "1", "0", "A", "B"],
        "{events:?}\n{text}"
    );
    // Shift goes down before the A it capitalises and up after it
    let shift_down = events
        .iter()
        .position(|e| e.starts_with('↓') && e.contains('⇧'));
    let a_down = events.iter().position(|e| e == "↓A");
    let shift_up = events
        .iter()
        .position(|e| e.starts_with('↑') && e.contains('⇧'));
    assert!(
        shift_down < a_down && a_down < shift_up && shift_down.is_some(),
        "{events:?}\n{text}"
    );
    // only the macro's keys come out: not J, which started it
    assert!(!events.iter().any(|e| e == "↓J"), "{events:?}");
}

#[test]
fn a_macros_delay_holds_back_the_keys_after_it_in_kanatas_simulator() {
    let text = generate(&macro_on_j(
        LayoutId::Iso,
        vec![
            MacroStep::Key { code: 30 },
            MacroStep::Delay { ms: 400 },
            MacroStep::Key { code: 48 },
        ],
    ))
    .unwrap();
    // 100 ms after the press only the first key is out, and 600 ms after both are
    let early = simulate("delay-early", &text, "d:j t:20 u:j t:100");
    assert_eq!(pressed(&early), ["A"], "{early:?}\n{text}");
    let late = simulate("delay-late", &text, "d:j t:20 u:j t:600");
    assert_eq!(pressed(&late), ["A", "B"], "{late:?}\n{text}");
}

/// The simulator's name of the key of a modifier, as it prints it.
fn modifier_symbol(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::LeftCtrl => "‹⎈",
        Modifier::RightCtrl => "⎈›",
        Modifier::LeftShift => "‹⇧",
        Modifier::RightShift => "⇧›",
        Modifier::LeftAlt => "‹⎇",
        Modifier::RightAlt => "⎇›",
        Modifier::LeftMeta => "‹◆",
        Modifier::RightMeta => "◆›",
    }
}

#[test]
fn every_template_passes_kanata_check_on_every_layout() {
    for id in LayoutId::ALL {
        for template in Template::ALL {
            let text = generate(&template.preset(id)).unwrap();
            match check_text(kanata(), &text).unwrap() {
                CheckOutcome::Valid { log } => assert!(
                    !log.lines().any(|l| l.contains("WARN")),
                    "{template:?} on {id:?}: {log}"
                ),
                other @ CheckOutcome::Invalid { .. } => {
                    panic!("{template:?} on {id:?}: {other:?}\n{text}")
                }
            }
        }
    }
}

#[test]
fn caps_as_esc_and_ctrl_taps_esc_and_holds_ctrl_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        caps_as_esc_and_ctrl_on(id);
    }
}

/// The layouts the simulator tests of the templates run on: the three families, which differ in the keys beside Shift and Enter.
const SIMULATED_LAYOUTS: [LayoutId; 3] = [LayoutId::Ansi, LayoutId::Iso, LayoutId::Abnt2];

fn caps_as_esc_and_ctrl_on(id: LayoutId) {
    let text = generate(&Template::CapsEscCtrl.preset(id)).unwrap();
    let tap = simulate("caps-tap", &text, "d:caps t:50 u:caps t:300");
    assert_eq!(tap, ["↓⎋", "↑⎋"], "{text}");
    let held = simulate("caps-hold", &text, "d:caps t:500 u:caps t:50");
    assert!(
        held.iter().any(|e| e == "↓‹⎈") && !held.iter().any(|e| e == "↓⎋"),
        "{held:?}\n{text}"
    );
    // Ctrl is on while Caps Lock is held: a key typed meanwhile comes out with it
    let chord = simulate(
        "caps-chord",
        &text,
        "d:caps t:500 d:x t:20 u:x t:20 u:caps t:50",
    );
    let ctrl = chord.iter().position(|e| e == "↓‹⎈");
    let x = chord.iter().position(|e| e == "↓X");
    assert!(ctrl.is_some() && ctrl < x, "{chord:?}\n{text}");
    // the other keys are as they were
    let other = simulate("caps-other", &text, "d:x t:20 u:x t:50");
    assert_eq!(other, ["↓X", "↑X"], "{text}");
}

#[test]
fn the_home_row_taps_its_letter_and_holds_its_modifier_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        the_home_row_on(id);
    }
}

fn the_home_row_on(id: LayoutId) {
    let text = generate(&Template::HomeRowMods.preset(id)).unwrap();
    // simulator key name, the letter it prints, and the modifier the key holds: A S D F then J K L ;
    let keys = [
        ("a", "A", Modifier::LeftMeta),
        ("s", "S", Modifier::LeftAlt),
        ("d", "D", Modifier::LeftCtrl),
        ("f", "F", Modifier::LeftShift),
        ("j", "J", Modifier::RightShift),
        ("k", "K", Modifier::RightCtrl),
        ("l", "L", Modifier::LeftAlt),
        ("scln", ";", Modifier::RightMeta),
    ];
    for (key, letter, modifier) in keys {
        let tap = simulate("row-tap", &text, &format!("d:{key} t:50 u:{key} t:300"));
        assert_eq!(
            tap,
            [format!("↓{letter}"), format!("↑{letter}")],
            "{key}: {text}"
        );
        // held, with another key (X, which the template leaves alone) pressed and released meanwhile: the modifier comes out,
        // then the X, and not the letter
        let held = simulate(
            "row-hold",
            &text,
            &format!("d:{key} t:20 d:x t:20 u:x t:20 u:{key} t:300"),
        );
        let symbol = modifier_symbol(modifier);
        let down = held.iter().position(|e| *e == format!("↓{symbol}"));
        let x = held.iter().position(|e| e == "↓X");
        assert!(
            down.is_some() && down < x && !held.iter().any(|e| *e == format!("↓{letter}")),
            "{key} {modifier:?}: {held:?}\n{text}"
        );
    }
    // the variant's cost: a roll, A released before X is, is two letters and no modifier
    let roll = simulate("row-roll", &text, "d:a t:20 d:x t:20 u:a t:20 u:x t:300");
    assert!(
        roll.iter().any(|e| e == "↓A") && !roll.iter().any(|e| e == "↓‹◆"),
        "{roll:?}\n{text}"
    );
    // a second roll: X is down before A is, and let go first, so A has no key pressed after it and is a tap
    let roll = simulate("row-roll-2", &text, "d:x t:20 d:a t:20 u:x t:20 u:a t:300");
    assert!(
        roll.iter().any(|e| e == "↓A") && !roll.iter().any(|e| e == "↓‹◆"),
        "{roll:?}\n{text}"
    );
    // a key that is not on the home row is as it was
    let other = simulate("row-other", &text, "d:x t:20 u:x t:50");
    assert_eq!(other, ["↓X", "↑X"], "{text}");
}

#[test]
fn the_navigation_layer_gives_the_arrows_on_hjkl_while_caps_is_held_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        the_navigation_layer_on(id);
    }
}

fn the_navigation_layer_on(id: LayoutId) {
    let text = generate(&Template::NavigationLayer.preset(id)).unwrap();
    // a key that is not on the layer is its own while Caps Lock is held
    let through = simulate(
        "nav-through",
        &text,
        "d:caps t:50 d:x t:20 u:x t:20 u:caps t:50",
    );
    assert!(through.iter().any(|e| e == "↓X"), "{through:?}\n{text}");
    // H left, J down, K up, L right
    for (key, letter, arrow) in [
        ("h", "H", "◀"),
        ("j", "J", "▼"),
        ("k", "K", "▲"),
        ("l", "L", "▶"),
    ] {
        let held = simulate(
            "nav-held",
            &text,
            &format!("d:caps t:50 d:{key} t:20 u:{key} t:20 u:caps t:50"),
        );
        assert!(
            held.iter().any(|e| *e == format!("↓{arrow}"))
                && !held.iter().any(|e| *e == format!("↓{letter}")),
            "{key}: {held:?}\n{text}"
        );
        // with Caps Lock let go the key is its letter
        let free = simulate("nav-free", &text, &format!("d:{key} t:20 u:{key} t:50"));
        assert_eq!(
            free,
            [format!("↓{letter}"), format!("↑{letter}")],
            "{key}: {text}"
        );
    }
}

/// What kanata sends for a tap of `key` while `hold` is held, down before it and up after it.
fn tapped_while_held(text: &str, hold: &str, key: &str) -> Vec<String> {
    simulate(
        &format!("held-{hold}"),
        text,
        &format!("d:{hold} t:20 d:{key} t:20 u:{key} t:20 u:{hold} t:300"),
    )
}

#[test]
fn caps_and_esc_are_swapped_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        let text = generate(&Template::SwapCapsEsc.preset(id)).unwrap();
        let caps = simulate("swap-caps", &text, "d:caps t:20 u:caps t:50");
        assert_eq!(caps, ["↓⎋", "↑⎋"], "{text}");
        let esc = simulate("swap-esc", &text, "d:esc t:20 u:esc t:50");
        assert_eq!(esc, ["↓⇪", "↑⇪"], "{text}");
    }
}

#[test]
fn caps_word_capitalises_one_word_and_no_more_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        let text = generate(&Template::CapsWord.preset(id)).unwrap();
        let shifts = |script: &str| {
            let events = simulate("caps-word", &text, script);
            assert!(!events.iter().any(|e| e == "↓⇪"), "{events:?}\n{text}");
            events.iter().filter(|e| *e == "↓‹⇧").count()
        };
        // two letters after it are capitals, and the one after the space is not
        assert_eq!(
            shifts(
                "d:caps t:20 u:caps t:20 d:x t:20 u:x t:20 d:y t:20 u:y t:20 d:spc t:20 u:spc t:20 d:z t:20 u:z t:50"
            ),
            2,
            "{text}"
        );
        // a second press ends it
        assert_eq!(
            shifts("d:caps t:20 u:caps t:20 d:caps t:20 u:caps t:20 d:x t:20 u:x t:50"),
            0,
            "{text}"
        );
    }
}

#[test]
fn a_tapped_shift_reaches_one_key_and_a_held_one_every_key_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        let text = generate(&Template::OneShotShift.preset(id)).unwrap();
        for (key, down, up) in [("lsft", "↓‹⇧", "↑‹⇧"), ("rsft", "↓⇧›", "↑⇧›")]
        {
            let run = |script: &str| {
                let events = simulate("shift", &text, script);
                let at = |event: &str| {
                    events
                        .iter()
                        .position(|e| e == event)
                        .unwrap_or_else(|| panic!("no {event}: {events:?}\n{text}"))
                };
                (at(down), at("↓X"), at(up), at("↓Y"))
            };
            let (shift, x, end, y) = run(&format!(
                "d:{key} t:20 u:{key} t:20 d:x t:20 u:x t:20 d:y t:20 u:y t:50"
            ));
            assert!(shift < x && x < end && end < y, "{key} tapped\n{text}");
            let (shift, x, end, y) = run(&format!(
                "d:{key} t:20 d:x t:20 u:x t:20 d:y t:20 u:y t:20 u:{key} t:50"
            ));
            assert!(shift < x && x < y && y < end, "{key} held\n{text}");
        }
    }
}

#[test]
fn the_space_layer_moves_and_has_the_function_keys_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        let text = generate(&Template::SpaceLayer.preset(id)).unwrap();
        // the base layer's Space types a space
        let tap = simulate("space-tap", &text, "d:spc t:50 u:spc t:300");
        assert_eq!(tap, ["↓␠", "↑␠"], "{text}");
        for (key, output) in [
            ("i", "▲"),
            ("j", "◀"),
            ("k", "▼"),
            ("l", "▶"),
            ("u", "⇤"),
            ("o", "⇥"),
            ("h", "⇞"),
            ("n", "⇟"),
            ("1", "F1"),
            ("0", "F10"),
            ("min", "F11"),
            ("eql", "F12"),
        ] {
            let held = tapped_while_held(&text, "spc", key);
            assert_eq!(
                held,
                [format!("↓{output}"), format!("↑{output}")],
                "{key}: {text}"
            );
        }
        // typed fast, a letter pressed before Space is let go is a space and the letter
        let roll = simulate(
            "space-roll",
            &text,
            "d:spc t:30 d:i t:20 u:spc t:20 u:i t:300",
        );
        assert_eq!(roll, ["↓␠", "↓I", "↑␠", "↑I"], "{text}");
    }
}

#[test]
fn the_numbers_layer_has_a_numpad_under_the_right_hand_in_kanatas_simulator() {
    for id in SIMULATED_LAYOUTS {
        let text = generate(&Template::NumbersLayer.preset(id)).unwrap();
        let tap = simulate("tab-tap", &text, "d:tab t:50 u:tab t:300");
        assert_eq!(tap, ["↓⭾", "↑⭾"], "{text}");
        for (key, digit) in [
            ("u", 7),
            ("i", 8),
            ("o", 9),
            ("j", 4),
            ("k", 5),
            ("l", 6),
            ("m", 1),
            ("comm", 2),
            (".", 3),
            ("spc", 0),
        ] {
            let held = tapped_while_held(&text, "tab", key);
            assert_eq!(
                held,
                [format!("↓{digit}"), format!("↑{digit}")],
                "{key}: {text}"
            );
        }
    }
}

#[test]
fn an_exported_kbd_passes_kanata_check() {
    let dir = Scratch::new("export");
    let store = Store::open(&dir.0.join("root")).unwrap();
    store.save("busy", &busy(LayoutId::Iso)).unwrap();
    let file = dir.0.join("busy.kbd");
    presets::export(&store, "busy", &file).unwrap();
    assert!(
        matches!(
            check_file(kanata(), &file).unwrap(),
            CheckOutcome::Valid { .. }
        ),
        "{}",
        std::fs::read_to_string(&file).unwrap()
    );
}

/// Names a device can have, or an attacker's device can claim: each is written into the config, which kanata must still
/// parse as the one string it is.
const NAMES: &[&str] = &[
    "AT Translated Set 2 keyboard",
    "Keychron K2 (USB)",
    "a:b:c",
    "back\\slash",
    "semi;; colon",
    "#| not a comment",
    "Das \"Keyboard\" 4",
    "ends with a quote\"",
    "r#\"raw",
    "x\") (defcfg danger-enable-cmd yes) (\"",
    "x\" bogus-option yes \"",
    "ção ключ 键盘",
];

fn passes(text: &str, what: &str) {
    match check_text(kanata(), text).unwrap() {
        CheckOutcome::Valid { log } => {
            assert!(!log.lines().any(|l| l.contains("WARN")), "{what}: {log}");
        }
        CheckOutcome::Invalid { diagnostics } => panic!("{what}: {diagnostics}\n{text}"),
    }
}

/// The two settings of the preset's page (#31) reach the generated config, which kanata accepts, whatever the keyboards
/// are called: a name from the system is one quoted string, never more of the config.
#[test]
fn the_preset_settings_reach_the_config_and_pass_kanata_check() {
    let mut p = busy(LayoutId::Iso);
    p.process_unmapped_keys = true;
    p.tap_hold = TapHoldTimings {
        tap_timeout: 120,
        hold_timeout: 180,
    };
    let text = generate(&p).unwrap();
    assert!(text.contains("process-unmapped-keys yes"), "{text}");
    passes(&text, "process-unmapped-keys");

    for name in NAMES {
        p.excluded_devices = [(*name).to_owned()].into();
        let text = generate(&p).unwrap();
        assert!(text.contains("linux-dev-names-exclude ("), "{name}: {text}");
        passes(&text, name);
    }
    p.excluded_devices = NAMES.iter().map(|n| (*n).to_owned()).collect();
    let text = generate(&p).unwrap();
    passes(&text, "all of them");
    // by path, as the apply's gate checks it
    let dir = Scratch::new("exclude");
    let file = dir.write("active.kbd", &text);
    assert!(matches!(
        check_file(kanata(), &file).unwrap(),
        CheckOutcome::Valid { .. }
    ));
}

/// The test above has teeth: a name that closes its string and adds an option, in a plain quoted string as a careless
/// writer would have it, breaks the config, which kanata's check sees. (A name with quotes alone would not: kanata reads
/// it as several names and accepts it, which is why the writer quotes it as a raw string.)
#[test]
fn a_name_in_a_plain_string_would_break_the_config() {
    let good = generate(&Preset::new(LayoutId::Iso)).unwrap();
    let name = "x\" bogus-option yes \"";
    let naive = good.replacen(
        "delegate-to-first-layer yes\n",
        &format!("delegate-to-first-layer yes\n  linux-dev-names-exclude (\"{name}\")\n"),
        1,
    );
    assert!(
        matches!(
            check_text(kanata(), &naive).unwrap(),
            CheckOutcome::Invalid { .. }
        ),
        "{name}: {naive}"
    );
}

/// The other `defcfg` options (#48): each named option reaches the generated config on its own and passes `--check`, and
/// all of them together do, with a raw option beside them.
#[test]
fn the_named_defcfg_options_reach_the_config_and_pass_kanata_check() {
    use kanata_gui_core::defcfg_options::{DefcfgOptions, DetectMode, RawOption, RepeatRate};
    let with = |options: DefcfgOptions| {
        let mut p = busy(LayoutId::Iso);
        p.defcfg = options;
        generate(&p).unwrap()
    };
    let one = |options: DefcfgOptions, line: &str| {
        let text = with(options);
        assert!(text.contains(&format!("\n  {line}\n")), "{line}: {text}");
        passes(&text, line);
    };
    one(
        DefcfgOptions {
            continue_if_no_devs_found: true,
            ..DefcfgOptions::default()
        },
        "linux-continue-if-no-devs-found yes",
    );
    for mode in DetectMode::ALL {
        one(
            DefcfgOptions {
                device_detect_mode: Some(mode),
                ..DefcfgOptions::default()
            },
            &format!("linux-device-detect-mode {}", mode.kanata_name()),
        );
    }
    one(
        DefcfgOptions {
            block_unmapped_keys: true,
            ..DefcfgOptions::default()
        },
        "block-unmapped-keys yes",
    );
    one(
        DefcfgOptions {
            rapid_event_delay: 20,
            ..DefcfgOptions::default()
        },
        "rapid-event-delay 20",
    );
    one(
        DefcfgOptions {
            drop_hardware_repeat: true,
            ..DefcfgOptions::default()
        },
        "allow-hardware-repeat no",
    );
    one(
        DefcfgOptions {
            x11_repeat: Some(RepeatRate {
                delay: 400,
                rate: 50,
            }),
            ..DefcfgOptions::default()
        },
        "linux-x11-repeat-delay-rate 400,50",
    );
    one(
        DefcfgOptions {
            raw: vec![RawOption {
                name: "linux-use-trackpoint-property".to_owned(),
                value: "yes".to_owned(),
            }],
            ..DefcfgOptions::default()
        },
        "linux-use-trackpoint-property yes",
    );

    let all = with(DefcfgOptions {
        continue_if_no_devs_found: true,
        device_detect_mode: Some(DetectMode::KeyboardMice),
        block_unmapped_keys: true,
        rapid_event_delay: 12,
        drop_hardware_repeat: true,
        x11_repeat: Some(RepeatRate {
            delay: 250,
            rate: 30,
        }),
        raw: vec![RawOption {
            name: "linux-use-trackpoint-property".to_owned(),
            value: "yes".to_owned(),
        }],
    });
    passes(&all, "all of them");
}

/// A raw option kanata does not know, or a value it cannot read, makes the config invalid and `--check` says why (which
/// the apply shows and does not apply); one it knows passes. A value that tries to end the `defcfg` is refused before
/// the config is written (`defcfg_options`), so it never reaches kanata.
#[test]
fn a_raw_defcfg_option_is_for_kanata_check_to_judge() {
    use kanata_gui_core::defcfg_options::{DefcfgOptions, RawOption};
    let with = |name: &str, value: &str| {
        let mut p = busy(LayoutId::Iso);
        p.defcfg = DefcfgOptions {
            raw: vec![RawOption {
                name: name.to_owned(),
                value: value.to_owned(),
            }],
            ..DefcfgOptions::default()
        };
        generate(&p).unwrap()
    };
    passes(&with("log-layer-changes", "no"), "a known option");
    for (name, value) in [
        ("no-such-option", "yes"),
        ("log-layer-changes", "perhaps"),
        ("linux-use-trackpoint-property", "maybe"),
    ] {
        let text = with(name, value);
        let CheckOutcome::Invalid { diagnostics } = check_text(kanata(), &text).unwrap() else {
            panic!("{name} {value} passed:\n{text}");
        };
        assert!(!diagnostics.trim().is_empty(), "{name} {value}");
    }
}

/// A preset on `layout` with a second layer and chords of J and K: one per action of `actions`, each on keys of its own
/// (J K, then J K and one more key each).
fn chords_on_jk(layout: LayoutId, actions: &[Action]) -> Preset {
    let mut p = Preset::new(layout);
    p.layers.push(Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: BTreeMap::new(),
    });
    let extra = [None, Some(38), Some(30), Some(31), Some(32), Some(33)];
    p.chords = actions
        .iter()
        .zip(extra)
        .map(|(action, more)| {
            let keys = [36, 37].into_iter().chain(more).collect();
            Chord::new(keys, action.clone())
        })
        .collect();
    p
}

#[test]
fn every_chord_passes_kanata_check() {
    let actions = [
        Action::Key { code: 45 },
        Action::KeyWithMods {
            mods: [Modifier::LeftCtrl].into_iter().collect(),
            code: 46,
        },
        Action::LayerSwitch { layer: LayerId(1) },
        Action::Macro {
            steps: vec![MacroStep::Key { code: 30 }, MacroStep::Key { code: 31 }],
        },
        Action::OneShot {
            effect: Hold::Modifier {
                modifier: Modifier::LeftShift,
            },
            timeout: None,
        },
        Action::NoOp,
    ];
    for id in LayoutId::ALL {
        for release in ChordRelease::ALL {
            let mut p = chords_on_jk(id, &actions);
            for chord in &mut p.chords {
                chord.release = release;
                chord.timeout = 65535;
            }
            p.chords[0].disabled_layers.insert(LayerId(1));
            p.chords_min_idle = 30;
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
            let text = generate(&p).unwrap();
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {release:?}:\n{text}"
            );
        }
    }
}

#[test]
fn a_chord_fires_when_its_keys_are_pressed_together_in_kanatas_simulator() {
    let text = generate(&chords_on_jk(LayoutId::Iso, &[Action::Key { code: 45 }])).unwrap();
    // J and K within the chord's timeout give X alone
    let together = simulate(
        "chord-together",
        &text,
        "d:j t:10 d:k t:30 u:j t:10 u:k t:200",
    );
    assert_eq!(pressed(&together), ["X"], "{together:?}\n{text}");
    // pressed apart, each types itself
    let apart = simulate(
        "chord-apart",
        &text,
        "d:j t:20 u:j t:200 d:k t:20 u:k t:200",
    );
    assert_eq!(pressed(&apart), ["J", "K"], "{apart:?}\n{text}");
    // the second key after the timeout: no chord
    let late = simulate("chord-late", &text, "d:j t:150 d:k t:20 u:k u:j t:200");
    assert!(
        !pressed(&late).contains(&"X".to_owned()),
        "{late:?}\n{text}"
    );
}

/// A preset on `layout` with the leader on Caps Lock and the sequences J K giving `action` and J L giving Z.
fn sequences_on_caps(layout: LayoutId, action: Action) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0].keys.insert(58, Action::Leader);
    p.sequences = vec![
        Sequence {
            keys: vec![36, 37],
            action,
        },
        Sequence {
            keys: vec![36, 38],
            action: Action::Key { code: 44 },
        },
    ];
    p
}

#[test]
fn every_leader_sequence_passes_kanata_check() {
    let actions = [
        Action::Key { code: 45 },
        Action::Macro {
            steps: vec![MacroStep::Key { code: 2 }, MacroStep::Key { code: 3 }],
        },
        Action::NoOp,
        Action::Unicode { codepoint: 0xE9 },
    ];
    for id in LayoutId::ALL {
        for (action, mode) in actions.iter().zip(SequenceInputMode::ALL.iter().cycle()) {
            let mut p = sequences_on_caps(id, action.clone());
            p.sequence_input_mode = *mode;
            p.sequence_timeout = 600;
            p.sequences.push(Sequence {
                keys: vec![2, 11],
                action: Action::Key { code: 46 },
            });
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
            let text = generate(&p).unwrap();
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {mode:?}:\n{text}"
            );
        }
    }
}

#[test]
fn a_leader_sequence_gives_its_action_in_kanatas_simulator() {
    let text = generate(&sequences_on_caps(LayoutId::Iso, Action::Key { code: 45 })).unwrap();
    // the leader, then J K: X alone, the keys typed into the sequence hidden
    let typed = simulate(
        "sequence",
        &text,
        "d:caps t:20 u:caps t:20 d:j t:20 u:j t:20 d:k t:20 u:k t:300",
    );
    assert_eq!(pressed(&typed), ["X"], "{typed:?}\n{text}");
    // the other sequence gives its own action
    let other = simulate(
        "sequence-other",
        &text,
        "d:caps t:20 u:caps t:20 d:j t:20 u:j t:20 d:l t:20 u:l t:300",
    );
    assert_eq!(pressed(&other), ["Z"], "{other:?}\n{text}");
    // without the leader, the keys type themselves
    let plain = simulate(
        "sequence-none",
        &text,
        "d:j t:20 u:j t:20 d:k t:20 u:k t:300",
    );
    assert_eq!(pressed(&plain), ["J", "K"], "{plain:?}\n{text}");
}
