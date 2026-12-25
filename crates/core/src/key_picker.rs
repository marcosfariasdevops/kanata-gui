//! The keys the key edit panel offers as an output (#278): every key kanata has a name for, in categories, and the search
//! over them.
//!
//! [`choices`] names each key of [`keys`] in the user's layout and language, in the order the panel lists it, and
//! [`search`] finds keys by their name, by other words for them or by kanata's name. The panel keeps the category shown and
//! the text searched for ([`crate::key_edit::Panel`]); a frontend draws what [`crate::key_edit::Panel::choices`] gives.

use crate::keyboard::{cap, modifier_cap, named, words};
use crate::keys;
use crate::preset::Modifier;
use crate::text::Message;
use crate::xkb::Labels;

/// The categories, in the panel's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// The keys that type a character, the modifiers and the keypad.
    Typing,
    /// The keys that move in a text and change it.
    Editing,
    /// F1 to F24.
    Function,
    /// Sound and music.
    Media,
    /// The screen's brightness, the power and the keys that open a program.
    System,
}

impl Category {
    pub const ALL: [Self; 5] = [
        Self::Typing,
        Self::Editing,
        Self::Function,
        Self::Media,
        Self::System,
    ];

    /// What the panel calls the category.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::Typing => Message::CategoryTyping,
            Self::Editing => Message::CategoryEditing,
            Self::Function => Message::CategoryFunction,
            Self::Media => Message::CategoryMedia,
            Self::System => Message::CategorySystem,
        }
    }
}

/// A key the panel offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyChoice {
    /// The evdev code.
    pub code: u16,
    /// The key's name in full.
    pub name: Message,
    pub category: Category,
}

/// A key a search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: KeyChoice,
    /// Its category, with the word it was found by where its name does not have it.
    pub note: Message,
}

/// The keys of each category but [`Category::Typing`], in the order the panel lists them.
const EDITING: [u16; 20] = [
    1, 15, 28, 14, 111, 110, 102, 107, 104, 109, 105, 108, 103, 106, 58, 127, 99, 70, 119, 69,
];
const FUNCTION: [u16; 24] = [
    59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88, 183, 184, 185, 186, 187, 188, 189, 190, 191,
    192, 193, 194,
];
const MEDIA: [u16; 8] = [164, 165, 163, 113, 114, 115, 226, 161];
const SYSTEM: [u16; 12] = [224, 225, 229, 230, 142, 143, 116, 140, 155, 172, 158, 159];

/// The key next to the right Shift of a Brazilian or Japanese keyboard. Where the user's layout types nothing with it, its only
/// name is kanata's, which tells the user nothing: it is not listed.
const RO: u16 = 89;

/// The modifier the key with this code is, for its name to say its side.
const fn modifier(code: u16) -> Option<Modifier> {
    Some(match code {
        29 => Modifier::LeftCtrl,
        97 => Modifier::RightCtrl,
        42 => Modifier::LeftShift,
        54 => Modifier::RightShift,
        56 => Modifier::LeftAlt,
        100 => Modifier::RightAlt,
        125 => Modifier::LeftMeta,
        126 => Modifier::RightMeta,
        _ => return None,
    })
}

/// Whether the key is one of the numeric keypad's.
const fn on_keypad(code: u16) -> bool {
    matches!(code, 55 | 71..=83 | 96 | 98 | 121)
}

/// The name in full of the key with evdev `code`: what it types in the user's layout, or its name, with the side of a
/// modifier and the keypad's keys told from the others.
fn name(labels: &Labels, code: u16) -> Message {
    if let Some(modifier) = modifier(code) {
        return Message::Key(modifier_cap(modifier));
    }
    let label = cap(labels, code);
    if on_keypad(code) {
        return Message::KeypadKey { key: words(&label) };
    }
    match (&label, named(code)) {
        (Message::Key(_), Some(cap)) => Message::KeyName(cap),
        _ => label,
    }
}

/// Where a key of [`Category::Typing`] stands: the letters by the alphabet, the digits, the signs, the space bar, the
/// modifiers and the keypad.
fn typing_order(key: &KeyChoice) -> (u8, String, u16) {
    let text = words(&key.name).to_lowercase();
    let mut chars = text.chars();
    let single = chars.next().filter(|_| chars.next().is_none());
    let group = match single {
        _ if on_keypad(key.code) => 5,
        _ if modifier(key.code).is_some() => 4,
        _ if key.code == 57 => 3,
        Some(c) if c.is_alphabetic() => 0,
        Some(c) if c.is_numeric() => 1,
        _ => 2,
    };
    (
        group,
        if group == 0 { text } else { String::new() },
        key.code,
    )
}

/// Every key the panel offers, named in the user's layout and language, by category and in the order it lists them.
#[must_use]
pub fn choices(labels: &Labels) -> Vec<KeyChoice> {
    let of = |category: Category| {
        move |code: u16| KeyChoice {
            code,
            name: name(labels, code),
            category,
        }
    };
    let elsewhere = |code: &u16| {
        EDITING.contains(code)
            || FUNCTION.contains(code)
            || MEDIA.contains(code)
            || SYSTEM.contains(code)
    };
    let mut all: Vec<KeyChoice> = keys::codes()
        .filter(|code| !elsewhere(code))
        .map(of(Category::Typing))
        .filter(|key| key.code != RO || Some(words(&key.name).as_str()) != keys::kanata_name(RO))
        .collect();
    all.sort_by_cached_key(typing_order);
    all.extend(EDITING.into_iter().map(of(Category::Editing)));
    all.extend(FUNCTION.into_iter().map(of(Category::Function)));
    all.extend(MEDIA.into_iter().map(of(Category::Media)));
    all.extend(SYSTEM.into_iter().map(of(Category::System)));
    all
}

