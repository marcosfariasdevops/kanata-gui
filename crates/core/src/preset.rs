//! The preset model: what the app stores for an app preset (ADR 0004) and generates a .kbd from.
//!
//! A preset names a physical layout and holds an ordered list of layers, the first being the base
//! layer. Each layer maps evdev codes to actions; a key with no entry is passthrough. The model
//! serialises to JSON with a top-level integer `schema`; reading older or newer versions is the
//! store's job (#52), this module only holds the field and the current number.
//!
//! Every type here refuses unknown fields, so a file written by a newer app fails to load instead
//! of silently losing data. Adding a field to the file format therefore bumps [`SCHEMA`], with a
//! migration in the store. Schema 2 (#33) added the tap-hold action and the preset's tap-hold timings, schema 3 (#34) the
//! one-shot action and the preset's one-shot timeout, schema 4 (#35) the macro action, and schema 5 (#31) the preset's
//! `process-unmapped-keys` setting and its keyboards to leave alone, and schema 6 (#68, #71) the opposite-hand tap-holds and a tap-hold's prior-idle time, the tap-dance action and the caps-word action: an older app sees a file of a newer schema as too
//! new and offers it read-only, where it would otherwise call it invalid.

use crate::devices;
use crate::layout::LayoutId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The schema version `Preset::new` writes.
pub const SCHEMA: u32 = 6;

/// The preset's one-shot timeout when it sets none, in milliseconds (kanata's own example value, #34).
pub const ONE_SHOT_TIMEOUT: u16 = 500;

/// How long a tap-dance waits for the next tap when the key sets none, in milliseconds (#71).
pub const TAP_DANCE_TIMEOUT: u16 = 200;

/// How long caps-word lasts without a key when the key sets none, in milliseconds (kanata's own example, #71).
pub const CAPS_WORD_TIMEOUT: u16 = 2000;

/// The fewest steps a tap-dance has: one is no dance.
pub const TAP_DANCE_MIN_STEPS: usize = 2;

/// The most steps a tap-dance has: more taps than that are not something to remember.
pub const TAP_DANCE_MAX_STEPS: usize = 8;

/// A layer's identity: stable across renames, so actions that point at a layer survive one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayerId(pub u32);

/// A modifier key held together with another key, in kanata's left/right spelling.
///
/// The variants are in the order the generator writes them, so a set of modifiers always gives
/// the same prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    /// `C-`
    LeftCtrl,
    /// `RC-`
    RightCtrl,
    /// `S-`
    LeftShift,
    /// `RS-`
    RightShift,
    /// `A-`
    LeftAlt,
    /// `RA-` (also `AG-`): `AltGr` on most layouts.
    RightAlt,
    /// `M-`
    LeftMeta,
    /// `RM-`
    RightMeta,
}

impl Modifier {
    /// The prefix kanata's parser reads (parser/src/cfg/mod.rs, `KEYMODI`).
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Modifier::LeftCtrl => "C-",
            Modifier::RightCtrl => "RC-",
            Modifier::LeftShift => "S-",
            Modifier::RightShift => "RS-",
            Modifier::LeftAlt => "A-",
            Modifier::RightAlt => "RA-",
            Modifier::LeftMeta => "M-",
            Modifier::RightMeta => "RM-",
        }
    }

    /// kanata's name of the key that holds the modifier, as an action of its own (a tap-hold's hold).
    #[must_use]
    pub fn key_name(self) -> &'static str {
        match self {
            Modifier::LeftCtrl => "lctl",
            Modifier::RightCtrl => "rctl",
            Modifier::LeftShift => "lsft",
            Modifier::RightShift => "rsft",
            Modifier::LeftAlt => "lalt",
            Modifier::RightAlt => "ralt",
            Modifier::LeftMeta => "lmet",
            Modifier::RightMeta => "rmet",
        }
    }
}

