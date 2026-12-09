//! The key edit panel (#19): what the user can make a key of the shown layer do, and the action a choice gives.
//!
//! A frontend opens a [`Panel`] on a key of the [`KeyboardView`] (the key the user clicked or focused and activated), lets
//! the user change its [`Choice`] through the panel's methods, and sends [`Panel::action`] to the session as the key's
//! new action on the shown layer. The panel offers the actions of #10: another key, a key with modifiers, nothing
//! (`XX`), a layer while held (`layer-while-held`), a switch to a layer (`layer-switch`) and the reset to the default
//! (the key itself on the base layer, transparent `_` on another). A layer action points at another layer of the preset,
//! so it is offered only where the preset has one.

use crate::keyboard::{KeyboardView, modifier_cap};
use crate::keys;
use crate::preset::{Action, LayerId, Modifier};
use crate::text::Message;
use std::collections::BTreeSet;

/// The modifiers a key can hold, in the order the panel lists them.
pub const MODIFIERS: [Modifier; 8] = [
    Modifier::LeftCtrl,
    Modifier::RightCtrl,
    Modifier::LeftShift,
    Modifier::RightShift,
    Modifier::LeftAlt,
    Modifier::RightAlt,
    Modifier::LeftMeta,
    Modifier::RightMeta,
];

/// The kinds of action the panel offers, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another key.
    Key,
    /// Another key with modifiers held.
    KeyWithMods,
    /// Nothing (`XX`).
    Disable,
    /// Another layer while the key is held.
    LayerWhileHeld,
    /// Another layer until the next switch.
    LayerSwitch,
    /// What the key does by default: itself on the base layer, the base layer's action on another.
    Reset,
}

impl Kind {
    /// What the panel calls the kind.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::Key => Message::KindKey,
            Self::KeyWithMods => Message::KindKeyWithMods,
            Self::Disable => Message::KindDisable,
            Self::LayerWhileHeld => Message::KindLayerWhileHeld,
            Self::LayerSwitch => Message::KindLayerSwitch,
            Self::Reset => Message::KindReset,
        }
    }

    /// The kind needs an output key.
    #[must_use]
    pub const fn wants_key(self) -> bool {
        matches!(self, Self::Key | Self::KeyWithMods)
    }

    /// The kind needs a layer.
    #[must_use]
    pub const fn wants_layer(self) -> bool {
        matches!(self, Self::LayerWhileHeld | Self::LayerSwitch)
    }
}

/// A layer a layer action can point at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: LayerId,
    /// The user's own name, shown as it is.
    pub name: String,
}

/// What the panel offers on the shown layer of an app preset, the same for each of its keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    /// The kinds of action offered, in order: the layer actions only where there is another layer to point at.
    pub kinds: Vec<Kind>,
    /// The layers a layer action can point at: every layer but the shown one, in the preset's order.
    pub targets: Vec<Target>,
    /// What the reset to the default does on the shown layer.
    pub reset: Message,
}

impl Editor {
    /// The editor of the shown layer, `base` when it is the base layer, with the other layers as targets.
    #[must_use]
    pub fn new(base: bool, targets: Vec<Target>) -> Self {
        let kinds = [
            Kind::Key,
            Kind::KeyWithMods,
            Kind::Disable,
            Kind::LayerWhileHeld,
            Kind::LayerSwitch,
            Kind::Reset,
        ]
        .into_iter()
        .filter(|kind| !kind.wants_layer() || !targets.is_empty())
        .collect();
        Self {
            kinds,
            targets,
            reset: if base {
                Message::ResetBase
            } else {
                Message::ResetLayer
            },
        }
    }
}

/// What the user chose for a key: the kind and what it needs. The values of the other kinds stay, so switching kinds
/// back and forth loses nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: Kind,
    /// The output key, by evdev code.
    pub key: Option<u16>,
    pub mods: BTreeSet<Modifier>,
    pub layer: Option<LayerId>,
}

impl Choice {
    /// The choice that gives `action`.
    #[must_use]
    pub fn of(action: &Action) -> Self {
        let mut choice = Self {
            kind: Kind::Reset,
            key: None,
            mods: BTreeSet::new(),
            layer: None,
        };
        match action {
            Action::Passthrough => {}
            Action::Key { code } => {
                choice.kind = Kind::Key;
                choice.key = Some(*code);
            }
            Action::KeyWithMods { mods, code } => {
                choice.kind = Kind::KeyWithMods;
                choice.key = Some(*code);
                choice.mods.clone_from(mods);
            }
            Action::NoOp => choice.kind = Kind::Disable,
            Action::LayerWhileHeld { layer } => {
                choice.kind = Kind::LayerWhileHeld;
                choice.layer = Some(*layer);
            }
            Action::LayerSwitch { layer } => {
                choice.kind = Kind::LayerSwitch;
                choice.layer = Some(*layer);
            }
        }
        choice
    }

