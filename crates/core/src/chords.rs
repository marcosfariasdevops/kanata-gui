//! Adding, changing and removing the chords of an app preset (#43), and picking a chord's keys on the keyboard.
//!
//! A chord is the preset's, not a layer's ([`Chord`]): its keys are keys of the preset's layout that kanata has a name
//! for, two chords never share their keys, and it is off on the layers it names. Every change goes through
//! [`Preset::change_chord`], which refuses a chord the generator would refuse, so the list never holds one kanata does
//! not take.

use crate::keyboard::KeyboardView;
use crate::keys;
use crate::preset::{
    Action, CHORD_MAX_KEYS, CHORD_MIN_KEYS, CHORDS_MIN_IDLE, Chord, ChordRelease, LayerId, Preset,
};
use crate::text::{self, Message};
use std::collections::BTreeSet;

/// A change to the preset's chords.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChordChange {
    /// A new chord of `keys` that does `action`, at the end of the list, with the default timeout and release.
    Add { keys: BTreeSet<u16>, action: Action },
    /// What the chord at `at` does.
    Action { at: usize, action: Action },
    /// The chord's timeout, in milliseconds.
    Timeout { at: usize, ms: u16 },
    /// When the chord's action is released.
    Release { at: usize, release: ChordRelease },
    /// The chord is on, or off, on the layer `layer`.
    Layer { at: usize, layer: LayerId, on: bool },
    /// The chord at `at` is taken out of the list.
    Remove { at: usize },
    /// The preset's `chords-v2-min-idle`, in milliseconds.
    MinIdle(u16),
}

/// Why a change to the chords was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordError {
    /// No chord is at this place of the list.
    Unknown,
    /// Too few or too many keys, or a key the layout does not have or kanata has no name for.
    Keys,
    /// Another chord has the same keys.
    Taken,
    /// Passthrough, which kanata refuses in a chord, or an action that points at a layer the preset does not have.
    Action,
    /// A timeout of 0.
    Timeout,
    /// A layer the preset does not have.
    Layer,
    /// An idle time below [`CHORDS_MIN_IDLE`].
    Idle,
}

impl ChordError {
    /// What the user is told.
    #[must_use]
    pub fn message(self) -> Message {
        match self {
            Self::Keys => Message::ChordKeyCount {
                min: u32::try_from(CHORD_MIN_KEYS).unwrap_or(u32::MAX),
                max: u32::try_from(CHORD_MAX_KEYS).unwrap_or(u32::MAX),
            },
            Self::Taken => Message::ChordKeysTaken,
            Self::Unknown | Self::Action | Self::Timeout | Self::Layer | Self::Idle => {
                Message::ChordNotChanged
            }
        }
    }
}

impl Preset {
    /// Makes the change `change` to the chords; whether it changed anything.
    ///
    /// # Errors
    /// A change that leaves a chord kanata would not take, or one to a chord the list does not have.
    pub fn change_chord(&mut self, change: ChordChange) -> Result<bool, ChordError> {
        let (at, chord) = match change {
            ChordChange::MinIdle(ms) => {
                if ms < CHORDS_MIN_IDLE {
                    return Err(ChordError::Idle);
                }
                let changed = self.chords_min_idle != ms;
                self.chords_min_idle = ms;
                return Ok(changed);
            }
            ChordChange::Remove { at } => {
                if at >= self.chords.len() {
                    return Err(ChordError::Unknown);
                }
                self.chords.remove(at);
                return Ok(true);
            }
            ChordChange::Add { keys, action } => (None, Chord::new(keys, action)),
            ChordChange::Action { at, action } => {
                (Some(at), self.edited(at, |c| c.action = action)?)
            }
            ChordChange::Timeout { at, ms } => (Some(at), self.edited(at, |c| c.timeout = ms)?),
            ChordChange::Release { at, release } => {
                (Some(at), self.edited(at, |c| c.release = release)?)
            }
            ChordChange::Layer { at, layer, on } => (
                Some(at),
                self.edited(at, |c| {
                    if on {
                        c.disabled_layers.remove(&layer);
                    } else {
                        c.disabled_layers.insert(layer);
                    }
                })?,
            ),
        };
        self.check_chord(&chord, at)?;
        Ok(match at {
            Some(at) => {
                let changed = self.chords[at] != chord;
                self.chords[at] = chord;
                changed
            }
            None => {
                self.chords.push(chord);
                true
            }
        })
    }