/// How a tap-hold decides between its tap and its hold (#33): the variants of kanata's `tap-hold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TapHoldVariant {
    /// `tap-hold`: by time alone.
    TapHold,
    /// `tap-hold-press`: another key pressed while it is down makes it a hold.
    TapHoldPress,
    /// `tap-hold-release`: another key pressed and released while it is down makes it a hold.
    TapHoldRelease,
    /// `tap-hold-opposite-hand` (#68): a key of the other hand pressed while it is down makes it a hold, a key of the
    /// same hand a tap. Which key belongs to which hand is `defhands`, which the generator writes from the layout.
    TapHoldOppositeHand,
    /// `tap-hold-opposite-hand-release` (#68): like [`TapHoldVariant::TapHoldOppositeHand`], but waits for the other
    /// hand's key to be released too, so a fast roll over both hands stays a tap.
    TapHoldOppositeHandRelease,
}

impl TapHoldVariant {
    /// The variants, in the order the panel lists them.
    pub const ALL: [TapHoldVariant; 5] = [
        TapHoldVariant::TapHold,
        TapHoldVariant::TapHoldPress,
        TapHoldVariant::TapHoldRelease,
        TapHoldVariant::TapHoldOppositeHand,
        TapHoldVariant::TapHoldOppositeHandRelease,
    ];

    /// The action's name in a config.
    #[must_use]
    pub const fn kanata_name(self) -> &'static str {
        match self {
            TapHoldVariant::TapHold => "tap-hold",
            TapHoldVariant::TapHoldPress => "tap-hold-press",
            TapHoldVariant::TapHoldRelease => "tap-hold-release",
            TapHoldVariant::TapHoldOppositeHand => "tap-hold-opposite-hand",
            TapHoldVariant::TapHoldOppositeHandRelease => "tap-hold-opposite-hand-release",
        }
    }

    /// The variant decides by the hand of the other key, which needs the config's `defhands` (#68), and takes its
    /// timings as options after the action and not as the two leading numbers of `tap-hold`.
    #[must_use]
    pub const fn needs_hands(self) -> bool {
        matches!(
            self,
            TapHoldVariant::TapHoldOppositeHand | TapHoldVariant::TapHoldOppositeHandRelease
        )
    }

    /// The variant decides on other keys' presses and releases, which kanata sees only for the keys it processes: a
    /// config that uses it has `process-unmapped-keys yes`.
    #[must_use]
    pub const fn needs_unmapped_keys(self) -> bool {
        !matches!(self, TapHoldVariant::TapHold)
    }
}

/// What a tap-hold does while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Hold {
    /// A modifier.
    Modifier { modifier: Modifier },
    /// A layer, active while the key is held (`layer-while-held`).
    Layer { layer: LayerId },
}

fn default_one_shot_timeout() -> u16 {
    ONE_SHOT_TIMEOUT
}

// why: serde's skip_serializing_if passes a reference
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_default_one_shot_timeout(timeout: &u16) -> bool {
    *timeout == ONE_SHOT_TIMEOUT
}

/// The timings of every tap-hold of a preset, in milliseconds, which a key may override (#33). The preset's settings
/// page (#31) is where the user sets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TapHoldTimings {
    /// kanata's `$tap-repress-timeout`: pressed again within it after a tap, the key taps again at once. 0 turns it off.
    pub tap_timeout: u16,
    /// kanata's `$hold-timeout`: held this long, the key is a hold. At least 1.
    pub hold_timeout: u16,
}

impl Default for TapHoldTimings {
    fn default() -> Self {
        Self {
            tap_timeout: 200,
            hold_timeout: 200,
        }
    }
}

impl TapHoldTimings {
    // why: serde's skip_serializing_if passes a reference
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The timings as kanata can run them: a hold timeout of 0 is not one (it is at least 1).
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            hold_timeout: self.hold_timeout.max(1),
            ..self
        }
    }
}

/// The most steps a macro has (#35): kanata takes more, but a macro that long is better typed than edited step by step.
pub const MACRO_MAX_STEPS: usize = 32;

/// The longest delay of a macro step, in milliseconds. kanata takes up to 65535; the least it takes is 1.
pub const MACRO_MAX_DELAY_MS: u16 = 5000;

