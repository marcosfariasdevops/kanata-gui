//! A custom keyboard geometry (#46): a keyboard-layout-editor (KLE) file or a QMK `info.json` becomes a [`Draft`], the
//! user gives each key its evdev code, and [`Draft::build`] checks the result with [`Layout::parse`] and the checks
//! below. [`Library`] keeps the layouts in the app's own layout JSON under the user's config directory (ADR 0033).
//!
//! Both sources carry positions and legends, not key codes, so the codes come from the user (by pressing the key or by
//! picking it) with [`Draft::suggest`] as a starting point read from the legends.

mod kle;
mod library;
mod qmk;

pub use library::{Library, Stored};

use crate::keys;
use crate::layout::{Key, Layout, Rect};
use crate::text::Message;
use std::collections::BTreeMap;

/// One key of an imported file, before it has a code.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftKey {
    /// The main rectangle, in key units.
    pub rect: Rect,
    /// The second rectangle of an L-shaped or stepped key.
    pub extra: Option<Rect>,
    /// What the file prints on the key: the first non-empty label. May be empty.
    pub legend: String,
}

/// The keys of an imported file, in the file's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub keys: Vec<DraftKey>,
}

/// Why an import or an assignment was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The text is neither a KLE file nor a QMK `info.json`.
    Unreadable(String),
    /// The file has no keys.
    NoKeys,
    /// A QMK file with several layouts and none chosen.
    ChooseLayout(Vec<String>),
    /// A QMK file without the layout asked for.
    NoSuchLayout {
        name: String,
        available: Vec<String>,
    },
    /// The layout has no name.
    NameEmpty,
    /// Another saved layout has this name, or one that makes the same file name.
    NameTaken(String),
    /// These keys (described, in file order) have no code.
    Unassigned(Vec<String>),
    /// These codes (by kanata name) are on more than one key, with the keys.
    Doubled(Vec<(String, Vec<String>)>),
    /// This key has a code kanata has no name for.
    NoKanataName { key: String, code: u16 },
    /// This key has a width or height that is not positive.
    BadSize(String),
    /// These two keys share area.
    Overlap(String, String),
    /// [`Layout::parse`] refused the result for another reason.
    Invalid(String),
}

impl Refusal {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Unreadable(reason) => Message::GeometryUnreadable {
                reason: reason.clone(),
            },
            Self::NoKeys => Message::GeometryNoKeys,
            Self::ChooseLayout(available) => Message::GeometryChooseLayout {
                available: available.join(", "),
            },
            Self::NoSuchLayout { name, available } => Message::GeometryNoSuchLayout {
                name: name.clone(),
                available: available.join(", "),
            },
            Self::NameEmpty => Message::GeometryNameEmpty,
            Self::NameTaken(name) => Message::GeometryNameTaken { name: name.clone() },
            Self::Unassigned(keys) => Message::GeometryUnassigned {
                keys: keys.join(", "),
            },
            Self::Doubled(groups) => Message::GeometryDoubled {
                keys: groups
                    .iter()
                    .map(|(code, keys)| format!("{code}: {}", keys.join(", ")))
                    .collect::<Vec<_>>()
                    .join("; "),
            },
            Self::NoKanataName { key, code } => Message::GeometryNoName {
                key: key.clone(),
                code: u32::from(*code),
            },
            Self::BadSize(key) => Message::GeometryBadSize { key: key.clone() },
            Self::Overlap(a, b) => Message::GeometryOverlap {
                a: a.clone(),
                b: b.clone(),
            },
            Self::Invalid(reason) => Message::GeometryInvalid {
                reason: reason.clone(),
            },
        }
    }
}

// why: for a log; what the user reads is `Refusal::message`
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::text::english(&self.message()))
    }
}

impl std::error::Error for Refusal {}

