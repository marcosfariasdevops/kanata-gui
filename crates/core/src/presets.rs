//! The preset list (#23): the presets of the store with the two marks a frontend shows, and the rules of the list's
//! changes.
//!
//! The **active** preset is the one kanata runs, the name the app's state holds ([`Store::resolve_active`]); the
//! **selected** one is the one the window shows, which the session keeps and which is the active one until the user picks
//! another. Selecting does not change what kanata runs; switching runs it on trial. Names are unique across kinds (the store's
//! rule). A new preset is a copy of the default identity preset; the active preset and the last preset cannot be deleted.
//! While a change runs on trial (ADR 0012) the list is `locked`: nothing is selected, renamed or deleted, since Keep
//! saves the preset the change was made in and a revert puts the active one back by name.

use crate::layout::LayoutId;
use crate::preset::Preset;
use crate::store::{self, Kind, Loaded, MAX_NAME_BYTES, Status, Store};
use crate::text::Message;

/// One preset of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its name, shown as it is: the user's own, or the one a new preset or a copy was given in the user's language then.
    pub name: String,
    pub kind: Kind,
    /// Whether the app can read it.
    pub status: Status,
    /// kanata runs it.
    pub active: bool,
    /// The window shows it.
    pub selected: bool,
}

impl Item {
    /// What the list says of it beside its name, when anything: that it cannot be used, and why.
    #[must_use]
    pub fn note(&self) -> Option<Message> {
        match &self.status {
            Status::Readable => None,
            Status::TooNew(_) => Some(Message::PresetTooNew),
            Status::Invalid(reason) => Some(Message::PresetUnreadable {
                reason: reason.clone(),
            }),
        }
    }
}

/// Why a change of the list was refused; nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No preset has this name.
    NotFound(String),
    /// The name is not one a preset can have.
    InvalidName(String),
    /// Another preset has this name.
    Taken(String),
    /// The active preset cannot be deleted.
    Active(String),
    /// The last preset cannot be deleted.
    Last,
    /// The app cannot read this preset, so it cannot be shown or copied.
    Unusable(String),
    /// A change runs on trial: Keep or Revert first.
    Locked,
    /// The shown preset has changes that are not applied: apply or discard them before another preset is run.
    Unapplied,
    /// The store failed; the system's own message.
    Store(String),
}

impl Refusal {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::NotFound(name) => Message::PresetNotFound { name: name.clone() },
            Self::InvalidName(name) => Message::PresetNameInvalid { name: name.clone() },
            Self::Taken(name) => Message::PresetNameTaken { name: name.clone() },
            Self::Active(name) => Message::PresetDeleteActive { name: name.clone() },
            Self::Last => Message::PresetDeleteLast,
            Self::Unusable(name) => Message::PresetUnusable { name: name.clone() },
            Self::Locked => Message::PresetsLocked,
            Self::Unapplied => Message::ChangesUnapplied,
            Self::Store(detail) => Message::StoreFailed {
                detail: detail.clone(),
            },
        }
    }

    fn of(e: store::Error) -> Self {
        match e {
            store::Error::InvalidName(name) => Self::InvalidName(name),
            store::Error::NotFound(name) => Self::NotFound(name),
            store::Error::NameTaken(name) => Self::Taken(name),
            store::Error::TooNew { name, .. } | store::Error::Invalid { name, .. } => {
                Self::Unusable(name)
            }
            store::Error::Io(e) => Self::Store(e.to_string()),
        }
    }
}

/// The presets, sorted as the store lists them, with their marks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub items: Vec<Item>,
    /// A change runs on trial: the list can grow, but nothing is selected, renamed or deleted.
    pub locked: bool,
    /// The shown preset has changes that are not applied, which running another preset would lose.
    pub unapplied: bool,
}

impl List {
    /// Reads the store. `active` is the name the app's state holds, resolved as a start resolves it; `selected` the one
    /// the window shows, which falls back to the active one when no preset the app can read has that name.
    ///
    /// # Errors
    /// I/O errors from listing.
    pub fn read(
        store: &Store,
        active: Option<&str>,
        selected: Option<&str>,
        locked: bool,
    ) -> Result<Self, store::Error> {
        let active = store.resolve_active(active)?;
        let entries = store.list()?;
        let usable = |name: &str| {
            entries
                .iter()
                .any(|e| e.name == name && e.status == Status::Readable)
        };
        let selected = selected
            .filter(|name| usable(name))
            .map(str::to_owned)
            .or_else(|| active.clone());
        let items = entries
            .into_iter()
            .map(|e| Item {
                active: active.as_deref() == Some(e.name.as_str()),
                selected: selected.as_deref() == Some(e.name.as_str()),
                name: e.name,
                kind: e.kind,
                status: e.status,
            })
            .collect();
        Ok(Self {
            items,
            locked,
            unapplied: false,
        })
    }