/// One step of a macro (#35): a key tapped, a key tapped with modifiers held, or a wait.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MacroStep {
    /// A key, by evdev code.
    Key { code: u16 },
    /// A key with modifiers held while it is tapped (an output chord, `S-a`).
    KeyWithMods { mods: BTreeSet<Modifier>, code: u16 },
    /// A wait of `ms` milliseconds, from 1 to [`MACRO_MAX_DELAY_MS`].
    Delay { ms: u16 },
}

impl MacroStep {
    /// Whether kanata takes the step and the model allows it: a delay within its limits.
    #[must_use]
    pub const fn fits(&self) -> bool {
        !matches!(self, MacroStep::Delay { ms } if *ms == 0 || *ms > MACRO_MAX_DELAY_MS)
    }
}

/// Whether `steps` is a macro the model allows: one to [`MACRO_MAX_STEPS`] steps, each within its limits.
#[must_use]
pub fn macro_fits(steps: &[MacroStep]) -> bool {
    !steps.is_empty() && steps.len() <= MACRO_MAX_STEPS && steps.iter().all(MacroStep::fits)
}

/// Whether `steps` is a tap-dance the model allows (#71): [`TAP_DANCE_MIN_STEPS`] to [`TAP_DANCE_MAX_STEPS`] steps, each a
/// key or a key with modifiers (a delay is not an action of a tap count).
#[must_use]
pub fn dance_fits(steps: &[MacroStep]) -> bool {
    (TAP_DANCE_MIN_STEPS..=TAP_DANCE_MAX_STEPS).contains(&steps.len())
        && steps
            .iter()
            .all(|step| !matches!(step, MacroStep::Delay { .. }))
}

/// What a physical key does on a layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// The key means the same as on the base layer, on every layer. The generated file writes the
    /// key's own name on the base layer and `_` elsewhere, and its `defcfg` has
    /// `delegate-to-first-layer yes`, so a layer reached by `layer-switch` falls back to the base
    /// layer's action and not to the bare key.
    Passthrough,
    /// Another key, by evdev code.
    Key { code: u16 },
    /// Another key with modifiers held, by evdev code.
    KeyWithMods { mods: BTreeSet<Modifier>, code: u16 },
    /// The key does nothing (`XX`).
    NoOp,
    /// A layer active while the key is held (`layer-while-held`).
    LayerWhileHeld { layer: LayerId },
    /// Switch to a layer until another switch (`layer-switch`).
    LayerSwitch { layer: LayerId },
    /// Another key when tapped, a modifier or a layer when held (#33). A timeout of `None` is the preset's
    /// [`TapHoldTimings`].
    TapHold {
        variant: TapHoldVariant,
        /// The key sent when tapped, by evdev code.
        tap: u16,
        hold: Hold,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tap_timeout: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold_timeout: Option<u16>,
        /// kanata's `(require-prior-idle <ms>)` (#68): another key pressed this long or less before this one makes it
        /// a tap at once, so fast typing sets off no hold. `None` writes none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prior_idle: Option<u16>,
    },
    /// The steps in order, each tapped (`macro`, #35). The limits ([`macro_fits`]) are checked when the config is generated,
    /// so a hand-edited or imported file that breaks them is refused there, not when it is read.
    Macro { steps: Vec<MacroStep> },
    /// The next key press gets a modifier, or lands on a layer, without holding anything (#34, kanata's
    /// `one-shot-press`). A timeout of `None` is the preset's [`Preset::one_shot_timeout`].
    OneShot {
        effect: Hold,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout: Option<u16>,
    },
    /// A key for each count of taps in a row (`tap-dance`, #71): the first step on one tap, the second on two. A step is
    /// a key or a key with modifiers ([`dance_fits`], checked when the config is generated). A timeout of `None` is
    /// [`TAP_DANCE_TIMEOUT`].
    TapDance {
        steps: Vec<MacroStep>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout: Option<u16>,
    },
    /// Capitalises the letters typed until a key that is not part of a word ends it, or no key comes for the timeout
    /// (`caps-word`, #71). With `toggle` (`caps-word-toggle`), pressing it while it is on ends it. A timeout of `None` is
    /// [`CAPS_WORD_TIMEOUT`].
    CapsWord {
        #[serde(default, skip_serializing_if = "is_false")]
        toggle: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout: Option<u16>,
    },
}

