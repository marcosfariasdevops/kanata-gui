//! Key labels from XKB: what the user's layout types on each key (ADR 0005, ADR 0013, #56).
//!
//! A layout is named the XKB way (layout, variant, model, options). [`Labels::compute`] compiles it with libxkbcommon
//! and reads, for each evdev code, the character the key types, so the keyboard view can draw `Z` where a German layout
//! has it on the key a US layout calls `Y`. Where the layout is read from is the session's seam (`kanata-gui-session`);
//! this module only turns names into labels and needs no bus.

use std::collections::HashMap;
use std::fmt;

use xkbcommon::xkb;

/// The offset between a Linux evdev code and its XKB keycode.
const EVDEV_OFFSET: u32 = 8;
/// The highest evdev code looked at: `KEY_MAX` is 0x2ff, and nothing past the keyboard's keys has a label.
const LAST_CODE: u16 = 255;

/// An XKB layout by its names. A name may be empty (the default); each is one layout, not a comma-separated list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// `us`, `de`, `br`.
    pub layout: String,
    /// `abnt2`, `nodeadkeys`; empty for the layout's default.
    pub variant: String,
    /// `pc105`; empty for the default model.
    pub model: String,
    /// `caps:escape`; comma-separated; empty for none.
    pub options: String,
}

impl Names {
    /// The layout used when no source answers, and reported as such: US, the default model.
    #[must_use]
    pub fn fallback() -> Self {
        Self::new("us", "")
    }

    #[must_use]
    pub fn new(layout: &str, variant: &str) -> Self {
        Self {
            layout: layout.to_owned(),
            variant: variant.to_owned(),
            model: String::new(),
            options: String::new(),
        }
    }
}

impl fmt::Display for Names {
    /// `layout` or `layout(variant)`, as XKB writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.variant.is_empty() {
            f.write_str(&self.layout)
        } else {
            write!(f, "{}({})", self.layout, self.variant)
        }
    }
}

/// libxkbcommon could not compile the layout: a name xkeyboard-config does not have, or no data installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub Names);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot compile the XKB layout {}", self.0)
    }
}

impl std::error::Error for Error {}

/// The text each key of a layout types, by evdev code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels(HashMap<u16, String>);

impl Labels {
    /// Compiles `names` and reads the keys.
    ///
    /// # Errors
    /// When libxkbcommon cannot compile the layout.
    pub fn compute(names: &Names) -> Result<Self, Error> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &context,
            "",
            &names.model,
            &names.layout,
            &names.variant,
            Some(names.options.clone()),
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| Error(names.clone()))?;
        let mut labels = HashMap::new();
        for code in 1..=LAST_CODE {
            let keycode = xkb::Keycode::new(u32::from(code) + EVDEV_OFFSET);
            if let Some(label) = label(&keymap, keycode) {
                labels.insert(code, label);
            }
        }
        Ok(Self(labels))
    }

    /// What the key with this evdev code types, upper-cased for a letter; `None` for a key that types no text (Shift, F1,
    /// Enter) or that the model lacks (`KEY_102ND` on pc104).
    #[must_use]
    pub fn label(&self, code: u16) -> Option<&str> {
        self.0.get(&code).map(String::as_str)
    }
}

/// The text of the first of the key's two lowest levels that has one: the numpad's digits sit on level two, behind
/// Num Lock, and its level one is Home and End.
fn label(keymap: &xkb::Keymap, keycode: xkb::Keycode) -> Option<String> {
    (0..2).find_map(|level| {
        let symbol = *keymap.key_get_syms_by_level(keycode, 0, level).first()?;
        let text = xkb::keysym_to_utf8(symbol);
        let text = match text.trim_end_matches('\0') {
            "" => dead(&xkb::keysym_get_name(symbol))?,
            text => text,
        };
        let mut chars = text.chars();
        let first = chars.next()?;
        if first.is_control() || first.is_whitespace() {
            return None;
        }
        let upper: String = text.to_uppercase();
        // why: a letter shows as its capital (ß would become SS, which is not one key's label), a sign as it is
        Some(
            if first.is_alphabetic() && upper.chars().count() == text.chars().count() {
                upper
            } else {
                text.to_owned()
            },
        )
    })
}

