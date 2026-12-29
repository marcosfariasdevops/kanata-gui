//! Preset templates (#36): a new preset that starts from a common setup, built from the actions the app already has
//! (tap-hold, one-shot, caps-word, a layer held), with no model of its own.
//!
//! A template is a short list of keys and what they do (`Template::apply`), and it names no key but those: applied to a
//! preset it sets those keys and leaves every other key, and every layer it does not add, as it was. Every key a template
//! names is on every physical layout ([`crate::layout::LayoutId`]), a test of this module; and the config each one
//! generates is accepted by `kanata --check` on each layout and does what the template says in kanata's simulator
//! (`crates/core/tests/kanata_check.rs`).

use crate::preset::{Action, Hold, LayerId, Modifier, Preset, TapHoldVariant};
use crate::text::Message;

/// Esc, by evdev code.
const KEY_ESC: u16 = 1;
/// Tab, by evdev code.
const KEY_TAB: u16 = 15;
/// Left Shift, by evdev code.
const KEY_LEFTSHIFT: u16 = 42;
/// Right Shift, by evdev code.
const KEY_RIGHTSHIFT: u16 = 54;
/// The space bar, by evdev code.
const KEY_SPACE: u16 = 57;
/// Caps Lock, by evdev code.
const KEY_CAPSLOCK: u16 = 58;

/// The home row, from the left hand's A to the right hand's semicolon, with the modifier each key holds: the same four
/// modifiers on each hand, mirrored (Meta, Alt, Ctrl and Shift out from the little finger on the left, the reverse on the
/// right). Both Alt keys are Left Alt: Right Alt is `AltGr` on the ISO and ABNT2 layouts, which would make L type
/// accented letters instead of a modifier.
const HOME_ROW: [(u16, Modifier); 8] = [
    (30, Modifier::LeftMeta),   // A
    (31, Modifier::LeftAlt),    // S
    (32, Modifier::LeftCtrl),   // D
    (33, Modifier::LeftShift),  // F
    (36, Modifier::RightShift), // J
    (37, Modifier::RightCtrl),  // K
    (38, Modifier::LeftAlt),    // L
    (39, Modifier::RightMeta),  // ;
];

/// The home row's own tap and hold timings, in milliseconds, whatever the preset's: a hold that is slower to start than a
/// typist's roll keeps fast typing from turning into modifiers.
const HOME_ROW_TAP_MS: u16 = 150;
const HOME_ROW_HOLD_MS: u16 = 200;

/// The navigation layer's keys, H J K L, and the arrow each one is (left, down, up, right), by evdev code.
const NAVIGATION: [(u16, u16); 4] = [
    (35, 105), // H: left
    (36, 108), // J: down
    (37, 103), // K: up
    (38, 106), // L: right
];

/// The name of the layer the navigation template adds, which the user may rename.
const NAVIGATION_LAYER: &str = "nav";

/// The space layer's keys and what each one is, by evdev code: the arrangement known as `SpaceFN`, with the arrows on
/// I J K L, the keys that move further around them, and F1 to F12 on the number row, for a keyboard without those keys.
const SPACE: [(u16, u16); 20] = [
    (23, 103), // I: up
    (36, 105), // J: left
    (37, 108), // K: down
    (38, 106), // L: right
    (22, 102), // U: Home
    (24, 107), // O: End
    (35, 104), // H: Page Up
    (49, 109), // N: Page Down
    (2, 59),   // 1: F1
    (3, 60),   // 2: F2
    (4, 61),   // 3: F3
    (5, 62),   // 4: F4
    (6, 63),   // 5: F5
    (7, 64),   // 6: F6
    (8, 65),   // 7: F7
    (9, 66),   // 8: F8
    (10, 67),  // 9: F9
    (11, 68),  // 0: F10
    (12, 87),  // the key after 0: F11
    (13, 88),  // the key before Backspace: F12
];

/// The name of the layer the space template adds.
const SPACE_LAYER: &str = "space";

/// The numbers layer's keys and the digit each one is, by evdev code: a numpad's arrangement under the right hand, with 0
/// on the space bar. They are the digits of the number row and not the numpad's own, which are arrows while Num Lock is
/// off.
const NUMBERS: [(u16, u16); 10] = [
    (22, 8),         // U: 7
    (23, 9),         // I: 8
    (24, 10),        // O: 9
    (36, 5),         // J: 4
    (37, 6),         // K: 5
    (38, 7),         // L: 6
    (50, 2),         // M: 1
    (51, 3),         // comma: 2
    (52, 4),         // period: 3
    (KEY_SPACE, 11), // the space bar: 0
];