    /// The action the choice gives; `None` while it misses what its kind needs: an output key kanata names, a
    /// modifier for a key with modifiers, a layer.
    #[must_use]
    pub fn action(&self) -> Option<Action> {
        let key = self.key.filter(|code| keys::kanata_name(*code).is_some());
        Some(match self.kind {
            Kind::Key => Action::Key { code: key? },
            Kind::KeyWithMods if !self.mods.is_empty() => Action::KeyWithMods {
                mods: self.mods.clone(),
                code: key?,
            },
            Kind::KeyWithMods => return None,
            Kind::Disable => Action::NoOp,
            Kind::LayerWhileHeld => Action::LayerWhileHeld { layer: self.layer? },
            Kind::LayerSwitch => Action::LayerSwitch { layer: self.layer? },
            Kind::Reset => Action::Passthrough,
        })
    }
}

/// The panel open on one key of the shown layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// The key changed, by evdev code.
    pub code: u16,
    /// What its cap says.
    pub label: Message,
    /// kanata's name of the key, as a config names it.
    pub kanata_name: String,
    /// The name of the shown layer, which the change goes to.
    pub layer: String,
    pub editor: Editor,
    pub choice: Choice,
}

impl Panel {
    /// The panel on the key with evdev `code` of `view`, its choice the key's action on the shown layer. `None` for a key
    /// the view does not have, or a view without an app preset, whose keys cannot be changed.
    #[must_use]
    pub fn open(view: &KeyboardView, code: u16) -> Option<Self> {
        let editor = view.editor.clone()?;
        let key = view.keys.iter().find(|key| key.code == code)?;
        Some(Self {
            code,
            label: key.label.clone(),
            kanata_name: key.kanata_name.clone(),
            layer: view.layer.clone().unwrap_or_default(),
            editor,
            choice: key.choice.clone(),
        })
    }

    /// The panel keeps its choice on a new view of the same key: the labels and the targets are the new view's.
    /// `false` when the new view no longer has the key or the layer, and the panel is to close.
    pub fn follow(&mut self, view: &KeyboardView) -> bool {
        let Some(mut fresh) = Self::open(view, self.code) else {
            return false;
        };
        if fresh.layer != self.layer {
            return false;
        }
        fresh.choice = self.choice.clone();
        if fresh.editor.kinds.contains(&fresh.choice.kind) {
            // a layer kind whose layer is gone points at the first target again
            fresh.set_kind(fresh.choice.kind);
        } else {
            fresh.choice.kind = Kind::Reset;
        }
        *self = fresh;
        true
    }

    /// Choose the kind `kind`, if offered. A layer kind with no layer chosen yet points at the first target.
    pub fn set_kind(&mut self, kind: Kind) {
        if !self.editor.kinds.contains(&kind) {
            return;
        }
        self.choice.kind = kind;
        let chosen = self
            .choice
            .layer
            .is_some_and(|id| self.editor.targets.iter().any(|t| t.id == id));
        if kind.wants_layer() && !chosen {
            self.choice.layer = self.editor.targets.first().map(|t| t.id);
        }
    }

    /// Pick the output key with evdev `code`, as the on-screen keyboard does. A key kanata has no name for is ignored.
    pub fn pick(&mut self, code: u16) -> bool {
        if keys::kanata_name(code).is_none() {
            return false;
        }
        self.choice.key = Some(code);
        true
    }

    /// Pick the output key that was pressed, by its XKB keycode, which is the evdev code plus 8. While kanata runs it
    /// grabs the keyboard, so this is kanata's output and not the physical key ([`Message::PressItNote`]).
    pub fn press(&mut self, xkb_keycode: u32) -> bool {
        xkb_keycode
            .checked_sub(8)
            .and_then(|code| u16::try_from(code).ok())
            .is_some_and(|code| self.pick(code))
    }

    /// Hold `modifier` with the output key, or not.
    pub fn toggle(&mut self, modifier: Modifier) {
        if !self.choice.mods.remove(&modifier) {
            self.choice.mods.insert(modifier);
        }
    }

    /// Point the layer action at `layer`, if it is a target.
    pub fn set_layer(&mut self, layer: LayerId) {
        if self.editor.targets.iter().any(|t| t.id == layer) {
            self.choice.layer = Some(layer);
        }
    }

    /// The action to send; `None` while the choice is not complete, or points at a layer that is not a target.
    #[must_use]
    pub fn action(&self) -> Option<Action> {
        let action = self.choice.action()?;
        let target = match &action {
            Action::LayerWhileHeld { layer } | Action::LayerSwitch { layer } => Some(*layer),
            _ => None,
        };
        target
            .is_none_or(|id| self.editor.targets.iter().any(|t| t.id == id))
            .then_some(action)
    }

    /// The chosen output key, as its cap says, in the view's labels; `None` before one is picked.
    #[must_use]
    pub fn output(&self, view: &KeyboardView) -> Option<Message> {
        let code = self.choice.key?;
        Some(view.keys.iter().find(|key| key.code == code).map_or_else(
            || Message::KeyText {
                text: keys::kanata_name(code).map_or_else(|| code.to_string(), str::to_owned),
            },
            |key| key.label.clone(),
        ))
    }

    /// What the panel calls each of [`MODIFIERS`].
    #[must_use]
    pub fn modifier_names() -> Vec<Message> {
        MODIFIERS
            .iter()
            .map(|m| Message::Key(modifier_cap(*m)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