/// Reads a KLE or QMK file, whichever it is: a JSON array is KLE, a JSON object with `layouts` is QMK. `layout` picks
/// one of a QMK file's layouts and is ignored for KLE.
///
/// # Errors
/// [`Refusal::Unreadable`] when the text is neither, [`Refusal::NoKeys`] when it holds no key, and the QMK choices.
pub fn import(json: &str, layout: Option<&str>) -> Result<Draft, Refusal> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Refusal::Unreadable(e.to_string()))?;
    let draft = match &value {
        serde_json::Value::Array(_) => kle::parse(&value)?,
        serde_json::Value::Object(map) if map.contains_key("layouts") => {
            qmk::parse(&value, layout)?
        }
        _ => {
            return Err(Refusal::Unreadable(
                "expected a KLE array or a QMK info.json with \"layouts\"".to_owned(),
            ));
        }
    };
    if draft.keys.is_empty() {
        return Err(Refusal::NoKeys);
    }
    Ok(draft)
}

/// The names of the layouts a QMK `info.json` holds, sorted.
///
/// # Errors
/// [`Refusal::Unreadable`] when the text is not a QMK file.
pub fn qmk_layouts(json: &str) -> Result<Vec<String>, Refusal> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Refusal::Unreadable(e.to_string()))?;
    qmk::layout_names(&value)
}

/// Rounds to thousandths of a unit, so a rotated key's edges land where its neighbour's do.
fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// A rectangle from edges, rounded as edges and not as sizes, so keys that touch still touch.
// why: the coordinates are small key units, well inside f32's exact range
#[expect(clippy::cast_possible_truncation, reason = "key units are small")]
fn rect_from(left: f64, top: f64, w: f64, h: f64) -> Rect {
    let (l, t) = (round(left), round(top));
    Rect {
        x: l as f32,
        y: t as f32,
        w: (round(left + w) - l) as f32,
        h: (round(top + h) - t) as f32,
    }
}

impl DraftKey {
    /// Where the key is and how it is called in a refusal: its place in the file and its legend.
    fn rects(&self) -> impl Iterator<Item = Rect> {
        std::iter::once(self.rect).chain(self.extra)
    }

    /// The key's place in the file and its legend, as the refusals name it: `#7 "Q"`.
    #[must_use]
    pub fn describe(&self, index: usize) -> String {
        if self.legend.is_empty() {
            format!("#{}", index + 1)
        } else {
            format!("#{} \"{}\"", index + 1, self.legend)
        }
    }
}

impl Draft {
    /// A code for each key the legend names (`Q`, `Esc`, `Enter`, `;`), `None` for the rest and for a code a key
    /// before it already took. The assignment step starts from this and the user fixes the rest.
    #[must_use]
    pub fn suggest(&self) -> Vec<Option<u16>> {
        let mut taken = Vec::new();
        self.keys
            .iter()
            .map(|k| {
                let code = guess_code(&k.legend).filter(|c| !taken.contains(c));
                taken.extend(code);
                code
            })
            .collect()
    }

    /// Makes the layout from `codes`, one per key in file order (a missing entry is unassigned), named `name`.
    ///
    /// The positions move so the top left key sits at the origin. The result is checked as every layout is
    /// ([`Layout::parse`]: positive sizes, no repeated code, a kanata name for each, no overlap), after the checks here
    /// that name the keys.
    ///
    /// # Errors
    /// The first of: no name (one with no letter or digit counts as none, since the file is named for it), keys without a code (all named), a code on several keys (all named), a code with no kanata
    /// name, a size that is not positive, two keys that overlap, and anything else [`Layout::parse`] refuses.
    pub fn build(&self, name: &str, codes: &[Option<u16>]) -> Result<Layout, Refusal> {
        let name = name.trim();
        if library::slug(name).is_none() {
            return Err(Refusal::NameEmpty);
        }
        let codes = self.checked_codes(codes)?;
        self.check_shapes(&codes)?;
        let (origin_x, origin_y) = self.origin();
        let shift = |r: Rect| {
            rect_from(
                f64::from(r.x) - f64::from(origin_x),
                f64::from(r.y) - f64::from(origin_y),
                f64::from(r.w),
                f64::from(r.h),
            )
        };
        let placed = self
            .keys
            .iter()
            .zip(&codes)
            .map(|(k, &code)| {
                let r = shift(k.rect);
                Key {
                    code,
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    extra: k.extra.map(shift),
                }
            })
            .collect();
        let layout = Layout {
            name: name.to_owned(),
            keys: placed,
        };
        // why: the same parse as the built-in layouts, so an imported one passes exactly their checks
        let json = serde_json::to_string(&layout).map_err(|e| Refusal::Invalid(e.to_string()))?;
        Layout::parse(&json).map_err(|e| Refusal::Invalid(e.to_string()))
    }