impl Action {
    /// The layer the action makes active, if it does.
    #[must_use]
    pub const fn target(&self) -> Option<LayerId> {
        match self {
            Action::LayerWhileHeld { layer }
            | Action::LayerSwitch { layer }
            | Action::TapHold {
                hold: Hold::Layer { layer },
                ..
            }
            | Action::OneShot {
                effect: Hold::Layer { layer },
                ..
            } => Some(*layer),
            _ => None,
        }
    }
}

/// One layer: a name to show, and the actions of the keys that are not passthrough.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: LayerId,
    /// Shown to the user; the generator derives the kanata identifier from it.
    pub name: String,
    /// Keyed by evdev code. A key with no entry is passthrough.
    pub keys: BTreeMap<u16, Action>,
}

/// An app preset.
///
/// The model has the `defcfg` options of the preset's settings page (#31): `process-unmapped-keys` and the keyboards
/// to leave alone; the rest of the generated `defcfg` is fixed (`kbd::DEFCFG`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// The schema version of this file, ADR 0004.
    pub schema: u32,
    pub layout: LayoutId,
    /// The first layer is the base layer.
    pub layers: Vec<Layer>,
    /// The timings of the tap-holds (#33); left out of the file while they are the defaults.
    #[serde(default, skip_serializing_if = "TapHoldTimings::is_default")]
    pub tap_hold: TapHoldTimings,
    /// `process-unmapped-keys yes` (#31): kanata also processes the keys the layout does not have. A config with a
    /// `tap-hold-press` or `tap-hold-release` has it on whatever this says ([`Preset::needs_unmapped_keys`]). Left out
    /// of the file while off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub process_unmapped_keys: bool,
    /// The names of the keyboards kanata leaves alone, `linux-dev-names-exclude` (#31); each a name that
    /// [`devices::writable`] accepts. A device option, which a running kanata reads only at start (ADR 0003): a change
    /// restarts it. Left out of the file while empty.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub excluded_devices: BTreeSet<String>,
    /// How long a one-shot key waits for the next press, in milliseconds, which a key may override (#34); left out of
    /// the file while it is the default. At least 1.
    #[serde(
        default = "default_one_shot_timeout",
        skip_serializing_if = "is_default_one_shot_timeout"
    )]
    pub one_shot_timeout: u16,
}