    /// The preset named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.name == name)
    }

    /// The active preset's name.
    #[must_use]
    pub fn active(&self) -> Option<&str> {
        self.items
            .iter()
            .find(|item| item.active)
            .map(|item| item.name.as_str())
    }

    /// The selected preset's name.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.items
            .iter()
            .find(|item| item.selected)
            .map(|item| item.name.as_str())
    }

    fn found(&self, name: &str) -> Result<&Item, Refusal> {
        self.get(name)
            .ok_or_else(|| Refusal::NotFound(name.to_owned()))
    }

    fn unlocked(&self) -> Result<(), Refusal> {
        if self.locked {
            Err(Refusal::Locked)
        } else {
            Ok(())
        }
    }

    /// Whether `name` can be selected: it is there, the app can read it and the list is not locked.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_select(&self, name: &str) -> Result<(), Refusal> {
        self.unlocked()?;
        if self.found(name)?.status == Status::Readable {
            Ok(())
        } else {
            Err(Refusal::Unusable(name.to_owned()))
        }
    }

    /// Whether `name` can be run in place of the active preset: it is there, the app can read it, the list is not
    /// locked and the shown preset has no changes that are not applied. The active preset is not refused: running it
    /// again is a no-op the caller skips.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_switch(&self, name: &str) -> Result<(), Refusal> {
        self.may_select(name)?;
        if self.unapplied {
            Err(Refusal::Unapplied)
        } else {
            Ok(())
        }
    }

    /// Whether `name` can be renamed: it is there and the list is not locked.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_rename(&self, name: &str) -> Result<(), Refusal> {
        self.unlocked()?;
        self.found(name).map(drop)
    }

    /// Whether `name` can be deleted: it is there, it is not the active preset nor the last one, and the list is not
    /// locked.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_delete(&self, name: &str) -> Result<(), Refusal> {
        self.unlocked()?;
        let item = self.found(name)?;
        if item.active {
            Err(Refusal::Active(name.to_owned()))
        } else if self.items.len() <= 1 {
            Err(Refusal::Last)
        } else {
            Ok(())
        }
    }

    /// Whether `name` can be copied: it is there and the app can read it.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_duplicate(&self, name: &str) -> Result<(), Refusal> {
        if self.found(name)?.status == Status::Readable {
            Ok(())
        } else {
            Err(Refusal::Unusable(name.to_owned()))
        }
    }

    /// A name no preset has, from `base`: `base` itself, or `base 2`, `base 3` and so on. The base is trimmed, and
    /// cut where the name would be longer than a name can be.
    #[must_use]
    pub fn unique(&self, base: &str) -> String {
        let base = base.trim();
        let taken = |name: &str| self.items.iter().any(|item| item.name == name);
        let mut n = 1_usize;
        loop {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let room = MAX_NAME_BYTES.saturating_sub(suffix.len());
            let mut cut = String::new();
            for c in base.chars() {
                if cut.len() + c.len_utf8() > room {
                    break;
                }
                cut.push(c);
            }
            let name = format!("{}{suffix}", cut.trim_end());
            // the list is finite, so some number is free
            if !taken(&name) {
                return name;
            }
            n += 1;
        }
    }
}

/// Creates a preset named after `base` ([`List::unique`]): the default identity preset, every key passing through, on
/// `layout`. Returns its name.
///
/// # Errors
/// `InvalidName` when `base` gives no name a preset can have, or `Store`.
pub fn create(store: &Store, list: &List, base: &str, layout: LayoutId) -> Result<String, Refusal> {
    let name = list.unique(base);
    store
        .save(&name, &Preset::new(layout))
        .map_err(Refusal::of)?;
    Ok(name)
}

/// Copies the preset `source`, as it is stored, to a preset named after `base` ([`List::unique`]). Returns its name.
///
/// # Errors
/// `NotFound`, `Unusable` for a preset the app cannot read, `InvalidName`, or `Store`.
pub fn duplicate(store: &Store, list: &List, source: &str, base: &str) -> Result<String, Refusal> {
    list.may_duplicate(source)?;
    let name = list.unique(base);
    match store.load(source).map_err(Refusal::of)? {
        Loaded::App(preset) => store.save(&name, &preset),
        Loaded::Text(text) => store.save_text(&name, &text),
    }
    .map_err(Refusal::of)?;
    Ok(name)
}

/// Renames `from` to `to`, which no other preset has.
///
/// # Errors
/// `Locked`, `NotFound`, `InvalidName`, `Taken`, or `Store`.
pub fn rename(store: &Store, list: &List, from: &str, to: &str) -> Result<(), Refusal> {
    list.may_rename(from)?;
    if from != to && list.get(to).is_some() {
        return Err(Refusal::Taken(to.to_owned()));
    }
    store.rename(from, to).map_err(Refusal::of)
}

/// Deletes `name`, which is neither the active preset nor the last one.
///
/// # Errors
/// `Locked`, `NotFound`, `Active`, `Last`, or `Store`.
pub fn delete(store: &Store, list: &List, name: &str) -> Result<(), Refusal> {
    list.may_delete(name)?;
    store.delete(name).map_err(Refusal::of)
}

#[cfg(test)]
mod tests;
