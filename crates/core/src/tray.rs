//! What the tray shows (#25, [ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)): the icon, the tooltip and the
//! menu, computed from kanata's state, the presets and the active layer. The session hands the result to the tray seam and
//! turns what the seam reports into commands; nothing here talks to the desktop.
//!
//! The menu has the run toggle, a radio item for each preset that was kept at least once (the active preset always, since
//! it runs), the way to the window and Quit. A preset kept never is not offered: the tray switches with no revert
//! countdown to answer ([`crate::presets::List::may_switch`] still holds the other rules). While keyboards have a preset of
//! their own ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)) the presets come in a section per instance,
//! headed by the keyboard's name, and the icon shows the worst state of the instances.

use crate::instance::InstanceId;
use crate::presets::List;
use crate::store::Status;
use crate::text::Message;

/// Whether kanata runs, as the tray tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// The unit runs or is starting.
    On,
    /// The unit does not run: stopped, stopping, not installed or not known.
    Off,
    /// The unit failed.
    Failed,
}

/// Which of the three theme icons the item shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    On,
    Off,
    Failed,
}

impl Icon {
    /// The icon theme's name for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::On => "input-keyboard",
            Self::Off => "input-keyboard-virtual",
            Self::Failed => "dialog-error",
        }
    }
}

/// One line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Starts kanata, or stops it when it runs; checked while it runs.
    Toggle {
        checked: bool,
        enabled: bool,
    },
    Separator,
    /// Runs the preset; checked for the active one.
    Preset {
        /// The instance it runs on.
        instance: InstanceId,
        name: String,
        checked: bool,
        enabled: bool,
    },
    /// The head of an instance's presets, which does nothing: the keyboard's name, or none for the default instance.
    Heading(Option<String>),
    /// Shows the window.
    Open,
    Quit,
}

/// The words of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label<'a> {
    Words(Message),
    /// A preset's own name, shown as it is.
    Name(&'a str),
}

impl Entry {
    /// What the line says; none for a separator.
    #[must_use]
    pub fn label(&self) -> Option<Label<'_>> {
        match self {
            Self::Toggle { .. } => Some(Label::Words(Message::TrayRun)),
            Self::Separator => None,
            Self::Preset { name, .. } => Some(Label::Name(name)),
            Self::Heading(None) => Some(Label::Words(Message::InstanceDefault)),
            Self::Heading(Some(name)) => Some(Label::Name(name)),
            Self::Open => Some(Label::Words(Message::TrayOpen)),
            Self::Quit => Some(Label::Words(Message::Quit)),
        }
    }
}

/// What the item shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub icon: Icon,
    /// The item asks for attention: kanata failed.
    pub attention: bool,
    pub title: Message,
    /// The tooltip's second line: the preset and the active layer while kanata runs, else what the unit is.
    pub description: Message,
    pub entries: Vec<Entry>,
}

/// What the state is computed from.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub run: Run,
    /// A start, a stop or an apply runs: nothing is offered until it ends.
    pub busy: bool,
    /// The active layer, while the link to kanata is up.
    pub layer: Option<&'a str>,
    pub presets: &'a List,
    /// The names of the presets that were kept at least once.
    pub kept: &'a [String],
    /// The instances while keyboards have a preset of their own, the default one first; empty when none has.
    pub sections: &'a [Section],
}

/// An instance, for its section of the menu (ADR 0029).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub instance: InstanceId,
    /// The keyboard's name; `None` for the default instance.
    pub keyboard: Option<String>,
    /// The preset it runs.
    pub active: Option<String>,
}

impl State {
    /// The state for `facts`.
    #[must_use]
    pub fn of(facts: &Facts<'_>) -> Self {
        let Facts {
            run,
            busy,
            layer,
            presets,
            kept,
            sections,
        } = *facts;
        let active = presets.active();
        let (icon, description) = match run {
            Run::On => (
                Icon::On,
                match (active, layer) {
                    (Some(preset), Some(layer)) => Message::TrayTooltip {
                        preset: preset.to_owned(),
                        layer: layer.to_owned(),
                    },
                    (Some(preset), None) => Message::TrayTooltipPreset {
                        preset: preset.to_owned(),
                    },
                    (None, _) => Message::UnitRunning,
                },
            ),
            Run::Off => (Icon::Off, Message::UnitStopped),
            Run::Failed => (Icon::Failed, Message::UnitFailed),
        };
        let mut entries = vec![
            Entry::Toggle {
                checked: run == Run::On,
                enabled: !busy,
            },
            Entry::Separator,
        ];
        let offer = |instance: InstanceId, active: Option<&str>| -> Vec<Entry> {
            presets
                .items
                .iter()
                .filter(|item| item.status == Status::Readable)
                .filter(|item| active == Some(item.name.as_str()) || kept.contains(&item.name))
                .map(|item| Entry::Preset {
                    instance,
                    name: item.name.clone(),
                    checked: active == Some(item.name.as_str()),
                    enabled: !busy && presets.may_switch(&item.name).is_ok(),
                })
                .collect()
        };
        if sections.is_empty() {
            let offered = offer(InstanceId::Default, active);
            if !offered.is_empty() {
                entries.extend(offered);
                entries.push(Entry::Separator);
            }
        } else {
            for section in sections {
                entries.push(Entry::Heading(section.keyboard.clone()));
                entries.extend(offer(section.instance, section.active.as_deref()));
                entries.push(Entry::Separator);
            }
        }
        entries.push(Entry::Open);
        entries.push(Entry::Quit);
        Self {
            icon,
            attention: run == Run::Failed,
            title: Message::AppTitle,
            description,
            entries,
        }
    }
}

#[cfg(test)]
mod tests;
