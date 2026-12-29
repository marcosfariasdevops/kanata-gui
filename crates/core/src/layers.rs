//! Adding, renaming, moving and deleting the layers of an app preset (#20).
//!
//! The first layer is the base layer, the one kanata starts in (the first `deflayer`): it stays first and cannot be
//! deleted. Actions point at a layer by its [`LayerId`], so a rename leaves every key that points at the layer pointing
//! at it, and the generated config follows with the new name (`kbd::layer_names` keeps it a valid, unique kanata
//! identifier). A layer's name is the user's own: it is shown as it is, trimmed, and two layers cannot share one.

use crate::preset::{Action, Layer, LayerId, Preset};
use crate::text::Message;
use std::collections::BTreeMap;

/// Why a change to the layers was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerError {
    /// The preset has no layer with this id.
    Unknown(LayerId),
    /// The base layer cannot be deleted or moved, and no layer can take its place.
    Base,
    /// The name is empty once trimmed.
    EmptyName,
    /// Another layer has this name.
    NameTaken(String),
    /// A rename to the name the layer has.
    Unchanged,
}

impl LayerError {
    /// What the user is told.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Unknown(_) | Self::Base => Message::LayerNotChanged,
            Self::EmptyName => Message::LayerNameEmpty,
            Self::NameTaken(name) => Message::LayerNameTaken { name: name.clone() },
            Self::Unchanged => Message::LayerNameUnchanged,
        }
    }
}

impl Preset {
    /// Where the layer with `id` is in the preset's order; 0 is the base layer.
    #[must_use]
    pub fn layer_at(&self, id: LayerId) -> Option<usize> {
        self.layers.iter().position(|layer| layer.id == id)
    }

    /// How many keys of the other layers, chords (#43) and leader sequences (#70) point at the layer `id`: what a delete
    /// resets or removes.
    #[must_use]
    pub fn references(&self, id: LayerId) -> usize {
        self.layers
            .iter()
            .filter(|layer| layer.id != id)
            .flat_map(|layer| layer.keys.values())
            .chain(self.chords.iter().map(|chord| &chord.action))
            .chain(self.sequences.iter().map(|sequence| &sequence.action))
            .filter(|action| points_at(action, id))
            .count()
    }

    /// Adds an empty layer named `name` at the end; its id is new.
    ///
    /// # Errors
    /// [`LayerError::EmptyName`] or [`LayerError::NameTaken`].
    pub fn add_layer(&mut self, name: &str) -> Result<LayerId, LayerError> {
        let name = self.free_name(name, None)?;
        let id = LayerId(
            self.layers
                .iter()
                .map(|layer| layer.id.0.saturating_add(1))
                .max()
                .unwrap_or(0),
        );
        self.layers.push(Layer {
            id,
            name,
            keys: BTreeMap::new(),
        });
        Ok(id)
    }

    /// Renames the layer `id`; the keys that point at it keep pointing at it.
    ///
    /// # Errors
    /// [`LayerError::Unknown`], [`LayerError::EmptyName`], [`LayerError::NameTaken`], or [`LayerError::Unchanged`] for the
    /// name the layer has, so a rename always ends with a change or a refusal to tell.
    pub fn rename_layer(&mut self, id: LayerId, name: &str) -> Result<(), LayerError> {
        let at = self.layer_at(id).ok_or(LayerError::Unknown(id))?;
        let name = self.free_name(name, Some(id))?;
        if self.layers[at].name == name {
            return Err(LayerError::Unchanged);
        }
        self.layers[at].name = name;
        Ok(())
    }

    /// Moves the layer `id` to the place `to` in the order, the others closing up around it.
    ///
    /// # Errors
    /// [`LayerError::Unknown`]; [`LayerError::Base`] for the base layer, or a place that is the base layer's or past
    /// the last.
    pub fn move_layer(&mut self, id: LayerId, to: usize) -> Result<(), LayerError> {
        let at = self.layer_at(id).ok_or(LayerError::Unknown(id))?;
        if at == 0 || to == 0 || to >= self.layers.len() {
            return Err(LayerError::Base);
        }
        let layer = self.layers.remove(at);
        self.layers.insert(to, layer);
        Ok(())
    }

    /// Deletes the layer `id`. The keys of the other layers that point at it are reset (a key with no entry does what
    /// its cap says on the base layer, and is transparent elsewhere); how many were.
    ///
    /// # Errors
    /// [`LayerError::Unknown`]; [`LayerError::Base`] for the base layer.
    pub fn delete_layer(&mut self, id: LayerId) -> Result<usize, LayerError> {
        let at = self.layer_at(id).ok_or(LayerError::Unknown(id))?;
        if at == 0 {
            return Err(LayerError::Base);
        }
        self.layers.remove(at);
        let mut reset = 0;
        for layer in &mut self.layers {
            let before = layer.keys.len();
            layer.keys.retain(|_, action| !points_at(action, id));
            reset += before - layer.keys.len();
        }
        // a chord that makes the layer active goes, and the others are no longer off on it
        let before = self.chords.len();
        self.chords.retain(|chord| !points_at(&chord.action, id));
        reset += before - self.chords.len();
        for chord in &mut self.chords {
            chord.disabled_layers.remove(&id);
        }
        let before = self.sequences.len();
        self.sequences
            .retain(|sequence| !points_at(&sequence.action, id));
        reset += before - self.sequences.len();
        Ok(reset)
    }

    /// `name` trimmed, when no layer but `except` has it.
    fn free_name(&self, name: &str, except: Option<LayerId>) -> Result<String, LayerError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(LayerError::EmptyName);
        }
        let taken = self
            .layers
            .iter()
            .filter(|layer| Some(layer.id) != except)
            .any(|layer| layer.name.trim().to_lowercase() == name.to_lowercase());
        if taken {
            return Err(LayerError::NameTaken(name.to_owned()));
        }
        Ok(name.to_owned())
    }
}

/// Whether the action makes the layer `id` active.
fn points_at(action: &Action, id: LayerId) -> bool {
    action.target() == Some(id)
}

#[cfg(test)]
mod tests;
