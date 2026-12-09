//! Keyboard layouts: where each key sits, in key units, and which evdev code it sends.
//!
//! The files are `crates/core/layouts/*.json`, embedded in the binary. ADR 0005 has the format.
//! A layout's keys come in row-major order (top to bottom, then left to right), the same on every
//! run, so a generator can walk them and get a stable result.

use crate::keys;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The layouts that ship with the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayoutId {
    /// 104 keys.
    Ansi,
    /// 105 keys, with the L-shaped Enter and the key beside the left Shift.
    Iso,
    /// 107 keys: ISO plus the Brazilian `/ ?` key and the numpad comma.
    Abnt2,
    /// ANSI without the numpad: 87 keys.
    AnsiTkl,
    /// ISO without the numpad: 88 keys.
    IsoTkl,
    /// ABNT2 without the numpad: 89 keys.
    Abnt2Tkl,
    /// ANSI 60%: 61 keys. No function row, navigation block or numpad; Esc takes the grave key's place.
    #[serde(rename = "ansi-60")]
    Ansi60,
    /// ISO 60%: 62 keys, laid out like [`LayoutId::Ansi60`].
    #[serde(rename = "iso-60")]
    Iso60,
    /// ABNT2 60%: 63 keys, laid out like [`LayoutId::Ansi60`].
    #[serde(rename = "abnt2-60")]
    Abnt260,
}

impl LayoutId {
    pub const ALL: [LayoutId; 9] = [
        LayoutId::Ansi,
        LayoutId::Iso,
        LayoutId::Abnt2,
        LayoutId::AnsiTkl,
        LayoutId::IsoTkl,
        LayoutId::Abnt2Tkl,
        LayoutId::Ansi60,
        LayoutId::Iso60,
        LayoutId::Abnt260,
    ];

    fn json(self) -> &'static str {
        match self {
            LayoutId::Ansi => include_str!("../layouts/ansi.json"),
            LayoutId::Iso => include_str!("../layouts/iso.json"),
            LayoutId::Abnt2 => include_str!("../layouts/abnt2.json"),
            LayoutId::AnsiTkl => include_str!("../layouts/ansi-tkl.json"),
            LayoutId::IsoTkl => include_str!("../layouts/iso-tkl.json"),
            LayoutId::Abnt2Tkl => include_str!("../layouts/abnt2-tkl.json"),
            LayoutId::Ansi60 => include_str!("../layouts/ansi-60.json"),
            LayoutId::Iso60 => include_str!("../layouts/iso-60.json"),
            LayoutId::Abnt260 => include_str!("../layouts/abnt2-60.json"),
        }
    }
}

/// A rectangle in key units: 1.0 is the width or height of a standard key.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

// why: a layout that is read passes `Layout::validate`, which refuses a position or size that is not finite (and a size that is not positive), so no NaN is in one and equality is reflexive; a preset that carries a layout can be `Eq`
impl Eq for Rect {}

impl Rect {
    /// Whether the two rectangles share area; touching edges do not count.
    #[must_use]
    pub fn overlaps(&self, other: &Rect) -> bool {
        const EPS: f32 = 1e-4;
        self.x + self.w > other.x + EPS
            && other.x + other.w > self.x + EPS
            && self.y + self.h > other.y + EPS
            && other.y + other.h > self.y + EPS
    }
}

/// One key: its main rectangle, an optional second one, and its evdev code.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Linux evdev code (KEY_* of linux/input-event-codes.h).
    pub code: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The second rectangle of an L-shaped key (the ISO Enter), in the same units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Rect>,
}

// why: as for `Rect`
impl Eq for Key {}

impl Key {
    /// The main rectangle.
    #[must_use]
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
        }
    }

    /// Every rectangle the key covers: one, or two for an L shape.
    pub fn rects(&self) -> impl Iterator<Item = Rect> {
        std::iter::once(self.rect()).chain(self.extra)
    }

    /// The name kanata's config calls this key.
    #[must_use]
    pub fn kanata_name(&self) -> Option<&'static str> {
        keys::kanata_name(self.code)
    }
}

