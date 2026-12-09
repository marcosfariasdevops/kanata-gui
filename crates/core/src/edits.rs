//! The unsaved edits of an app preset (#65): what the user changed in the window and has not applied yet.
//!
//! [`Edits`] holds the preset as kanata last ran it (the applied one) and the preset with the user's changes. The changes
//! stay in memory until Apply (ADR 0012): nothing reaches the preset's file or kanata before the user keeps them, so
//! Discard, a revert or a quit leaves the store as it was. The frontend asks before it lets unapplied changes go
//! ([`Edits::is_dirty`]).

use crate::preset::{Action, Preset};

/// The applied preset and the one being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edits {
    name: String,
    applied: Preset,
    edited: Preset,
}

impl Edits {
    /// No changes yet to the preset `name` as it is stored.
    #[must_use]
    pub fn new(name: String, preset: Preset) -> Self {
        Self {
            name,
            edited: preset.clone(),
            applied: preset,
        }
    }

    /// The preset's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The preset was renamed to `name`; the changes stay.
    pub fn rename(&mut self, name: String) {
        self.name = name;
    }

    /// The preset with the changes: what the keyboard view shows and what Apply runs.
    #[must_use]
    pub const fn edited(&self) -> &Preset {
        &self.edited
    }

    /// The preset as it was applied last: what Discard goes back to.
    #[must_use]
    pub const fn applied(&self) -> &Preset {
        &self.applied
    }

    /// Whether there are changes that are not applied.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.edited != self.applied
    }

    /// Sets what the key with evdev `code` does on the layer at `layer` (0 is the base layer); [`Action::Passthrough`]
    /// takes the key's entry out, as a key with none is passthrough. Whether anything changed: a layer that does not
    /// exist changes nothing.
    pub fn set(&mut self, layer: usize, code: u16, action: &Action) -> bool {
        let Some(keys) = self.edited.layers.get_mut(layer).map(|l| &mut l.keys) else {
            return false;
        };
        let before = if *action == Action::Passthrough {
            keys.remove(&code)
        } else {
            keys.insert(code, action.clone())
        };
        before.as_ref() != Some(action) && !(before.is_none() && *action == Action::Passthrough)
    }

    /// The changes are dropped: the edited preset is the applied one again.
    pub fn discard(&mut self) {
        self.edited.clone_from(&self.applied);
    }

    /// The changes were applied and kept: they are the applied preset now.
    pub fn keep(&mut self) {
        self.applied.clone_from(&self.edited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::LayoutId;

    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;

    fn edits() -> Edits {
        Edits::new("main".to_owned(), Preset::new(LayoutId::Ansi))
    }

    #[test]
    fn a_new_preset_has_no_changes() {
        let e = edits();
        assert!(!e.is_dirty());
        assert_eq!(e.name(), "main");
        assert_eq!(e.edited(), e.applied());
    }

    #[test]
    fn a_change_is_dirty_until_discarded() {
        let mut e = edits();
        assert!(e.set(0, KEY_A, &Action::Key { code: KEY_B }));
        assert!(e.is_dirty());
        assert_eq!(
            e.edited().layers[0].keys.get(&KEY_A),
            Some(&Action::Key { code: KEY_B })
        );
        assert!(e.applied().layers[0].keys.is_empty());
        e.discard();
        assert!(!e.is_dirty());
        assert!(e.edited().layers[0].keys.is_empty());
    }

    #[test]
    fn a_change_undone_by_hand_is_not_dirty() {
        let mut e = edits();
        e.set(0, KEY_A, &Action::NoOp);
        assert!(e.set(0, KEY_A, &Action::Passthrough));
        assert!(!e.is_dirty());
    }

    #[test]
    fn setting_what_is_there_changes_nothing() {
        let mut e = edits();
        assert!(!e.set(0, KEY_A, &Action::Passthrough));
        e.set(0, KEY_A, &Action::NoOp);
        assert!(!e.set(0, KEY_A, &Action::NoOp));
        assert!(!e.set(7, KEY_A, &Action::NoOp));
    }

    #[test]
    fn kept_changes_are_the_applied_preset() {
        let mut e = edits();
        e.set(0, KEY_A, &Action::NoOp);
        e.keep();
        assert!(!e.is_dirty());
        e.discard();
        assert_eq!(e.edited().layers[0].keys.get(&KEY_A), Some(&Action::NoOp));
    }
}
