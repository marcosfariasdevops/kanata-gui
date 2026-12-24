//! Preset templates (#36): a new preset that starts from a common setup, built from the actions the app already has
//! (tap-hold, a layer held), with no model of its own.
//!
//! A template is a short list of keys and what they do (`Template::apply`), and it names no key but those: applied to a
//! preset it sets those keys and leaves every other key, and every layer it does not add, as it was. Every key a template
//! names is on every physical layout ([`crate::layout::LayoutId`]), a test of this module; and the config each one
//! generates is accepted by `kanata --check` on each layout and does what the template says in kanata's simulator
//! (`crates/core/tests/kanata_check.rs`).

use crate::preset::{Action, Hold, Modifier, Preset, TapHoldVariant};
use crate::text::Message;

/// Esc, by evdev code.
const KEY_ESC: u16 = 1;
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

/// A setup a new preset can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Caps Lock is Esc when tapped and Ctrl when held.
    CapsEscCtrl,
    /// The home row's keys are the modifiers when held, with `tap-hold-release`.
    HomeRowMods,
    /// Caps Lock held brings a layer with the arrows on H J K L.
    NavigationLayer,
}

impl Template {
    /// The templates, in the order the new preset page lists them.
    pub const ALL: [Template; 3] = [
        Template::CapsEscCtrl,
        Template::HomeRowMods,
        Template::NavigationLayer,
    ];

    /// What the page calls the template, which is also the name a preset made from it is given.
    #[must_use]
    pub const fn name(self) -> Message {
        match self {
            Template::CapsEscCtrl => Message::TemplateCapsEscCtrl,
            Template::HomeRowMods => Message::TemplateHomeRowMods,
            Template::NavigationLayer => Message::TemplateNavigationLayer,
        }
    }

    /// One line on what the template does, and for the home row what it costs.
    #[must_use]
    pub const fn about(self) -> Message {
        match self {
            Template::CapsEscCtrl => Message::TemplateCapsEscCtrlAbout,
            Template::HomeRowMods => Message::TemplateHomeRowModsAbout,
            Template::NavigationLayer => Message::TemplateNavigationLayerAbout,
        }
    }

    /// The keys of the base layer the template sets, by evdev code, in the order of the key code.
    #[must_use]
    #[cfg(test)]
    pub fn keys(self) -> Vec<u16> {
        let mut keys = match self {
            Template::CapsEscCtrl | Template::NavigationLayer => vec![KEY_CAPSLOCK],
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
    /// for the navigation layer a layer of its own, after the others, named `nav` (`nav 2` and so on when the name is
    /// taken). Nothing else changes.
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
            Template::NavigationLayer => {
                let mut n = 1_u32;
                let layer = loop {
                    let name = if n == 1 {
                        NAVIGATION_LAYER.to_owned()
                    } else {
                        format!("{NAVIGATION_LAYER} {n}")
                    };
                    // why: the only refusals are an empty name, which this is not, and a taken one, which the next number
                    // is not
                    if let Ok(id) = preset.add_layer(&name) {
                        break id;
                    }
                    n += 1;
                };
                if let Some(nav) = preset.layers.last_mut() {
                    for (code, arrow) in NAVIGATION {
                        nav.keys.insert(code, Action::Key { code: arrow });
                    }
                }
                set_base(preset, KEY_CAPSLOCK, Action::LayerWhileHeld { layer });
            }
        }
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