/// The name of the layer the numbers template adds.
const NUMBERS_LAYER: &str = "num";

/// A setup a new preset can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Caps Lock is Esc when tapped and Ctrl when held.
    CapsEscCtrl,
    /// The home row's keys are the modifiers when held, with `tap-hold-release`.
    HomeRowMods,
    /// Caps Lock is Esc and Esc is Caps Lock.
    SwapCapsEsc,
    /// Caps Lock is a caps-word, which a second press ends.
    CapsWord,
    /// Each Shift is a one-shot, on the preset's timeout.
    OneShotShift,
    /// Caps Lock held brings a layer with the arrows on H J K L.
    NavigationLayer,
    /// The space bar is itself when tapped and brings a layer with the arrows, the keys around them and F1 to
    /// F12 when held.
    SpaceLayer,
    /// Tab is itself when tapped and brings a layer with a numpad under the right hand when held.
    NumbersLayer,
}

impl Template {
    /// The templates, in the order the new preset page lists them.
    pub const ALL: [Template; 8] = [
        Template::CapsEscCtrl,
        Template::HomeRowMods,
        Template::SwapCapsEsc,
        Template::CapsWord,
        Template::OneShotShift,
        Template::NavigationLayer,
        Template::SpaceLayer,
        Template::NumbersLayer,
    ];

    /// What the page calls the template, which is also the name a preset made from it is given.
    #[must_use]
    pub const fn name(self) -> Message {
        match self {
            Template::CapsEscCtrl => Message::TemplateCapsEscCtrl,
            Template::HomeRowMods => Message::TemplateHomeRowMods,
            Template::SwapCapsEsc => Message::TemplateSwapCapsEsc,
            Template::CapsWord => Message::TemplateCapsWord,
            Template::OneShotShift => Message::TemplateOneShotShift,
            Template::NavigationLayer => Message::TemplateNavigationLayer,
            Template::SpaceLayer => Message::TemplateSpaceLayer,
            Template::NumbersLayer => Message::TemplateNumbersLayer,
        }
    }

    /// One line on what the template does, and for the home row what it costs.
    #[must_use]
    pub const fn about(self) -> Message {
        match self {
            Template::CapsEscCtrl => Message::TemplateCapsEscCtrlAbout,
            Template::HomeRowMods => Message::TemplateHomeRowModsAbout,
            Template::SwapCapsEsc => Message::TemplateSwapCapsEscAbout,
            Template::CapsWord => Message::TemplateCapsWordAbout,
            Template::OneShotShift => Message::TemplateOneShotShiftAbout,
            Template::NavigationLayer => Message::TemplateNavigationLayerAbout,
            Template::SpaceLayer => Message::TemplateSpaceLayerAbout,
            Template::NumbersLayer => Message::TemplateNumbersLayerAbout,
        }
    }

    /// The keys of the base layer the template sets, by evdev code, in the order of the key code.
    #[must_use]
    #[cfg(test)]
    pub fn keys(self) -> Vec<u16> {
        let mut keys = match self {
            Template::CapsEscCtrl | Template::CapsWord | Template::NavigationLayer => {
                vec![KEY_CAPSLOCK]
            }
            Template::SwapCapsEsc => vec![KEY_CAPSLOCK, KEY_ESC],
            Template::OneShotShift => vec![KEY_LEFTSHIFT, KEY_RIGHTSHIFT],
            Template::SpaceLayer => vec![KEY_SPACE],
            Template::NumbersLayer => vec![KEY_TAB],
            Template::HomeRowMods => HOME_ROW.iter().map(|&(code, _)| code).collect(),
        };
        keys.sort_unstable();
        keys
    }

    /// A preset of `layout` with nothing but the template.
    #[must_use]
    pub fn preset(self, layout: crate::layout::LayoutId) -> Preset {
        let mut preset = Preset::new(layout);
        self.apply(&mut preset);
        preset
    }

