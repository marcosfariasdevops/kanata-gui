//! kanata's active layer on the keyboard view (#22): which tab it is, and the shown layer following it when asked.
//!
//! kanata names a layer by the identifier the generated config gives it ([`kbd::layer_names`]), so the name it reports
//! maps back to a layer of the preset in the same order. That holds only while the preset shown is what kanata runs: no
//! unapplied changes (a change on trial is what runs) and the preset a start or an apply ran last. Otherwise no tab is
//! the active one.

use kanata_gui_core::kbd;
use kanata_gui_core::preset::LayerId;
use kanata_gui_core::service::Systemd;

use super::Runner;
use crate::state::{Event, Link};

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// The layer of the shown preset kanata is on, when the shown preset is what kanata runs.
    pub(super) fn active_layer(&self) -> Option<LayerId> {
        let name = self.state.layer.as_deref()?;
        if !matches!(self.state.link, Link::Connected { .. }) {
            return None;
        }
        let edits = self.edits.as_ref()?;
        let running =
            self.running_preset
                .as_ref()
                .or(self.remembered.value().active_preset.as_ref());
        if running.is_none_or(|running| running != edits.name()) {
            return None;
        }
        if edits.is_dirty() && self.changes.revert_in.is_none() {
            return None;
        }
        let preset = edits.edited();
        let at = kbd::layer_names(preset).iter().position(|n| n == name)?;
        preset.layers.get(at).map(|layer| layer.id)
    }

    /// Shows kanata's active layer when it changed since this last looked, if the settings ask for it.
    pub(super) fn follow_active_layer(&mut self) {
        let active = self.active_layer();
        if active == self.last_active {
            return;
        }
        self.last_active = active;
        self.keyboard_stale = true;
        // a layer that comes back after the changes were discarded or kept is not a change of kanata's layer: the tab the
        // user picked meanwhile stays
        if let Some(layer) = active
            && self.followed != Some(layer)
        {
            self.followed = Some(layer);
            if self.settings.value().follow_layer {
                self.shown_layer = Some(layer);
            }
        }
    }
}
