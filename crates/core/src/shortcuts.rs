//! The global shortcuts (#27, [ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)): the three actions the app
//! registers with the desktop, with the words the desktop lists them under, and which preset the next and the previous one
//! choose. The session registers them and turns what the user does into commands; nothing here talks to the desktop.
//!
//! Next and previous take the tray's way ([ADR 0022](../../../docs/adr/0022-kept-presets.md)): they go through the presets
//! the tray offers, the readable ones that were kept at least once and the active one, in the list's order, and wrap
//! around. With one such preset there is nothing to switch to.

use crate::presets::List;
use crate::store::Status;
use crate::text::Message;

/// What a global shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Starts kanata, or stops it when it runs.
    Toggle,
    /// Runs the preset after the active one.
    NextPreset,
    /// Runs the preset before the active one.
    PreviousPreset,
}

impl Action {
    /// Every action, in the order the desktop lists them.
    pub const ALL: [Self; 3] = [Self::Toggle, Self::NextPreset, Self::PreviousPreset];

    /// The id the desktop knows the shortcut by: stable across versions, since the user's assignment is kept under it.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::NextPreset => "next-preset",
            Self::PreviousPreset => "previous-preset",
        }
    }

    /// The action with this id; none for an id of another version.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.id() == id)
    }

    /// What the desktop shows beside the shortcut.
    #[must_use]
    pub const fn description(self) -> Message {
        match self {
            Self::Toggle => Message::ShortcutToggle,
            Self::NextPreset => Message::ShortcutNextPreset,
            Self::PreviousPreset => Message::ShortcutPreviousPreset,
        }
    }
}

/// The preset the next (`forward`) or the previous shortcut runs: the one after or before the active preset among the
/// presets the tray offers (`kept` are the names kept at least once). `None` when there is no active preset among them or
/// no other one to go to.
#[must_use]
pub fn step(presets: &List, kept: &[String], forward: bool) -> Option<String> {
    let offered: Vec<&str> = presets
        .items
        .iter()
        .filter(|item| item.status == Status::Readable)
        .filter(|item| item.active || kept.contains(&item.name))
        .map(|item| item.name.as_str())
        .collect();
    if offered.len() < 2 {
        return None;
    }
    let at = offered
        .iter()
        .position(|name| presets.active() == Some(*name))?;
    let to = if forward {
        (at + 1) % offered.len()
    } else {
        (at + offered.len() - 1) % offered.len()
    };
    offered.get(to).map(|name| (*name).to_owned())
}

#[cfg(test)]
mod tests;