    /// Sets the template's keys on `preset`: the keys `Template::keys` names on its base layer, which are replaced, and
    /// for a template with a layer a layer of its own, after the others, named `nav`, `space` or `num` (`nav 2` and so on
    /// when the name is taken). Nothing else changes.
    pub(crate) fn apply(self, preset: &mut Preset) {
        match self {
            Template::CapsEscCtrl => set_base(
                preset,
                KEY_CAPSLOCK,
                tap_hold(TapHoldVariant::TapHold, KEY_ESC, Modifier::LeftCtrl),
            ),
            Template::HomeRowMods => {
                for (code, modifier) in HOME_ROW {
                    set_base(
                        preset,
                        code,
                        tap_hold_timed(
                            TapHoldVariant::TapHoldRelease,
                            code,
                            modifier,
                            Some(HOME_ROW_TAP_MS),
                            Some(HOME_ROW_HOLD_MS),
                        ),
                    );
                }
            }
            Template::SwapCapsEsc => {
                set_base(preset, KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
                set_base(preset, KEY_ESC, Action::Key { code: KEY_CAPSLOCK });
            }
            Template::CapsWord => set_base(
                preset,
                KEY_CAPSLOCK,
                Action::CapsWord {
                    toggle: true,
                    timeout: None,
                },
            ),
            Template::OneShotShift => {
                for (code, modifier) in [
                    (KEY_LEFTSHIFT, Modifier::LeftShift),
                    (KEY_RIGHTSHIFT, Modifier::RightShift),
                ] {
                    set_base(
                        preset,
                        code,
                        Action::OneShot {
                            effect: Hold::Modifier { modifier },
                            timeout: None,
                        },
                    );
                }
            }
            Template::NavigationLayer => {
                let layer = add_layer(preset, NAVIGATION_LAYER, &NAVIGATION);
                set_base(preset, KEY_CAPSLOCK, Action::LayerWhileHeld { layer });
            }
            Template::SpaceLayer => {
                let layer = add_layer(preset, SPACE_LAYER, &SPACE);
                set_base(preset, KEY_SPACE, tap_or_layer(KEY_SPACE, layer));
            }
            Template::NumbersLayer => {
                let layer = add_layer(preset, NUMBERS_LAYER, &NUMBERS);
                set_base(preset, KEY_TAB, tap_or_layer(KEY_TAB, layer));
            }
        }
    }
}

/// Adds a layer after the others, called `name` or the next free one of it with a number, where each key of `keys` is the
/// key beside it.
fn add_layer(preset: &mut Preset, name: &str, keys: &[(u16, u16)]) -> LayerId {
    let mut n = 1_u32;
    let layer = loop {
        let free = if n == 1 {
            name.to_owned()
        } else {
            format!("{name} {n}")
        };
        // why: the only refusals are an empty name, which this is not, and a taken one, which the next number is not
        if let Ok(id) = preset.add_layer(&free) {
            break id;
        }
        n += 1;
    };
    if let Some(added) = preset.layers.last_mut() {
        for &(code, output) in keys {
            added.keys.insert(code, Action::Key { code: output });
        }
    }
    layer
}

/// The key `code` itself when tapped and `layer` while held, on the preset's timings. The hold needs another key pressed
/// and released meanwhile, or the time: a key typed over the end of a space is a space and a letter.
fn tap_or_layer(code: u16, layer: LayerId) -> Action {
    Action::TapHold {
        variant: TapHoldVariant::TapHoldRelease,
        tap: code,
        hold: Hold::Layer { layer },
        tap_timeout: None,
        hold_timeout: None,
        prior_idle: None,
    }
}

/// A tap-hold of `variant` that taps `tap` and holds `modifier`, on the preset's timings.
fn tap_hold(variant: TapHoldVariant, tap: u16, modifier: Modifier) -> Action {
    tap_hold_timed(variant, tap, modifier, None, None)
}

/// Like [`tap_hold`], with the key's own timings.
fn tap_hold_timed(
    variant: TapHoldVariant,
    tap: u16,
    modifier: Modifier,
    tap_timeout: Option<u16>,
    hold_timeout: Option<u16>,
) -> Action {
    Action::TapHold {
        variant,
        tap,
        hold: Hold::Modifier { modifier },
        tap_timeout,
        hold_timeout,
        prior_idle: None,
    }
}

/// Sets the key `code` of the base layer, the first.
fn set_base(preset: &mut Preset, code: u16, action: Action) {
    if let Some(base) = preset.layers.first_mut() {
        base.keys.insert(code, action);
    }
}

#[cfg(test)]
mod tests;