/// The mark a dead key puts on the next letter, as a key's cap prints it: a dead key types no text of its own.
fn dead(name: &str) -> Option<&'static str> {
    Some(match name.strip_prefix("dead_")? {
        "grave" => "`",
        "acute" => "\u{b4}",
        "circumflex" => "^",
        "tilde" => "~",
        "diaeresis" => "\u{a8}",
        "cedilla" => "\u{b8}",
        "abovering" => "\u{b0}",
        "macron" => "\u{af}",
        "caron" => "\u{2c7}",
        "breve" => "\u{2d8}",
        "doubleacute" => "\u{2dd}",
        "ogonek" => "\u{2db}",
        "abovedot" => "\u{2d9}",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_Q: u16 = 16;
    const KEY_Y: u16 = 21;
    const KEY_Z: u16 = 44;
    const KEY_1: u16 = 2;
    const KEY_SEMICOLON: u16 = 39;
    const KEY_102ND: u16 = 86;
    const KEY_RO: u16 = 89;
    const KEY_KP7: u16 = 71;
    const KEY_KPDOT: u16 = 83;
    const KEY_KPCOMMA: u16 = 121;
    const KEY_LEFTSHIFT: u16 = 42;
    const KEY_ENTER: u16 = 28;
    const KEY_F1: u16 = 59;
    const KEY_SPACE: u16 = 57;

    fn labels(layout: &str, variant: &str) -> Labels {
        Labels::compute(&Names::new(layout, variant)).unwrap()
    }

    #[test]
    fn us_labels_its_letters_in_capitals() {
        let us = labels("us", "");
        assert_eq!(us.label(KEY_Q), Some("Q"));
        assert_eq!(us.label(KEY_Y), Some("Y"));
        assert_eq!(us.label(KEY_Z), Some("Z"));
        assert_eq!(us.label(KEY_1), Some("1"));
        assert_eq!(us.label(KEY_SEMICOLON), Some(";"));
        // the default model, pc105, has the ISO key
        assert_eq!(us.label(KEY_102ND), Some("<"));
    }

    #[test]
    fn keys_that_type_no_text_have_no_label() {
        let us = labels("us", "");
        for code in [KEY_LEFTSHIFT, KEY_ENTER, KEY_F1, KEY_SPACE] {
            assert_eq!(us.label(code), None, "code {code}");
        }
    }

    #[test]
    fn de_swaps_y_and_z_and_labels_the_iso_key() {
        let de = labels("de", "");
        assert_eq!(de.label(KEY_Y), Some("Z"));
        assert_eq!(de.label(KEY_Z), Some("Y"));
        assert_eq!(de.label(KEY_102ND), Some("<"));
        assert_eq!(de.label(KEY_SEMICOLON), Some("\u{d6}"));
    }

    #[test]
    fn fr_is_azerty() {
        let fr = labels("fr", "");
        assert_eq!(fr.label(KEY_Q), Some("A"));
        assert_eq!(fr.label(KEY_1), Some("&"));
        assert_eq!(fr.label(KEY_102ND), Some("<"));
    }

    #[test]
    fn br_abnt2_labels_the_ro_key_and_the_numpad_comma() {
        let br = labels("br", "abnt2");
        assert_eq!(br.label(KEY_RO), Some("/"));
        assert_eq!(br.label(KEY_KPCOMMA), Some("."));
        assert_eq!(br.label(KEY_SEMICOLON), Some("\u{c7}"));
        assert_eq!(br.label(KEY_102ND), Some("\\"));
        // dead keys: the acute and the tilde
        assert_eq!(br.label(26), Some("\u{b4}"));
        assert_eq!(br.label(40), Some("~"));
    }

    #[test]
    fn the_numpad_shows_its_digits_not_navigation() {
        let us = labels("us", "");
        assert_eq!(us.label(KEY_KP7), Some("7"));
        assert_eq!(us.label(KEY_KPDOT), Some("."));
    }

    #[test]
    fn options_change_the_labels() {
        let names = Names {
            options: "lv3:ralt_alt".to_owned(),
            ..Names::new("de", "")
        };
        assert!(Labels::compute(&names).is_ok());
    }

    #[test]
    fn an_unknown_layout_is_an_error_that_names_it() {
        let error = Labels::compute(&Names::new("nonexistent-layout", "")).unwrap_err();
        assert_eq!(error.0.layout, "nonexistent-layout");
        assert_eq!(
            error.to_string(),
            "cannot compile the XKB layout nonexistent-layout"
        );
    }

    #[test]
    fn names_display_like_xkb() {
        assert_eq!(Names::new("br", "abnt2").to_string(), "br(abnt2)");
        assert_eq!(Names::fallback().to_string(), "us");
    }
}