/// A keyboard layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub name: String,
    /// In row-major order.
    pub keys: Vec<Key>,
}

// why: as for `Rect`
impl Eq for Layout {}

/// Why a layout was refused.
#[derive(Debug)]
pub enum LayoutError {
    /// The text is not JSON in the layout format.
    Json(serde_json::Error),
    /// A rectangle of this key has a width or height that is not positive.
    BadSize(u16),
    /// Two keys have this evdev code.
    DuplicateCode(u16),
    /// This code has no kanata name in `keys`.
    NoKanataName(u16),
    /// The keys with these codes share area.
    Overlap(u16, u16),
    /// The layout has no keys.
    NoKeys,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::Json(e) => write!(f, "not a layout: {e}"),
            LayoutError::BadSize(c) => {
                write!(f, "key {c} has a width or height that is not positive")
            }
            LayoutError::DuplicateCode(c) => write!(f, "evdev code {c} appears twice"),
            LayoutError::NoKanataName(c) => write!(f, "evdev code {c} has no kanata name"),
            LayoutError::Overlap(a, b) => write!(f, "keys {a} and {b} overlap"),
            LayoutError::NoKeys => write!(f, "the layout has no keys"),
        }
    }
}

impl std::error::Error for LayoutError {}

impl From<serde_json::Error> for LayoutError {
    fn from(e: serde_json::Error) -> Self {
        LayoutError::Json(e)
    }
}

impl Layout {
    /// Reads a layout from its JSON, checks it with [`Layout::validate`] and puts the keys in
    /// row-major order.
    ///
    /// # Errors
    /// When the text is not a layout in the format ADR 0005 describes, or fails `validate`.
    pub fn parse(json: &str) -> Result<Layout, LayoutError> {
        let mut layout: Layout = serde_json::from_str(json)?;
        layout.validate()?;
        layout
            .keys
            .sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        Ok(layout)
    }