    /// The codes with every key assigned and none twice, or the refusal naming the keys.
    fn checked_codes(&self, codes: &[Option<u16>]) -> Result<Vec<u16>, Refusal> {
        let code_of = |i: usize| codes.get(i).copied().flatten();
        let missing: Vec<String> = (0..self.keys.len())
            .filter(|&i| code_of(i).is_none())
            .map(|i| self.describe(i))
            .collect();
        if !missing.is_empty() {
            return Err(Refusal::Unassigned(missing));
        }
        let mut by_code: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
        for i in 0..self.keys.len() {
            if let Some(code) = code_of(i) {
                by_code.entry(code).or_default().push(i);
            }
        }
        let doubled: Vec<(String, Vec<String>)> = by_code
            .iter()
            .filter(|(_, at)| at.len() > 1)
            .map(|(code, at)| {
                let label =
                    keys::kanata_name(*code).map_or_else(|| code.to_string(), str::to_owned);
                (label, at.iter().map(|&i| self.describe(i)).collect())
            })
            .collect();
        if !doubled.is_empty() {
            return Err(Refusal::Doubled(doubled));
        }
        Ok((0..self.keys.len()).filter_map(code_of).collect())
    }

    /// Each key has a kanata name and a positive size, and no two keys overlap.
    fn check_shapes(&self, codes: &[u16]) -> Result<(), Refusal> {
        for (i, (key, &code)) in self.keys.iter().zip(codes).enumerate() {
            if keys::kanata_name(code).is_none() {
                return Err(Refusal::NoKanataName {
                    key: self.describe(i),
                    code,
                });
            }
            if key.rects().any(|r| r.w <= 0.0 || r.h <= 0.0) {
                return Err(Refusal::BadSize(self.describe(i)));
            }
        }
        for (i, a) in self.keys.iter().enumerate() {
            for (j, b) in self.keys.iter().enumerate().skip(i + 1) {
                if a.rects().any(|ra| b.rects().any(|rb| ra.overlaps(&rb))) {
                    return Err(Refusal::Overlap(self.describe(i), self.describe(j)));
                }
            }
        }
        Ok(())
    }

    /// The top left corner of everything the keys cover.
    fn origin(&self) -> (f32, f32) {
        let rects = self.keys.iter().flat_map(DraftKey::rects);
        rects.fold((f32::MAX, f32::MAX), |(x, y), r| (x.min(r.x), y.min(r.y)))
    }

    fn describe(&self, index: usize) -> String {
        self.keys
            .get(index)
            .map_or_else(String::new, |k| k.describe(index))
    }
}

/// The evdev code a legend most likely means, or `None`.
fn guess_code(legend: &str) -> Option<u16> {
    // why: names a person writes on a keycap that are not kanata's; the sided keys (Shift, Ctrl, Alt, Gui) are left out on purpose, since the legend does not say which side
    const NAMES: &[(&str, u16)] = &[
        ("escape", 1),
        ("-", 12),
        ("=", 13),
        ("backspace", 14),
        ("bksp", 14),
        ("bs", 14),
        ("[", 26),
        ("]", 27),
        ("enter", 28),
        ("return", 28),
        (";", 39),
        ("'", 40),
        ("`", 41),
        ("\\", 43),
        (",", 51),
        ("space", 57),
        ("caps lock", 58),
        ("capslock", 58),
        ("print screen", 99),
        ("delete", 111),
        ("insert", 110),
        ("page up", 104),
        ("page down", 109),
        ("left", 105),
        ("right", 106),
    ];
    let text = legend.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    if let Some(&(_, code)) = NAMES.iter().find(|(n, _)| *n == text) {
        return Some(code);
    }
    keys::codes().find(|&c| keys::kanata_name(c) == Some(text.as_str()))
}

#[cfg(test)]
mod tests;