// why: serde's skip_serializing_if passes a reference
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl Preset {
    /// A preset at the current schema with a single empty base layer named `base`.
    #[must_use]
    pub fn new(layout: LayoutId) -> Preset {
        Preset {
            schema: SCHEMA,
            layout,
            layers: vec![Layer {
                id: LayerId(0),
                name: "base".to_owned(),
                keys: BTreeMap::new(),
            }],
            tap_hold: TapHoldTimings::default(),
            process_unmapped_keys: false,
            excluded_devices: BTreeSet::new(),
            one_shot_timeout: ONE_SHOT_TIMEOUT,
        }
    }

    /// Whether a key decides on other keys' presses and releases (`tap-hold-press`, `tap-hold-release`), which kanata
    /// sees only for the keys it processes: the config has `process-unmapped-keys yes`.
    #[must_use]
    pub fn needs_unmapped_keys(&self) -> bool {
        self.layers
            .iter()
            .flat_map(|layer| layer.keys.values())
            .any(|action| {
                matches!(action, Action::TapHold { variant, .. } if variant.needs_unmapped_keys())
            })
    }

    /// Whether a key is a tap-hold that decides by the hand of the other key: the config needs `defhands` (#68).
    #[must_use]
    pub fn needs_hands(&self) -> bool {
        self.layers
            .iter()
            .flat_map(|layer| layer.keys.values())
            .any(
                |action| matches!(action, Action::TapHold { variant, .. } if variant.needs_hands()),
            )
    }

    /// Whether the generated config has `process-unmapped-keys yes`: the setting, or a key that needs it.
    #[must_use]
    pub fn processes_unmapped_keys(&self) -> bool {
        self.process_unmapped_keys || self.needs_unmapped_keys()
    }

    /// Sets `process-unmapped-keys`; whether that changed the preset.
    pub fn set_process_unmapped_keys(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.process_unmapped_keys, on) != on
    }

    /// Sets how long a one-shot waits for the next press, 0 raised to 1; whether that changed the preset.
    pub fn set_one_shot_timeout(&mut self, timeout: u16) -> bool {
        let timeout = timeout.max(1);
        std::mem::replace(&mut self.one_shot_timeout, timeout) != timeout
    }

    /// Sets the timings every tap-hold takes that has none of its own, a hold timeout of 0 raised to 1; whether that
    /// changed the preset.
    pub fn set_tap_hold(&mut self, timings: TapHoldTimings) -> bool {
        let timings = timings.clamped();
        std::mem::replace(&mut self.tap_hold, timings) != timings
    }

    /// Has kanata leave the keyboard `name` alone, or stop doing so; whether that changed the preset. A name that
    /// [`devices::writable`] refuses is never excluded (taking one out always works).
    pub fn set_device_excluded(&mut self, name: &str, excluded: bool) -> bool {
        if excluded {
            devices::writable(name) && self.excluded_devices.insert(name.to_owned())
        } else {
            self.excluded_devices.remove(name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_has_the_schema_and_round_trips() {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(
            30,
            Action::KeyWithMods {
                mods: [Modifier::RightAlt, Modifier::LeftCtrl].into(),
                code: 31,
            },
        );
        p.layers[0]
            .keys
            .insert(31, Action::LayerSwitch { layer: LayerId(0) });
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.starts_with(r#"{"schema":6,"layout":"iso","#), "{json}");
        assert!(json.contains(r#""type":"key_with_mods""#), "{json}");
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
    }

    #[test]
    fn every_tap_hold_round_trips_through_json() {
        let mut p = Preset::new(LayoutId::Iso);
        p.tap_hold = TapHoldTimings {
            tap_timeout: 150,
            hold_timeout: 250,
        };
        for (n, variant) in (30..).zip(TapHoldVariant::ALL) {
            p.layers[0].keys.insert(
                n,
                Action::TapHold {
                    variant,
                    tap: 31,
                    hold: Hold::Modifier {
                        modifier: Modifier::LeftCtrl,
                    },
                    tap_timeout: None,
                    hold_timeout: Some(300),
                    prior_idle: Some(150),
                },
            );
        }
        p.layers[0].keys.insert(
            40,
            Action::TapHold {
                variant: TapHoldVariant::TapHold,
                tap: 31,
                hold: Hold::Layer { layer: LayerId(0) },
                tap_timeout: Some(0),
                hold_timeout: None,
                prior_idle: None,
            },
        );
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""variant":"tap_hold_release""#), "{json}");
        assert!(
            json.contains(r#""variant":"tap_hold_opposite_hand_release""#),
            "{json}"
        );
        assert!(json.contains(r#""prior_idle":150"#), "{json}");
        assert!(
            json.contains(r#""hold":{"type":"layer","layer":0}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
        // the default timings and the absent overrides are left out
        let plain = serde_json::to_string(&Preset::new(LayoutId::Iso)).unwrap();
        assert!(!plain.contains("tap_hold"), "{plain}");
        assert_eq!(
            serde_json::from_str::<Preset>(&plain).unwrap().tap_hold,
            TapHoldTimings::default()
        );
    }

    #[test]
    fn the_settings_round_trip_and_are_left_out_while_they_are_the_defaults() {
        let mut p = Preset::new(LayoutId::Iso);
        let plain = serde_json::to_string(&p).unwrap();
        assert!(
            !plain.contains("process_unmapped_keys") && !plain.contains("excluded_devices"),
            "{plain}"
        );
        assert!(p.set_process_unmapped_keys(true));
        assert!(!p.set_process_unmapped_keys(true));
        assert!(p.set_device_excluded("B kbd", true));
        assert!(p.set_device_excluded("A \"kbd\"", true));
        assert!(!p.set_device_excluded("A \"kbd\"", true));
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""process_unmapped_keys":true"#), "{json}");
        // sorted, so the same preset gives the same file
        assert!(
            json.contains(r#""excluded_devices":["A \"kbd\"","B kbd"]"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
        assert!(p.set_device_excluded("B kbd", false));
        assert!(!p.set_device_excluded("B kbd", false));
    }

    #[test]
    fn a_name_that_cannot_be_written_is_not_excluded() {
        let mut p = Preset::new(LayoutId::Iso);
        for name in ["", "two\nlines", "ends\"#x"] {
            assert!(!p.set_device_excluded(name, true), "{name:?}");
        }
        assert!(p.excluded_devices.is_empty());
    }

    #[test]
    fn the_timings_are_kept_and_a_hold_timeout_of_zero_is_raised() {
        let mut p = Preset::new(LayoutId::Iso);
        assert!(!p.set_tap_hold(TapHoldTimings::default()));
        let timings = TapHoldTimings {
            tap_timeout: 0,
            hold_timeout: 0,
        };
        assert!(p.set_tap_hold(timings));
        assert_eq!(p.tap_hold.hold_timeout, 1);
        assert_eq!(p.tap_hold.tap_timeout, 0);
        assert!(!p.set_tap_hold(timings));
    }

    #[test]
    fn unmapped_keys_are_processed_on_the_setting_or_for_a_key_that_needs_them() {
        let mut p = Preset::new(LayoutId::Iso);
        assert!(!p.processes_unmapped_keys());
        p.layers[0].keys.insert(
            30,
            Action::TapHold {
                variant: TapHoldVariant::TapHoldRelease,
                tap: 31,
                hold: Hold::Modifier {
                    modifier: Modifier::LeftCtrl,
                },
                tap_timeout: None,
                hold_timeout: None,
                prior_idle: None,
            },
        );
        assert!(p.needs_unmapped_keys() && p.processes_unmapped_keys());
        assert!(!p.process_unmapped_keys);
    }

    #[test]
    fn only_the_opposite_hand_variants_need_the_hands() {
        let mut p = Preset::new(LayoutId::Iso);
        assert!(!p.needs_hands());
        let with = |variant| Action::TapHold {
            variant,
            tap: 31,
            hold: Hold::Modifier {
                modifier: Modifier::LeftCtrl,
            },
            tap_timeout: None,
            hold_timeout: None,
            prior_idle: None,
        };
        p.layers[0]
            .keys
            .insert(30, with(TapHoldVariant::TapHoldRelease));
        assert!(!p.needs_hands());
        for variant in [
            TapHoldVariant::TapHoldOppositeHand,
            TapHoldVariant::TapHoldOppositeHandRelease,
        ] {
            p.layers[0].keys.insert(30, with(variant));
            assert!(p.needs_hands() && p.needs_unmapped_keys(), "{variant:?}");
        }
    }

    #[test]
    fn a_tap_dance_and_a_caps_word_round_trip_and_leave_out_their_defaults() {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(
            30,
            Action::TapDance {
                steps: vec![
                    MacroStep::Key { code: 30 },
                    MacroStep::KeyWithMods {
                        mods: [Modifier::LeftCtrl].into(),
                        code: 46,
                    },
                ],
                timeout: None,
            },
        );
        p.layers[0].keys.insert(
            58,
            Action::CapsWord {
                toggle: false,
                timeout: None,
            },
        );
        p.layers[0].keys.insert(
            59,
            Action::CapsWord {
                toggle: true,
                timeout: Some(900),
            },
        );
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#"{"type":"tap_dance","steps":["#), "{json}");
        assert!(json.contains(r#"{"type":"caps_word"}"#), "{json}");
        assert!(
            json.contains(r#"{"type":"caps_word","toggle":true,"timeout":900}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
    }

    #[test]
    fn a_tap_dance_has_two_to_eight_steps_none_of_them_a_delay() {
        let key = MacroStep::Key { code: 30 };
        assert!(!dance_fits(&[]));
        assert!(!dance_fits(std::slice::from_ref(&key)));
        assert!(dance_fits(&[key.clone(), key.clone()]));
        let steps = |n| std::iter::repeat_n(key.clone(), n).collect::<Vec<_>>();
        assert!(dance_fits(&steps(TAP_DANCE_MAX_STEPS)));
        assert!(!dance_fits(&steps(TAP_DANCE_MAX_STEPS + 1)));
        assert!(!dance_fits(&[key, MacroStep::Delay { ms: 10 }]));
    }

    #[test]
    fn a_macro_round_trips_through_json_and_has_its_limits() {
        let steps = vec![
            MacroStep::Key { code: 30 },
            MacroStep::KeyWithMods {
                mods: [Modifier::LeftCtrl, Modifier::LeftShift].into(),
                code: 20,
            },
            MacroStep::Delay { ms: 250 },
            MacroStep::Key { code: 2 },
        ];
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(
            30,
            Action::Macro {
                steps: steps.clone(),
            },
        );
        let json = serde_json::to_string(&p).unwrap();
        assert!(
            json.contains(r#"{"type":"macro","steps":[{"type":"key","code":30},"#),
            "{json}"
        );
        assert!(json.contains(r#"{"type":"delay","ms":250}"#), "{json}");
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
        assert!(macro_fits(&steps));
        assert!(!macro_fits(&[]), "a macro has a step");
        let long = vec![MacroStep::Key { code: 30 }; MACRO_MAX_STEPS];
        assert!(macro_fits(&long));
        let too_long = vec![MacroStep::Key { code: 30 }; MACRO_MAX_STEPS + 1];
        assert!(!macro_fits(&too_long));
        assert!(macro_fits(&[MacroStep::Delay { ms: 1 }]));
        assert!(macro_fits(&[MacroStep::Delay {
            ms: MACRO_MAX_DELAY_MS
        }]));
        assert!(!macro_fits(&[MacroStep::Delay { ms: 0 }]));
        assert!(!macro_fits(&[MacroStep::Delay {
            ms: MACRO_MAX_DELAY_MS + 1
        }]));
        // a step with a field it does not have is refused
        assert!(serde_json::from_str::<MacroStep>(r#"{"type":"delay","ms":5,"x":1}"#).is_err());
    }

    #[test]
    fn a_one_shot_round_trips_through_json() {
        let mut p = Preset::new(LayoutId::Iso);
        p.one_shot_timeout = 800;
        p.layers[0].keys.insert(
            30,
            Action::OneShot {
                effect: Hold::Modifier {
                    modifier: Modifier::LeftShift,
                },
                timeout: None,
            },
        );
        p.layers[0].keys.insert(
            31,
            Action::OneShot {
                effect: Hold::Layer { layer: LayerId(0) },
                timeout: Some(300),
            },
        );
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""type":"one_shot""#), "{json}");
        assert!(json.contains(r#""one_shot_timeout":800"#), "{json}");
        assert!(json.contains(r#""timeout":300"#), "{json}");
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
        // the default timeout and the absent override are left out
        let plain = serde_json::to_string(&Preset::new(LayoutId::Iso)).unwrap();
        assert!(!plain.contains("one_shot"), "{plain}");
        assert_eq!(
            serde_json::from_str::<Preset>(&plain)
                .unwrap()
                .one_shot_timeout,
            ONE_SHOT_TIMEOUT
        );
    }

    #[test]
    fn unknown_fields_are_refused() {
        let json = serde_json::to_string(&Preset::new(LayoutId::Ansi)).unwrap();
        let extra = json.replacen('{', r#"{"future":1,"#, 1);
        assert!(serde_json::from_str::<Preset>(&extra).is_err());
        let layer = json.replacen(r#""id":0"#, r#""id":0,"future":1"#, 1);
        assert!(serde_json::from_str::<Preset>(&layer).is_err());
        // serde cannot refuse extra fields on the unit variants of a tagged enum, only on the others.
        let action = r#"{"type":"key","code":1,"future":1}"#;
        assert!(serde_json::from_str::<Action>(action).is_err());
    }
}