/// `text` as the search compares it: in small letters, without the accents of the Latin alphabet, so `audio` finds
/// `áudio`.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' => 'o',
            'ù'..='ü' => 'u',
            c => c,
        })
        .collect()
}

/// How well a key answers a search, the best first, and the word that found it where its name did not.
fn rank(key: &KeyChoice, wanted: &str) -> Option<(u8, Option<String>)> {
    let name = plain(&words(&key.name));
    if name == wanted {
        return Some((0, None));
    }
    if name.starts_with(wanted) {
        return Some((1, None));
    }
    let starts =
        |text: &str, part: &str| text.split_whitespace().any(|word| word.starts_with(part));
    if wanted.split_whitespace().all(|part| starts(&name, part)) {
        return Some((2, None));
    }
    let others = named(key.code)
        .filter(|cap| cap.search_words().is_some())
        .map_or_else(String::new, |cap| words(&Message::KeyWords(cap)));
    // each part is in the name or in the other words, and the first that is not in the name is what found the key
    let mut by = None;
    let found = wanted.split_whitespace().all(|part| {
        if starts(&name, part) {
            return true;
        }
        let other = others
            .split_whitespace()
            .find(|word| plain(word).starts_with(part));
        if by.is_none() {
            by = other.map(str::to_owned);
        }
        other.is_some()
    });
    if found {
        return Some((3, by));
    }
    keys::kanata_name(key.code)
        .filter(|name| *name == wanted)
        .map(|name| (4, Some(name.to_owned())))
}

/// The keys of `all` that `text` finds, the best first: by the start of their name or of a word in it, by another word for
/// them, or by kanata's name. None for a text without a word.
#[must_use]
pub fn search(all: &[KeyChoice], text: &str) -> Vec<Found> {
    let wanted = plain(text.trim());
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, Found)> = all
        .iter()
        .filter_map(|key| {
            let (rank, by) = rank(key, &wanted)?;
            let category = key.category.message();
            let note = match by {
                Some(word) => Message::KeyFoundBy {
                    category: words(&category),
                    word,
                },
                None => category,
            };
            Some((
                rank,
                Found {
                    key: key.clone(),
                    note,
                },
            ))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, found)| found).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;
    use crate::xkb::Names;

    fn all(layout: &str) -> Vec<KeyChoice> {
        choices(&Labels::compute(&Names::new(layout, "")).unwrap())
    }

    fn names(keys: &[KeyChoice], category: Category) -> Vec<String> {
        keys.iter()
            .filter(|key| key.category == category)
            .map(|key| text::show(&key.name).text)
            .collect()
    }

    #[test]
    fn every_key_kanata_names_is_offered_once() {
        let mut codes: Vec<u16> = all("us").iter().map(|key| key.code).collect();
        codes.sort_unstable();
        // the US layout types nothing with this one
        let listed: Vec<u16> = keys::codes().filter(|code| *code != RO).collect();
        assert_eq!(codes, listed);
        assert!(all("br").iter().any(|key| key.code == RO));
    }

    #[test]
    fn no_two_keys_of_a_layout_have_the_same_name() {
        let keys = all("us");
        for key in &keys {
            // the key only ISO keyboards have and the ABNT2 keypad's type what another key does in the US layout
            if matches!(key.code, 86 | 121) {
                continue;
            }
            let same: Vec<u16> = keys
                .iter()
                .filter(|other| other.name == key.name && !matches!(other.code, 86 | 121))
                .map(|other| other.code)
                .collect();
            assert_eq!(same, [key.code], "{:?}", key.name);
        }
    }

    #[test]
    fn the_letters_come_by_the_alphabet_of_the_users_layout() {
        let typing = names(&all("de"), Category::Typing);
        let at = |name: &str| typing.iter().position(|n| n == name).unwrap();
        assert_eq!(at("A"), 0);
        assert!(at("Y") < at("Z") && at("Z") < at("1") && at("1") < at("Space"));
        assert!(at("Space") < at("Right Shift") && at("Right Shift") < at("Keypad 7"));
    }

    #[test]
    fn the_categories_have_the_keys_a_layout_does_not() {
        let keys = all("us");
        assert_eq!(names(&keys, Category::Function).last().unwrap(), "F24");
        assert!(names(&keys, Category::Media).contains(&"Volume up".to_owned()));
        assert!(names(&keys, Category::System).contains(&"Screen brightness up".to_owned()));
        assert!(names(&keys, Category::Editing).contains(&"Page Up".to_owned()));
    }

    #[test]
    fn a_search_finds_a_key_by_its_name_and_by_other_words() {
        let keys = all("us");
        let found = |text: &str| -> Vec<(u16, Message)> {
            search(&keys, text)
                .into_iter()
                .map(|found| (found.key.code, found.note))
                .collect()
        };
        assert_eq!(
            found("Volume"),
            [
                (114, Message::CategoryMedia),
                (115, Message::CategoryMedia),
                (
                    113,
                    Message::KeyFoundBy {
                        category: "Media".to_owned(),
                        word: "volume".to_owned()
                    }
                ),
            ]
        );
        assert_eq!(found("up vol"), [(115, Message::CategoryMedia)]);
        assert_eq!(found(" f13 "), [(183, Message::CategoryFunction)]);
        // the letter itself first, then the names that start with it
        assert_eq!(found("e")[0].0, 18);
        assert_eq!(found("kprt")[0].0, 96, "kanata's own name");
        assert!(found("no such key").is_empty() && found("  ").is_empty());
    }

    #[test]
    fn a_search_reads_over_accents_and_capitals() {
        assert_eq!(plain("Áudio À Ç Ü"), "audio a c u");
    }
}
