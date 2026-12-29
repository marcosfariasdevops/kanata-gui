//! The preset list (#23): the presets of the store with the two marks a frontend shows, and the rules of the list's
//! changes.
//!
//! The **active** preset is the one kanata runs, the name the app's state holds ([`Store::resolve_active`]); the
//! **selected** one is the one the window shows, which the session keeps and which is the active one until the user picks
//! another. Selecting does not change what kanata runs; switching runs it on trial. Names are unique across kinds (the store's
//! rule). A new preset is a copy of the default identity preset, or one of a template (#36); the active preset and the last
//! preset cannot be deleted.
//! While a change runs on trial (ADR 0012) the list is `locked`: nothing is selected, renamed or deleted, since Keep
//! saves the preset the change was made in and a revert puts the active one back by name.

use std::fs;
use std::path::Path;

use crate::fsutil;
use crate::kbd;
use crate::keys;
use crate::layout::{Layout, LayoutId};
use crate::preset::Preset;
use crate::store::{self, Kind, Loaded, MAX_NAME_BYTES, Status, Store};
use crate::templates::Template;
use crate::text::Message;
use crate::text_preset;
use crate::transfer::{self, Format, ImportError};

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

    /// What the list says under its name: what kind of preset it is, and that the window shows it.
    #[must_use]
    pub fn details(&self) -> Vec<Message> {
        let mut details = vec![match self.kind {
            Kind::App => Message::PresetKindApp,
            Kind::Text => Message::PresetKindText,
        }];
        if self.selected {
            details.push(Message::PresetShown);
        }
        details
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
    /// A keyboard with a preset of its own runs it, so it cannot be deleted (ADR 0029).
    RunsOnKeyboard(String),
    /// The app cannot read this preset, so it cannot be shown or copied.
    Unusable(String),
    /// The tray runs only the presets the user kept; this one never was.
    NotKept(String),
    /// A change runs on trial: Keep or Revert first.
    Locked,
    /// The shown preset has changes that are not applied: apply or discard them before another preset is run.
    Unapplied,
    /// The store failed; the system's own message.
    Store(String),
    /// The file to import is larger than a preset can be.
    ImportTooBig,
    /// The file to import was made by a newer app: its schema number.
    ImportTooNew(u64),
    /// The file to import is not a preset the app can use; why.
    ImportInvalid(String),
    /// The .kbd to import includes another file.
    ImportInclude,
    /// A text preset exports only as a .kbd.
    ExportKind(String),
    /// The file to write is in the store's own directory, where it would be taken for a preset.
    ExportInStore,
    /// The preset is not a text preset, so it has no text to edit.
    NotText(String),
    /// The text is larger than a text preset can be.
    TextTooBig,
    /// A template needs keys the imported keyboard does not have (#46): their kanata names.
    TemplateNeedsKeys(Vec<String>),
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
            Self::RunsOnKeyboard(name) => Message::PresetRunsOnKeyboard { name: name.clone() },
            Self::Unusable(name) => Message::PresetUnusable { name: name.clone() },
            Self::NotKept(name) => Message::PresetNotKept { name: name.clone() },
            Self::Locked => Message::PresetsLocked,
            Self::Unapplied => Message::ChangesUnapplied,
            Self::Store(detail) => Message::StoreFailed {
                detail: detail.clone(),
            },
            Self::ImportTooBig => Message::ImportTooBig,
            Self::ImportTooNew(found) => Message::ImportTooNew {
                found: found.to_string(),
            },
            Self::ImportInvalid(reason) => Message::ImportInvalid {
                reason: reason.clone(),
            },
            Self::ImportInclude => Message::ImportInclude,
            Self::ExportKind(name) => Message::ExportKind { name: name.clone() },
            Self::ExportInStore => Message::ExportInStore,
            Self::NotText(name) => Message::PresetNotText { name: name.clone() },
            Self::TextTooBig => Message::TextTooBig,
            Self::TemplateNeedsKeys(keys) => Message::GeometryTemplateKeys {
                keys: keys.join(", "),
            },
        }
    }

    fn of_import(e: ImportError) -> Self {
        match e {
            ImportError::TooBig => Self::ImportTooBig,
            ImportError::TooNew(found) => Self::ImportTooNew(found),
            ImportError::Invalid(why) => Self::ImportInvalid(why),
            ImportError::Include => Self::ImportInclude,
            ImportError::Io(detail) => Self::Store(detail),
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

    /// Whether `name` can be exported: it is there and the app can read it.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_export(&self, name: &str) -> Result<(), Refusal> {
        if self.found(name)?.status == Status::Readable {
            Ok(())
        } else {
            Err(Refusal::Unusable(name.to_owned()))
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

    /// The text preset `name` the app can read.
    fn text_item(&self, name: &str) -> Result<&Item, Refusal> {
        let item = self.found(name)?;
        if item.status != Status::Readable {
            Err(Refusal::Unusable(name.to_owned()))
        } else if item.kind == Kind::Text {
            Ok(item)
        } else {
            Err(Refusal::NotText(name.to_owned()))
        }
    }

    /// Whether the text of `name` can be opened: it is a text preset the app can read.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_open_text(&self, name: &str) -> Result<(), Refusal> {
        self.text_item(name).map(drop)
    }

    /// Whether the text preset `name` can be converted to an app preset (#47): it is a text preset the app can read. The
    /// list may be locked, since converting only adds a preset.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_convert(&self, name: &str) -> Result<(), Refusal> {
        self.text_item(name).map(drop)
    }

    /// Whether the text of `name` can be saved: it can be opened and the list is not locked, since a change on trial
    /// may be running it.
    ///
    /// # Errors
    /// The rule it breaks.
    pub fn may_save_text(&self, name: &str) -> Result<(), Refusal> {
        self.unlocked()?;
        self.may_open_text(name)
    }

    /// Whether the text of `name` can be run again, edited: it is the active preset, a text preset the app can read, and
    /// the list is not locked.
    ///
    /// # Errors
    /// The rule it breaks; a preset that is not the active one is `NotFound`, as it has nothing to run again.
    pub fn may_run_text(&self, name: &str) -> Result<(), Refusal> {
        self.may_save_text(name)?;
        if self.text_item(name)?.active {
            Ok(())
        } else {
            Err(Refusal::NotFound(name.to_owned()))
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

/// Creates a preset named after `base` ([`List::unique`]) from `template` (#36), on `layout`: the template's keys and
/// nothing else. Returns its name.
///
/// # Errors
/// `InvalidName` when `base` gives no name a preset can have, or `Store`.
pub fn create_from_template(
    store: &Store,
    list: &List,
    base: &str,
    layout: LayoutId,
    template: Template,
) -> Result<String, Refusal> {
    let name = list.unique(base);
    store
        .save(&name, &template.preset(layout))
        .map_err(Refusal::of)?;
    Ok(name)
}

/// Creates a preset named after `base` ([`List::unique`]) on an imported keyboard geometry (#46): the identity preset, or
/// `template`'s keys, with `geometry` in the preset. Returns its name.
///
/// # Errors
/// `InvalidName`, `Store`, or `TemplateNeedsKeys` naming the keys when the template needs keys the geometry does not have.
pub fn create_on_geometry(
    store: &Store,
    list: &List,
    base: &str,
    geometry: &Layout,
    template: Option<Template>,
) -> Result<String, Refusal> {
    let name = list.unique(base);
    let mut preset =
        template.map_or_else(|| Preset::new(LayoutId::Ansi), |t| t.preset(LayoutId::Ansi));
    preset.custom_layout = Some(geometry.clone());
    let mut missing: Vec<u16> = preset
        .layers
        .iter()
        .flat_map(|layer| layer.keys.keys().copied())
        .filter(|code| geometry.keys.iter().all(|k| k.code != *code))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if !missing.is_empty() {
        return Err(Refusal::TemplateNeedsKeys(
            missing
                .iter()
                .map(|code| {
                    keys::kanata_name(*code).map_or_else(|| code.to_string(), str::to_owned)
                })
                .collect(),
        ));
    }
    kbd::generate(&preset).map_err(|e| Refusal::Store(e.to_string()))?;
    store.save(&name, &preset).map_err(Refusal::of)?;
    Ok(name)
}

/// Creates a text preset named after `base` ([`List::unique`]), with [`text_preset::STARTER`]. Returns its name.
///
/// # Errors
/// `InvalidName` when `base` gives no name a preset can have, or `Store`.
pub fn create_text(store: &Store, list: &List, base: &str) -> Result<String, Refusal> {
    let name = list.unique(base);
    store
        .save_text(&name, text_preset::STARTER)
        .map_err(Refusal::of)?;
    Ok(name)
}

/// The text of the text preset `name`, as the editor opens it.
///
/// # Errors
/// `NotFound`, `Unusable` (also for a text larger than [`text_preset::MAX_BYTES`]), `NotText`, or `Store`.
pub fn open_text(store: &Store, list: &List, name: &str) -> Result<String, Refusal> {
    list.may_open_text(name)?;
    // the store reads no more than a text preset can hold: a larger file is one the app cannot read
    match store.load(name).map_err(Refusal::of)? {
        Loaded::Text(text) => Ok(text),
        Loaded::App(_) => Err(Refusal::NotText(name.to_owned())),
    }
}

/// Replaces the text of the text preset `name`, as it is: the text is not judged here, since `kanata --check` is, and a
/// draft that does not pass yet is the user's to keep.
///
/// # Errors
/// `Locked`, `NotFound`, `Unusable`, `NotText`, `TextTooBig`, or `Store`.
pub fn save_text(store: &Store, list: &List, name: &str, text: &str) -> Result<(), Refusal> {
    list.may_save_text(name)?;
    if text.len() > text_preset::MAX_BYTES {
        return Err(Refusal::TextTooBig);
    }
    store.save_text(name, text).map_err(Refusal::of)
}

/// Saves `preset`, the conversion of the text preset `source` (#47, ADR 0030), as a new app preset named after `source`
/// ([`List::unique`], so the first free suffix: the text preset stays as it was). Returns its name.
///
/// # Errors
/// `NotFound`, `Unusable`, `NotText` when `source` is not a text preset the app can read, `InvalidName`, or `Store`.
pub fn create_converted(
    store: &Store,
    list: &List,
    source: &str,
    preset: &Preset,
) -> Result<String, Refusal> {
    list.may_convert(source)?;
    let name = list.unique(source);
    store.save(&name, preset).map_err(Refusal::of)?;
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

/// What importing a file did (#30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Imported {
    /// The file is a preset of this name now.
    Done(String),
    /// The name the file would take is another preset's, and nothing was saved: ask for another, `suggested` being the
    /// first free one.
    Clash { name: String, suggested: String },
}

/// Imports the file at `path` as the preset `name`, or, with no name, as the file's own name ([`transfer::stem`], else
/// `fallback`), which another preset may have: then it is a [`Imported::Clash`] and nothing is saved. A name given and taken
/// is `Taken`. A `.kbd` is a text preset, checked as [`transfer::parse_kbd`] does (nothing runs it: a run is checked by
/// kanata first, #29); any other file is JSON, checked as [`transfer::parse`] does. The list may grow while a change runs on trial, as it does
/// for a new preset.
///
/// # Errors
/// `ImportTooBig`, `ImportTooNew`, `ImportInvalid`, `ImportInclude`, `InvalidName`, `Taken`, or `Store`.
pub fn import(
    store: &Store,
    list: &List,
    path: &Path,
    name: Option<&str>,
    fallback: &str,
) -> Result<Imported, Refusal> {
    let bytes = transfer::read(path).map_err(Refusal::of_import)?;
    let content = match Format::of(path) {
        Format::Kbd => Loaded::Text(transfer::parse_kbd(bytes).map_err(Refusal::of_import)?),
        Format::Json => Loaded::App(transfer::parse(&bytes).map_err(Refusal::of_import)?),
    };
    let name = match name {
        Some(name) if list.get(name).is_some() => return Err(Refusal::Taken(name.to_owned())),
        Some(name) => name.to_owned(),
        None => {
            let name = transfer::stem(path).unwrap_or_else(|| fallback.trim().to_owned());
            if list.get(&name).is_some() {
                let suggested = list.unique(&name);
                return Ok(Imported::Clash { name, suggested });
            }
            name
        }
    };
    // why: the store has no save that fails on an existing name, and does not lock (its module docs); the list was read just
    // before this, and the app is a single instance (#67)
    match &content {
        Loaded::App(preset) => store.save(&name, preset),
        Loaded::Text(text) => store.save_text(&name, text),
    }
    .map_err(Refusal::of)?;
    Ok(Imported::Done(name))
}

/// Writes the preset `name` to `dest`, as [`Format::of`] says: an app preset as JSON or as its generated .kbd, a text preset
/// as its .kbd. The file is the stored one, not the unsaved changes of the window. An existing file is replaced, whole or
/// not at all (a temp file beside it, renamed over it), and a symbolic link at `dest` is replaced and not followed. A
/// `dest` in the store's own directory is refused: the app would take it for a preset.
///
/// # Errors
/// `NotFound`, `InvalidName`, `Unusable` for a preset the app cannot read, `ExportKind` for a text preset to a JSON file,
/// `ExportInStore`, or `Store`.
pub fn export(store: &Store, name: &str, dest: &Path) -> Result<(), Refusal> {
    let failed = |e: &dyn std::fmt::Display| Refusal::Store(format!("{}: {e}", dest.display()));
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = fs::canonicalize(parent).map_err(|e| failed(&e))?;
    let presets = fs::canonicalize(store.presets_dir()).map_err(|e| failed(&e))?;
    if parent.starts_with(&presets) {
        return Err(Refusal::ExportInStore);
    }
    let bytes = match (store.load(name).map_err(Refusal::of)?, Format::of(dest)) {
        (Loaded::App(preset), Format::Json) => {
            transfer::to_json(&preset).map_err(|e| Refusal::Store(e.to_string()))?
        }
        (Loaded::App(preset), Format::Kbd) => kbd::generate(&preset)
            .map_err(|e| Refusal::Store(e.to_string()))?
            .into_bytes(),
        (Loaded::Text(text), Format::Kbd) => text.into_bytes(),
        (Loaded::Text(_), Format::Json) => return Err(Refusal::ExportKind(name.to_owned())),
    };
    // why: the parent is the canonical one, so a link in the directory part cannot lead into the store after the check
    let file = dest.file_name().ok_or_else(|| failed(&"no file name"))?;
    fsutil::write_replacing(&parent.join(file), &bytes).map_err(|e| failed(&e))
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