    /// A copy of the chord at `at`, changed by `change`.
    fn edited(&self, at: usize, change: impl FnOnce(&mut Chord)) -> Result<Chord, ChordError> {
        let mut chord = self.chords.get(at).cloned().ok_or(ChordError::Unknown)?;
        change(&mut chord);
        Ok(chord)
    }

    /// Whether the preset can hold `chord`, in place of the one at `except` if any.
    fn check_chord(&self, chord: &Chord, except: Option<usize>) -> Result<(), ChordError> {
        let layout = self.geometry();
        let known = |code: &u16| {
            keys::kanata_name(*code).is_some() && layout.keys.iter().any(|key| key.code == *code)
        };
        if !(CHORD_MIN_KEYS..=CHORD_MAX_KEYS).contains(&chord.keys.len())
            || !chord.keys.iter().all(known)
        {
            return Err(ChordError::Keys);
        }
        if chord.timeout == 0 {
            return Err(ChordError::Timeout);
        }
        if chord.action == Action::Passthrough
            || chord
                .action
                .target()
                .is_some_and(|id| self.layer_at(id).is_none())
        {
            return Err(ChordError::Action);
        }
        if chord
            .disabled_layers
            .iter()
            .any(|id| self.layer_at(*id).is_none())
        {
            return Err(ChordError::Layer);
        }
        let taken = self
            .chords
            .iter()
            .enumerate()
            .any(|(at, other)| Some(at) != except && other.keys == chord.keys);
        if taken {
            return Err(ChordError::Taken);
        }
        Ok(())
    }
}

/// The keys a chord, or a leader sequence, is made of while the user clicks them on the keyboard: a chord's keys are a
/// set, so a second click takes a key out again; a sequence's are in order and may repeat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    keys: Vec<u16>,
    ordered: bool,
}

impl Picker {
    /// The picker of a chord's keys.
    #[must_use]
    pub fn chord() -> Self {
        Self::default()
    }

    /// Clicks the key with evdev `code` of `view`: a key the view does not have, or kanata has no name for, is ignored,
    /// as is a key past the most a chord has. Whether the keys changed.
    pub fn click(&mut self, view: &KeyboardView, code: u16) -> bool {
        if keys::kanata_name(code).is_none() || view.keys.iter().all(|key| key.code != code) {
            return false;
        }
        if !self.ordered
            && let Some(at) = self.keys.iter().position(|key| *key == code)
        {
            self.keys.remove(at);
            return true;
        }
        if !self.ordered && self.keys.len() >= CHORD_MAX_KEYS {
            return false;
        }
        self.keys.push(code);
        true
    }

    /// The keys picked, in the order they were clicked.
    #[must_use]
    pub fn keys(&self) -> &[u16] {
        &self.keys
    }

    /// Whether enough keys are picked to go on.
    #[must_use]
    pub fn ready(&self) -> bool {
        if self.ordered {
            !self.keys.is_empty()
        } else {
            self.keys.len() >= CHORD_MIN_KEYS
        }
    }

    /// The keys picked, in words: a chord's joined as pressed together.
    #[must_use]
    pub fn words(&self, view: &KeyboardView) -> Message {
        if self.keys.is_empty() {
            return Message::NoKeysPicked;
        }
        together(view, self.keys.iter().copied())
    }
}

/// Keys pressed together, in words, each as its cap in `view` says.
#[must_use]
pub fn together(view: &KeyboardView, codes: impl IntoIterator<Item = u16>) -> Message {
    let mut codes = codes.into_iter().map(|code| label(view, code));
    let first = codes.next().unwrap_or(Message::NoKeysPicked);
    codes.fold(first, |keys, key| Message::ChordKeys {
        keys: text::show(&keys).text,
        key: text::show(&key).text,
    })
}

/// What the cap of the key with evdev `code` says in `view`, else kanata's name for it.
fn label(view: &KeyboardView, code: u16) -> Message {
    view.keys.iter().find(|key| key.code == code).map_or_else(
        || Message::KeyText {
            text: keys::kanata_name(code).map_or_else(|| code.to_string(), str::to_owned),
        },
        |key| key.label.clone(),
    )
}

#[cfg(test)]
mod tests;
