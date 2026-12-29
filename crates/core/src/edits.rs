//! The unsaved edits of an app preset (#65): what the user changed in the window and has not applied yet.
//!
//! [`Edits`] holds the preset as kanata last ran it (the applied one) and the preset with the user's changes. The changes
//! stay in memory until Apply (ADR 0012): nothing reaches the preset's file or kanata before the user keeps them, so
//! Discard, a revert or a quit leaves the store as it was. The frontend asks before it lets unapplied changes go
//! ([`Edits::is_dirty`]).

use std::collections::BTreeSet;

use crate::layers::LayerError;
use crate::layout::{Layout, LayoutId};
use crate::preset::{Action, LayerId, Preset};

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

    /// Sets what the key with evdev `code` does on the layer `layer`; [`Action::Passthrough`] takes the key's entry out,
    /// as a key with none is passthrough. Whether anything changed: a layer that does not exist changes nothing, nor does
    /// an action that points at a layer the preset does not have, which no config could run.
    pub fn set(&mut self, layer: LayerId, code: u16, action: &Action) -> bool {
        if let Some(to) = action.target()
            && self.edited.layer_at(to).is_none()
        {
            return false;
        }
        let at = self.edited.layer_at(layer);
        let Some(keys) = at
            .and_then(|at| self.edited.layers.get_mut(at))
            .map(|l| &mut l.keys)
        else {
            return false;
        };
        let before = if *action == Action::Passthrough {
            keys.remove(&code)
        } else {
            keys.insert(code, action.clone())
        };
        before.as_ref() != Some(action) && !(before.is_none() && *action == Action::Passthrough)
    }

    /// Changes the edited preset's layers with `change` ([`crate::layers`]); a refused change leaves them as they were.
    ///
    /// # Errors
    /// What `change` refused.
    pub fn change_layers<T>(
        &mut self,
        change: impl FnOnce(&mut Preset) -> Result<T, LayerError>,
    ) -> Result<T, LayerError> {
        change(&mut self.edited)
    }

    /// The changes are dropped: the edited preset is the applied one again.
    pub fn discard(&mut self) {
        self.edited.clone_from(&self.applied);
    }

    /// Changes the edited preset's settings with `change` ([`Preset::set_process_unmapped_keys`] and the others), which
    /// says whether it changed anything.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Preset) -> bool) -> bool {
        change(&mut self.edited)
    }

    /// Moves the edited preset to another physical layout, the built-in `layout` or, in its place, the imported `custom`;
    /// whether that changed it. A key the new layout does not have loses what it does, as no config could map it; it
    /// takes it back from the applied preset when a later move, with the changes still unapplied, brings the key back.
    pub fn change_layout(&mut self, layout: LayoutId, custom: Option<Layout>) -> bool {
        if self.edited.custom_layout == custom && (custom.is_some() || self.edited.layout == layout)
        {
            return false;
        }
        let codes = |geometry: &Layout| -> BTreeSet<u16> {
            geometry.keys.iter().map(|key| key.code).collect()
        };
        let old = codes(&self.edited.geometry());
        self.edited.layout = layout;
        self.edited.custom_layout = custom;
        let new = codes(&self.edited.geometry());
        let layers: BTreeSet<LayerId> = self.edited.layers.iter().map(|l| l.id).collect();
        for layer in &mut self.edited.layers {
            layer.keys.retain(|code, _| new.contains(code));
            let applied = self.applied.layers.iter().find(|l| l.id == layer.id);
            for (code, action) in applied.iter().flat_map(|l| &l.keys) {
                if new.contains(code)
                    && !old.contains(code)
                    && action.target().is_none_or(|to| layers.contains(&to))
                {
                    layer.keys.insert(*code, action.clone());
                }
            }
        }
        true
    }

    /// The changes were applied and kept: they are the applied preset now.
    pub fn keep(&mut self) {
        self.applied.clone_from(&self.edited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defcfg_options::DefcfgOptions;

    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;
    const BASE: LayerId = LayerId(0);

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
        assert!(e.set(BASE, KEY_A, &Action::Key { code: KEY_B }));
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
        e.set(BASE, KEY_A, &Action::NoOp);
        assert!(e.set(BASE, KEY_A, &Action::Passthrough));
        assert!(!e.is_dirty());
    }

    #[test]
    fn setting_what_is_there_changes_nothing() {
        let mut e = edits();
        assert!(!e.set(BASE, KEY_A, &Action::Passthrough));
        e.set(BASE, KEY_A, &Action::NoOp);
        assert!(!e.set(BASE, KEY_A, &Action::NoOp));
        assert!(!e.set(LayerId(7), KEY_A, &Action::NoOp));
        assert!(!e.set(BASE, KEY_B, &Action::LayerSwitch { layer: LayerId(7) }));
    }

    #[test]
    fn a_layer_change_is_dirty_and_a_refused_one_changes_nothing() {
        let mut e = edits();
        let nav = e.change_layers(|p| p.add_layer("nav")).unwrap();
        assert!(e.is_dirty());
        assert!(e.set(nav, KEY_A, &Action::NoOp));
        assert_eq!(e.edited().layers[1].keys.get(&KEY_A), Some(&Action::NoOp));
        let before = e.edited().clone();
        assert_eq!(
            e.change_layers(|p| p.delete_layer(BASE)),
            Err(LayerError::Base)
        );
        assert_eq!(e.edited(), &before);
        e.discard();
        assert_eq!(e.edited().layers.len(), 1);
    }

    #[test]
    fn a_setting_is_a_change_until_it_is_put_back() {
        let mut e = edits();
        assert!(e.change_settings(|p| p.set_process_unmapped_keys(true)));
        assert!(e.is_dirty());
        assert!(!e.change_settings(|p| p.set_process_unmapped_keys(true)));
        assert!(e.change_settings(|p| p.set_device_excluded("Keychron K2", true)));
        assert!(e.change_settings(|p| p.set_device_excluded("Keychron K2", false)));
        assert!(e.change_settings(|p| p.set_process_unmapped_keys(false)));
        assert!(!e.is_dirty());
    }

    #[test]
    fn the_defcfg_options_are_a_change_until_they_are_put_back() {
        let mut e = edits();
        let options = DefcfgOptions {
            block_unmapped_keys: true,
            ..DefcfgOptions::default()
        };
        assert!(e.change_settings(|p| p.set_defcfg_options(options.clone())));
        assert!(e.is_dirty());
        assert!(!e.change_settings(|p| p.set_defcfg_options(options.clone())));
        assert!(e.change_settings(|p| p.set_defcfg_options(DefcfgOptions::default())));
        assert!(!e.is_dirty());
    }

    #[test]
    fn a_layout_change_drops_the_keys_it_lacks_until_they_are_back() {
        const KEY_KP7: u16 = 71;
        let mut preset = Preset::new(LayoutId::Ansi);
        preset.layers[0].keys.insert(KEY_A, Action::NoOp);
        preset.layers[0].keys.insert(KEY_KP7, Action::NoOp);
        let mut e = Edits::new("main".to_owned(), preset);
        assert!(!e.change_layout(LayoutId::Ansi, None));

        assert!(e.change_layout(LayoutId::AnsiTkl, None));
        assert!(e.is_dirty());
        assert_eq!(e.edited().layers[0].keys.len(), 1);
        crate::kbd::generate(e.edited()).unwrap();
        assert!(e.change_layout(LayoutId::Ansi, None));
        assert!(!e.is_dirty());

        // a key both layouts have keeps what the user changed it to
        e.set(BASE, KEY_A, &Action::Passthrough);
        assert!(e.change_layout(LayoutId::Abnt2, None));
        assert!(!e.edited().layers[0].keys.contains_key(&KEY_A));

        // an imported layout stands in place of the built-in one, which clears it
        let board = Layout::builtin(LayoutId::Iso60);
        assert!(e.change_layout(LayoutId::Abnt2, Some(board.clone())));
        assert!(!e.change_layout(LayoutId::Abnt2, Some(board.clone())));
        assert_eq!(e.edited().geometry(), board);
        assert!(e.change_layout(LayoutId::Abnt2, None));
        assert_eq!(e.edited().geometry(), Layout::builtin(LayoutId::Abnt2));
    }

    #[test]
    fn kept_changes_are_the_applied_preset() {
        let mut e = edits();
        e.set(BASE, KEY_A, &Action::NoOp);
        e.keep();
        assert!(!e.is_dirty());
        e.discard();
        assert_eq!(e.edited().layers[0].keys.get(&KEY_A), Some(&Action::NoOp));
    }
}