    /// Checks that there is a key, every rectangle has finite numbers and a positive width and height, no code appears twice, every
    /// code has a kanata name, and no two keys overlap (every rectangle of an L-shaped key counts).
    ///
    /// # Errors
    /// The first problem found.
    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.keys.is_empty() {
            return Err(LayoutError::NoKeys);
        }
        let mut seen = HashSet::new();
        for k in &self.keys {
            let finite = |r: &Rect| [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite());
            if k.rects().any(|r| !finite(&r) || r.w <= 0.0 || r.h <= 0.0) {
                return Err(LayoutError::BadSize(k.code));
            }
            if !seen.insert(k.code) {
                return Err(LayoutError::DuplicateCode(k.code));
            }
            if k.kanata_name().is_none() {
                return Err(LayoutError::NoKanataName(k.code));
            }
        }
        for (i, a) in self.keys.iter().enumerate() {
            for b in &self.keys[i + 1..] {
                if a.rects().any(|ra| b.rects().any(|rb| ra.overlaps(&rb))) {
                    return Err(LayoutError::Overlap(a.code, b.code));
                }
            }
        }
        Ok(())
    }

    /// One of the layouts that ship with the app.
    ///
    /// # Panics
    /// Never in a build that passes the tests: they parse every embedded file.
    #[must_use]
    // why: the embedded files are constants the tests parse, so the parse cannot fail in a build that passed them
    #[expect(
        clippy::expect_used,
        reason = "the tests parse every embedded layout file"
    )]
    pub fn builtin(id: LayoutId) -> Layout {
        Layout::parse(id.json()).expect("an embedded layout file is valid; the tests parse each")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> impl Iterator<Item = (LayoutId, Layout)> {
        LayoutId::ALL
            .into_iter()
            .map(|id| (id, Layout::builtin(id)))
    }

    #[test]
    fn full_size_key_counts() {
        let counts: Vec<usize> = all().map(|(_, l)| l.keys.len()).collect();
        assert_eq!(counts, [104, 105, 107, 87, 88, 89, 61, 62, 63]);
    }

    #[test]
    fn tkl_is_the_full_size_without_the_numpad() {
        use LayoutId::{Abnt2, Abnt2Tkl, Ansi, AnsiTkl, Iso, IsoTkl};
        for (full, tkl) in [(Ansi, AnsiTkl), (Iso, IsoTkl), (Abnt2, Abnt2Tkl)] {
            let want: Vec<_> = Layout::builtin(full)
                .keys
                .into_iter()
                .filter(|k| k.x < 18.5)
                .collect();
            assert_eq!(Layout::builtin(tkl).keys, want, "{tkl:?}");
        }
    }

    #[test]
    fn sixty_percent_has_five_rows_and_esc_first() {
        for id in [LayoutId::Ansi60, LayoutId::Iso60, LayoutId::Abnt260] {
            let l = Layout::builtin(id);
            let first = &l.keys[0];
            assert_eq!((first.code, first.x, first.y), (1, 0.0, 0.0), "{id:?}");
            assert!(
                l.keys.iter().all(|k| k.y < 5.0 && k.x + k.w <= 15.0),
                "{id:?}"
            );
            // no grave (41), function row, navigation block or numpad
            let codes: Vec<u16> = l.keys.iter().map(|k| k.code).collect();
            for gone in [41, 59, 87, 99, 110, 111, 103, 105, 69, 82] {
                assert!(!codes.contains(&gone), "{id:?} has {gone}");
            }
            let y_max = l.keys.iter().map(|k| k.y).fold(0.0, f32::max);
            assert_eq!(y_max, 4.0, "{id:?}");
        }
    }

    #[test]
    fn builtins_pass_validate() {
        for (id, l) in all() {
            assert!(l.validate().is_ok(), "{id:?}");
        }
    }

    #[test]
    fn validate_refuses_what_it_checks() {
        let parse = |keys: &str| Layout::parse(&format!(r#"{{"name":"x","keys":[{keys}]}}"#));
        let key =
            |code: u16, x: f32, w: f32| format!(r#"{{"code":{code},"x":{x},"y":0,"w":{w},"h":1}}"#);
        assert!(parse(&key(30, 0.0, 1.0)).is_ok());
        assert!(matches!(
            parse(&key(30, 0.0, 0.0)),
            Err(LayoutError::BadSize(30))
        ));
        let dup = format!("{},{}", key(30, 0.0, 1.0), key(30, 2.0, 1.0));
        assert!(matches!(parse(&dup), Err(LayoutError::DuplicateCode(30))));
        assert!(matches!(
            parse(&key(0, 0.0, 1.0)),
            Err(LayoutError::NoKanataName(0))
        ));
        let over = format!("{},{}", key(30, 0.0, 1.0), key(31, 0.5, 1.0));
        assert!(matches!(parse(&over), Err(LayoutError::Overlap(30, 31))));
        let touch = format!("{},{}", key(30, 0.0, 1.0), key(31, 1.0, 1.0));
        assert!(parse(&touch).is_ok());
    }

    #[test]
    fn l_shaped_key_overlap_counts_the_extra_rectangle() {
        let json = r#"{"name":"x","keys":[
            {"code":28,"x":1,"y":0,"w":1,"h":2,"extra":{"x":0,"y":0,"w":2,"h":1}},
            {"code":30,"x":0,"y":0.5,"w":0.5,"h":0.25}]}"#;
        assert!(matches!(
            Layout::parse(json),
            Err(LayoutError::Overlap(28, 30))
        ));
    }

    /// Where the keys a reader would check by eye sit: (layout, code, x, w, h).
    #[test]
    fn geometry_expectations() {
        use LayoutId::{Abnt2, Ansi, Iso};
        #[rustfmt::skip]
        let expected = [
            (Ansi, 15, 0.0, 1.5, 1.0),    // Tab
            (Iso, 15, 0.0, 1.5, 1.0),
            (Abnt2, 15, 0.0, 1.5, 1.0),
            (Ansi, 58, 0.0, 1.75, 1.0),   // Caps Lock
            (Iso, 58, 0.0, 1.75, 1.0),
            (Abnt2, 58, 0.0, 1.75, 1.0),
            (Ansi, 42, 0.0, 2.25, 1.0),   // left Shift
            (Iso, 42, 0.0, 1.25, 1.0),
            (Abnt2, 42, 0.0, 1.25, 1.0),
            (Ansi, 54, 12.25, 2.75, 1.0), // right Shift
            (Iso, 54, 12.25, 2.75, 1.0),
            (Abnt2, 54, 13.25, 1.75, 1.0),
            (Ansi, 28, 12.75, 2.25, 1.0), // Enter: a bar on ANSI, the tall part of the L on ISO
            (Iso, 28, 13.75, 1.25, 2.0),
            (Abnt2, 28, 13.75, 1.25, 2.0),
            (Ansi, 14, 13.0, 2.0, 1.0),   // Backspace
            (Iso, 14, 13.0, 2.0, 1.0),
            (Abnt2, 14, 13.0, 2.0, 1.0),
            (Ansi, 57, 3.75, 6.25, 1.0),  // Space
            (Iso, 57, 3.75, 6.25, 1.0),
            (Abnt2, 57, 3.75, 6.25, 1.0),
            (Ansi, 82, 18.5, 2.0, 1.0),   // numpad 0
            (Iso, 82, 18.5, 2.0, 1.0),
            (Abnt2, 82, 18.5, 2.0, 1.0),
            (Ansi, 78, 21.5, 1.0, 2.0),   // numpad +: 2 tall, except on ABNT2
            (Iso, 78, 21.5, 1.0, 2.0),
            (Abnt2, 78, 21.5, 1.0, 1.0),
            (Abnt2, 121, 21.5, 1.0, 1.0), // ABNT2 numpad comma, under +
        ];
        for (id, code, x, w, h) in expected {
            let l = Layout::builtin(id);
            let k = l
                .keys
                .iter()
                .find(|k| k.code == code)
                .unwrap_or_else(|| panic!("{id:?}: no key {code}"));
            assert_eq!((k.x, k.w, k.h), (x, w, h), "{id:?} key {code}");
        }
        let comma = Layout::builtin(Abnt2)
            .keys
            .into_iter()
            .find(|k| k.code == 121)
            .unwrap();
        assert_eq!(comma.y, 3.5);
        let iso_enter = Layout::builtin(Iso)
            .keys
            .into_iter()
            .find(|k| k.code == 28)
            .unwrap();
        let top = iso_enter.extra.unwrap();
        assert_eq!((top.x, top.y, top.w, top.h), (13.5, 2.5, 1.5, 1.0));
    }

    #[test]
    fn keys_are_in_row_major_order() {
        for (id, l) in all() {
            let sorted = l
                .keys
                .windows(2)
                .all(|w| (w[0].y, w[0].x) <= (w[1].y, w[1].x));
            assert!(sorted, "{id:?}");
        }
    }

    #[test]
    fn iso_enter_is_an_l_and_ansi_enter_is_a_bar() {
        let enter = |id| {
            Layout::builtin(id)
                .keys
                .into_iter()
                .find(|k| k.code == 28)
                .unwrap()
        };
        assert!(enter(LayoutId::Ansi).extra.is_none());
        assert_eq!(enter(LayoutId::Iso).rects().count(), 2);
    }

    #[test]
    fn iso_and_abnt2_have_the_extra_keys() {
        let has = |id, code| Layout::builtin(id).keys.iter().any(|k| k.code == code);
        assert!(!has(LayoutId::Ansi, 86));
        assert!(has(LayoutId::Iso, 86)); // KEY_102ND
        assert!(!has(LayoutId::Iso, 89));
        assert!(has(LayoutId::Abnt2, 86));
        assert!(has(LayoutId::Abnt2, 89)); // KEY_RO
        assert!(has(LayoutId::Abnt2, 121)); // KEY_KPCOMMA
    }

    #[test]
    fn parse_rejects_what_is_not_a_layout() {
        assert!(Layout::parse("{}").is_err());
        assert!(Layout::parse(r#"{"name":"x","keys":[{"code":1,"x":0,"y":0,"w":1}]}"#).is_err());
    }
}
