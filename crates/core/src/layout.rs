//! Keyboard layouts: where each key sits, in key units, and which evdev code it sends.
//!
//! The files are `crates/core/layouts/*.json`, embedded in the binary. ADR 0005 has the format.
//! A layout's keys come in row-major order (top to bottom, then left to right), the same on every
//! run, so a generator can walk them and get a stable result.

use crate::keys;
use serde::Deserialize;

/// The layouts that ship with the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutId {
    /// 104 keys.
    Ansi,
    /// 105 keys, with the L-shaped Enter and the key beside the left Shift.
    Iso,
    /// 107 keys: ISO plus the Brazilian `/ ?` key and the numpad comma.
    Abnt2,
}

impl LayoutId {
    pub const ALL: [LayoutId; 3] = [LayoutId::Ansi, LayoutId::Iso, LayoutId::Abnt2];

    fn json(self) -> &'static str {
        match self {
            LayoutId::Ansi => include_str!("../layouts/ansi.json"),
            LayoutId::Iso => include_str!("../layouts/iso.json"),
            LayoutId::Abnt2 => include_str!("../layouts/abnt2.json"),
        }
    }
}

/// A rectangle in key units: 1.0 is the width or height of a standard key.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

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
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Linux evdev code (KEY_* of linux/input-event-codes.h).
    pub code: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The second rectangle of an L-shaped key (the ISO Enter), in the same units.
    #[serde(default)]
    pub extra: Option<Rect>,
}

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
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub name: String,
    /// In row-major order.
    pub keys: Vec<Key>,
}

impl Layout {
    /// Reads a layout from its JSON and puts the keys in row-major order.
    ///
    /// # Errors
    /// When the text is not a layout in the format ADR 0005 describes.
    pub fn parse(json: &str) -> Result<Layout, serde_json::Error> {
        let mut layout: Layout = serde_json::from_str(json)?;
        layout
            .keys
            .sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        Ok(layout)
    }

    /// One of the layouts that ship with the app.
    ///
    /// # Panics
    /// Never in a build that passes the tests: they parse every embedded file.
    #[must_use]
    pub fn builtin(id: LayoutId) -> Layout {
        Layout::parse(id.json()).expect("an embedded layout file is valid; the tests parse each")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn all() -> impl Iterator<Item = (LayoutId, Layout)> {
        LayoutId::ALL
            .into_iter()
            .map(|id| (id, Layout::builtin(id)))
    }

    #[test]
    fn full_size_key_counts() {
        let counts: Vec<usize> = all().map(|(_, l)| l.keys.len()).collect();
        assert_eq!(counts, [104, 105, 107]);
    }

    #[test]
    fn no_two_keys_overlap() {
        for (id, l) in all() {
            for (i, a) in l.keys.iter().enumerate() {
                for b in &l.keys[i + 1..] {
                    for (ra, rb) in a.rects().flat_map(|ra| b.rects().map(move |rb| (ra, rb))) {
                        assert!(
                            !ra.overlaps(&rb),
                            "{id:?}: {} and {} overlap",
                            a.code,
                            b.code
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_key_has_a_kanata_name_and_no_code_repeats() {
        for (id, l) in all() {
            let mut seen = HashSet::new();
            for k in &l.keys {
                assert!(
                    k.kanata_name().is_some(),
                    "{id:?}: code {} has no kanata name",
                    k.code
                );
                assert!(seen.insert(k.code), "{id:?}: code {} appears twice", k.code);
            }
        }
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
