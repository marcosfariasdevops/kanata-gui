//! The preset store: app presets (.json) and text presets (.kbd) under one root directory
//! (ADR 0004).
//!
//! The caller resolves `$XDG_CONFIG_HOME/kanata-gui` and passes it as the root; nothing here reads
//! the environment. Presets are files in `<root>/presets/`: `<name>.json` is an app preset and
//! `<name>.kbd` a text preset. Which preset is active is state, kept in `state.toml` (ADR 0010, [`crate::settings`]);
//! the store only helps to resolve it, see [`Store::resolve_active`].
//!
//! # Names
//! A name is a file stem: at most 200 bytes (so the temp and backup file names stay under
//! `NAME_MAX`), no leading or trailing whitespace, no leading dot, no `/`, `\`, NUL or other
//! control character, and no Unicode format (Cf) character such as a zero-width space or a
//! right-to-left override. No normalisation is done: two names are the same only if their bytes
//! are, and a name is shown as it was saved. Names are unique across kinds.
//!
//! # Concurrency
//! Checks such as "does this name exist" and the act that follows are not one atomic step, so two
//! processes writing the same store can race. The app runs as a single instance (#67); the store
//! does not lock.
//!
//! # Files
//! A text preset must be UTF-8: `list` marks one that is not [`Status::Invalid`] and `load` refuses
//! it. A preset file that is a symlink is followed, by `list`, `load` and `save` alike; a save
//! replaces the file the link points to and the link stays. File names that are not UTF-8 are
//! skipped by `list`.

use std::error::Error as StdError;
use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::fsutil;
use crate::layout::LayoutId;
use crate::preset::{Preset, SCHEMA};
use crate::text_preset;

/// The name of the preset created at first run.
pub const DEFAULT_NAME: &str = "default";
/// The longest name, in bytes.
pub const MAX_NAME_BYTES: usize = 200;

/// Which kind of preset a file is, told apart by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A JSON model the app generates .kbd text from.
    App,
    /// A hand-written .kbd, stored and edited as text.
    Text,
}

impl Kind {
    fn ext(self) -> &'static str {
        match self {
            Kind::App => "json",
            Kind::Text => "kbd",
        }
    }
}

/// Whether the app can use a preset file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Loads (after migration, for an older schema), or is a text preset.
    Readable,
    /// Written by a newer app (schema number given): refused, never overwritten.
    TooNew(u64),
    /// Not a preset this app can read; the reason is short and fit to show.
    Invalid(String),
}

/// One preset in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The file stem.
    pub name: String,
    /// The kind, from the extension.
    pub kind: Kind,
    /// Whether the file can be used.
    pub status: Status,
}

/// A loaded preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// An app preset, migrated to the current schema.
    App(Preset),
    /// The text of a text preset, byte for byte.
    Text(String),
}

/// Why a store call failed.
#[derive(Debug)]
pub enum Error {
    /// The name is not a safe file stem (see the module docs).
    InvalidName(String),
    /// No preset with that name.
    NotFound(String),
    /// A preset with that name exists as the other kind, or both kinds exist on disk; for a rename, any preset with the
    /// new name.
    NameTaken(String),
    /// The file's schema is newer than this app's; the app never writes it.
    TooNew {
        /// The preset's name.
        name: String,
        /// The schema number in the file.
        found: u64,
    },
    /// The file, or the preset to save, is not valid; `why` carries the parser's or the
    /// migration's message.
    Invalid {
        /// The preset's name.
        name: String,
        /// The reason.
        why: String,
    },
    /// An I/O error, including permission denied.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidName(n) => write!(f, "{n:?} is not a valid preset name"),
            Error::NotFound(n) => write!(f, "no preset named {n:?}"),
            Error::NameTaken(n) => {
                write!(
                    f,
                    "the name {n:?} is already used by another kind of preset"
                )
            }
            Error::TooNew { name, found } => write!(
                f,
                "preset {name:?} has schema {found}, newer than the {SCHEMA} this app reads"
            ),
            Error::Invalid { name, why } => write!(f, "preset {name:?} cannot be used: {why}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

/// A preset file that cannot be read, before it is tied to a name.
#[derive(Debug)]
enum Fail {
    Io(io::Error),
    TooNew(u64),
    Invalid(String),
}

impl Fail {
    fn into_error(self, name: &str) -> Error {
        match self {
            Fail::Io(e) => Error::Io(e),
            Fail::TooNew(found) => Error::TooNew {
                name: name.to_owned(),
                found,
            },
            Fail::Invalid(why) => Error::Invalid {
                name: name.to_owned(),
                why,
            },
        }
    }

    fn into_status(self) -> Status {
        match self {
            Fail::Io(e) => Status::Invalid(e.to_string()),
            Fail::TooNew(n) => Status::TooNew(n),
            Fail::Invalid(why) => Status::Invalid(why),
        }
    }
}

/// One migration step: takes a preset document at schema N and returns it at N+1 (the framework
/// sets `schema`), or the reason it cannot.
pub type Step = fn(Value) -> Result<Value, String>;

/// The steps from schema N to N+1, at index N-1. Changing the model in a way an old reader cannot read bumps `SCHEMA`
/// and appends a step here, in the same change.
const STEPS: &[Step] = &[
    v1_to_v2, v2_to_v3, v3_to_v4, v4_to_v5, v5_to_v6, v6_to_v7, v7_to_v8, v8_to_v9, v9_to_v10,
];

/// Schema 2 added the tap-hold action and the tap-hold timings (#33), which a document of schema 1 does not have and
/// needs nothing for: the bump only makes an older app call a file with a tap-hold too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v1_to_v2(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 3 added the one-shot action and the one-shot timeout (#34), which a document of schema 2 does not have and
/// needs nothing for: the bump only makes an older app call a file with a one-shot too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v2_to_v3(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 4 added the macro action (#35), which a document of schema 3 does not have and needs nothing for: the bump
/// only makes an older app call a file with a macro too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v3_to_v4(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 5 added the preset's `process-unmapped-keys` setting and its keyboards to leave alone (#31), which a document
/// of schema 4 does not have and needs nothing for (both default to off and empty): the bump only makes an older app
/// call a file that has them too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v4_to_v5(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 6 added the Unicode and the mouse actions and the preset's mouse timings (#41, #42), which a document of
/// schema 5 does not have and needs nothing for: the bump only makes an older app call a file that has them too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v5_to_v6(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 7 added the preset's other `defcfg` options and its raw list of them (#48), which a document of schema 6 does
/// not have and needs nothing for (all of them default to kanata's own behaviour): the bump only makes an older app
/// call a file that has them too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v6_to_v7(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 8 added the preset's own imported keyboard geometry, `custom_layout` (#46), which a document of schema 7 does not
/// have and needs nothing for: the bump only makes an older app call a file that has one too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v7_to_v8(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 9 added the opposite-hand tap-holds and a tap-hold's prior-idle time (#68), the tap-dance action and the
/// caps-word action (#71), which a document of schema 8 does not have and needs nothing for: the bump only makes an
/// older app call a file that has them too new.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v8_to_v9(v: Value) -> Result<Value, String> {
    Ok(v)
}

/// Schema 10 added the chords and their `chords-v2-min-idle` (#43), and the leader sequences with `sequence-timeout` and
/// `sequence-input-mode` (#70). Those options have a setting of their own now, so a raw entry of one (#48) moves to the
/// setting; a value the setting cannot hold stays raw, where the generator refuses it as it
/// refuses any raw entry of an option with a setting of its own.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a migration step returns a result"
)]
fn v9_to_v10(mut v: Value) -> Result<Value, String> {
    let mut moved: Vec<(&'static str, Value)> = Vec::new();
    if let Some(raw) = v.pointer_mut("/defcfg/raw").and_then(Value::as_array_mut) {
        raw.retain(|entry| {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let value = entry
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            moved_setting(name, value.trim()).is_none_or(|setting| {
                moved.push(setting);
                false
            })
        });
    }
    if let Some(object) = v.as_object_mut() {
        for (field, value) in moved {
            object.insert(field.to_owned(), value);
        }
    }
    Ok(v)
}

/// The preset's field and value of a raw `defcfg` option that has a setting of its own since schema 10, when the setting
/// can hold the value.
fn moved_setting(name: &str, value: &str) -> Option<(&'static str, Value)> {
    match name {
        "chords-v2-min-idle" => value
            .parse::<u16>()
            .ok()
            .filter(|ms| *ms >= crate::preset::CHORDS_MIN_IDLE)
            .map(|ms| ("chords_min_idle", Value::from(ms))),
        "sequence-timeout" => value
            .parse::<u16>()
            .ok()
            .filter(|ms| *ms > 0)
            .map(|ms| ("sequence_timeout", Value::from(ms))),
        "sequence-input-mode" => crate::preset::SequenceInputMode::from_kanata_name(value)
            .map(|mode| ("sequence_input_mode", Value::from(mode.kanata_name()))),
        _ => None,
    }
}

/// Unicode format (Cf) characters, as of Unicode 16, by hand: the standard library has no
/// category lookup and the project takes no new crates.
const FORMAT_CHARS: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

fn is_format_char(c: char) -> bool {
    let c = u32::from(c);
    FORMAT_CHARS.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))
}

/// Checks a name is a safe file stem; see the module docs for the rules.
///
/// # Errors
/// `Error::InvalidName` when it breaks one of them.
pub fn check_name(name: &str) -> Result<(), Error> {
    let bad = name.is_empty()
        || name.len() > MAX_NAME_BYTES
        || name.trim() != name
        || name.starts_with('.')
        || name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control() || is_format_char(c));
    if bad {
        Err(Error::InvalidName(name.to_owned()))
    } else {
        Ok(())
    }
}

/// Reads the schema number of a preset document.
fn schema_of(v: &Value) -> Option<u64> {
    v.get("schema")?.as_u64().filter(|n| *n >= 1)
}

/// Brings a document up to `current` with `steps` (step N is at index N-1). Documents without
/// an integer `schema` are invalid; newer ones are refused with the number found.
fn migrate_with(mut v: Value, steps: &[Step], current: u64) -> Result<Value, Fail> {
    let found = schema_of(&v).ok_or_else(|| {
        Fail::Invalid("the file has no integer \"schema\" of 1 or more".to_owned())
    })?;
    if found > current {
        return Err(Fail::TooNew(found));
    }
    for n in found..current {
        let step = usize::try_from(n - 1)
            .ok()
            .and_then(|i| steps.get(i))
            .ok_or_else(|| Fail::Invalid(format!("no migration from schema {n}")))?;
        v = step(v).map_err(|e| Fail::Invalid(format!("migration from schema {n} failed: {e}")))?;
        v["schema"] = Value::from(n + 1);
    }
    Ok(v)
}

/// Parses the bytes of an app preset file named `name` and migrates them to the current schema, as [`Store::load`]
/// does with the file: the input the fuzz target `preset` (`fuzz/fuzz_targets`) feeds it.
///
/// # Errors
/// `TooNew` for a newer schema, `Invalid` with the parser's or migration's message.
pub fn parse_app(name: &str, bytes: &[u8]) -> Result<Preset, Error> {
    parse_app_with(bytes, STEPS, u64::from(SCHEMA)).map_err(|f| f.into_error(name))
}

/// Reads an app preset file and migrates it to `current`.
fn read_app(path: &Path, steps: &[Step], current: u64) -> Result<Preset, Fail> {
    let bytes = fs::read(path).map_err(Fail::Io)?;
    parse_app_with(&bytes, steps, current)
}

/// Parses an app preset's bytes and migrates them to `current`.
fn parse_app_with(bytes: &[u8], steps: &[Step], current: u64) -> Result<Preset, Fail> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| Fail::Invalid(e.to_string()))?;
    let v = migrate_with(v, steps, current)?;
    let preset: Preset = serde_json::from_value(v).map_err(|e| Fail::Invalid(e.to_string()))?;
    // why: a layout the preset carries (#46) is held to the checks of every layout, since the file may have been edited by hand
    if let Some(layout) = &preset.custom_layout {
        layout.validate().map_err(|e| {
            Fail::Invalid(format!("the preset's keyboard layout is not valid: {e}"))
        })?;
    }
    Ok(preset)
}

/// Reads a text preset through the open file, at most [`text_preset::MAX_BYTES`] of it: a file larger than that is not
/// read whole, so a text preset the user did not write cannot fill the memory of a list, an editor or a switch.
fn read_text(path: &Path) -> Result<String, Fail> {
    let file = fs::File::open(path).map_err(Fail::Io)?;
    if !file.metadata().map_err(Fail::Io)?.is_file() {
        return Err(Fail::Invalid("it is not a file".to_owned()));
    }
    let limit = u64::try_from(text_preset::MAX_BYTES).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(Fail::Io)?;
    if bytes.len() > text_preset::MAX_BYTES {
        return Err(Fail::Invalid("the text is too large".to_owned()));
    }
    String::from_utf8(bytes).map_err(|_| Fail::Invalid("not valid UTF-8".to_owned()))
}

/// The preset store over one root directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Opens the store at `root`: creates it and `presets/` with mode 0700 (tightening ones that
    /// are wider) and removes temp files a crashed write left behind (see
    /// [`fsutil::remove_stale_tmp`]). Does not create any preset; see `ensure_default`.
    ///
    /// # Errors
    /// I/O errors from creating the directories or cleaning up.
    pub fn open(root: &Path) -> Result<Store, Error> {
        Store::open_with(root, Path::new("/proc"), fsutil::STALE_AGE)
    }

    /// `open` with the process table and the minimum temp file age as values, for tests.
    ///
    /// # Errors
    /// As `open`.
    pub fn open_with(
        root: &Path,
        proc_root: &Path,
        min_age: std::time::Duration,
    ) -> Result<Store, Error> {
        let store = Store {
            root: root.to_owned(),
        };
        fsutil::ensure_private_dir(&store.root)?;
        fsutil::ensure_private_dir(&store.presets())?;
        fsutil::remove_stale_tmp(&store.presets(), proc_root, min_age)?;
        Ok(store)
    }

    fn presets(&self) -> PathBuf {
        self.root.join("presets")
    }

    /// The directory the preset files are in.
    #[must_use]
    pub fn presets_dir(&self) -> PathBuf {
        self.presets()
    }

    fn path(&self, name: &str, kind: Kind) -> PathBuf {
        self.presets().join(format!("{name}.{}", kind.ext()))
    }

    /// The preset's file, or why there is none. Symlinks are followed.
    fn find(&self, name: &str) -> Result<(Kind, PathBuf), Error> {
        check_name(name)?;
        let is_file = |p: &Path| fs::metadata(p).is_ok_and(|m| m.is_file());
        let app = self.path(name, Kind::App);
        let text = self.path(name, Kind::Text);
        match (is_file(&app), is_file(&text)) {
            (true, false) => Ok((Kind::App, app)),
            (false, true) => Ok((Kind::Text, text)),
            (true, true) => Err(Error::NameTaken(name.to_owned())),
            (false, false) => Err(Error::NotFound(name.to_owned())),
        }
    }

    /// Every preset, sorted by name without regard to case (bytes break ties). Dot files, other
    /// extensions, names that are not valid and file names that are not UTF-8 are skipped.
    /// A preset file that cannot be read is listed with the reason in its [`Status`].
    ///
    /// # Errors
    /// I/O errors from reading the directory.
    pub fn list(&self) -> Result<Vec<Entry>, Error> {
        let mut out = Vec::new();
        for e in fs::read_dir(self.presets())? {
            let e = e?;
            let Ok(file) = e.file_name().into_string() else {
                continue;
            };
            let Some((name, ext)) = file.rsplit_once('.') else {
                continue;
            };
            let kind = match ext {
                "json" => Kind::App,
                "kbd" => Kind::Text,
                _ => continue,
            };
            if check_name(name).is_err() || !fs::metadata(e.path()).is_ok_and(|m| m.is_file()) {
                continue;
            }
            let read = match kind {
                Kind::Text => read_text(&e.path()).map(drop),
                Kind::App => read_app(&e.path(), STEPS, u64::from(SCHEMA)).map(drop),
            };
            let status = read.map_or_else(Fail::into_status, |()| Status::Readable);
            out.push(Entry {
                name: name.to_owned(),
                kind,
                status,
            });
        }
        out.sort_by(|a, b| {
            (a.name.to_lowercase(), &a.name, a.kind.ext()).cmp(&(
                b.name.to_lowercase(),
                &b.name,
                b.kind.ext(),
            ))
        });
        Ok(out)
    }

    /// Loads a preset; an app preset of an older schema is migrated in memory (the file is not
    /// rewritten until the next `save`).
    ///
    /// # Errors
    /// `NotFound`, `TooNew` for a newer schema, `Invalid` with the parser's or migration's
    /// message, or `Io`.
    pub fn load(&self, name: &str) -> Result<Loaded, Error> {
        self.load_with(name, STEPS, u64::from(SCHEMA))
    }

    fn load_with(&self, name: &str, steps: &[Step], current: u64) -> Result<Loaded, Error> {
        let (kind, path) = self.find(name)?;
        match kind {
            Kind::Text => read_text(&path).map(Loaded::Text),
            Kind::App => read_app(&path, steps, current).map(Loaded::App),
        }
        .map_err(|f| f.into_error(name))
    }

    /// Saves an app preset atomically. The first save over a file of an older schema keeps that
    /// file as `<name>.json.bak`. A file of a newer schema is never overwritten, and neither is
    /// one that is not a valid preset (not JSON, or no integer `schema`): that is `Invalid`; use
    /// [`Store::save_over_invalid`] to replace it on purpose.
    ///
    /// # Errors
    /// `NameTaken` if `name` is a text preset, `TooNew` or `Invalid` as above, `Invalid` if
    /// the preset's own schema is not the current one, or `Io`.
    pub fn save(&self, name: &str, preset: &Preset) -> Result<(), Error> {
        self.save_with(name, preset, u64::from(SCHEMA), false)
    }

    /// Like `save`, but a file that is not a valid preset is replaced after its bytes are kept as
    /// `<name>.json.bak` (if that file does not exist yet). A newer schema is still refused.
    ///
    /// # Errors
    /// As `save`, except that an invalid existing file is not an error.
    pub fn save_over_invalid(&self, name: &str, preset: &Preset) -> Result<(), Error> {
        self.save_with(name, preset, u64::from(SCHEMA), true)
    }

    fn save_with(
        &self,
        name: &str,
        preset: &Preset,
        current: u64,
        overwrite_invalid: bool,
    ) -> Result<(), Error> {
        check_name(name)?;
        if u64::from(preset.schema) != current {
            return Err(Error::Invalid {
                name: name.to_owned(),
                why: format!("the preset has schema {}, not {current}", preset.schema),
            });
        }
        // Check-then-act: see the module docs on concurrency.
        if fs::metadata(self.path(name, Kind::Text)).is_ok() {
            return Err(Error::NameTaken(name.to_owned()));
        }
        self.guard_existing(name, current, overwrite_invalid)?;
        let json = serde_json::to_vec_pretty(preset).map_err(|e| Error::Invalid {
            name: name.to_owned(),
            why: e.to_string(),
        })?;
        fsutil::write_atomic(&self.path(name, Kind::App), &json)?;
        Ok(())
    }

    /// Before a save: refuses to overwrite a file newer than `current`, keeps one older than it as
    /// `<name>.json.bak` (once), and refuses one that is not a valid preset unless asked.
    fn guard_existing(
        &self,
        name: &str,
        current: u64,
        overwrite_invalid: bool,
    ) -> Result<(), Error> {
        let path = self.path(name, Kind::App);
        let old = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let bak = path.with_extension("json.bak");
        let keep_bak = || -> Result<(), Error> {
            if fs::symlink_metadata(&bak).is_err() {
                fsutil::write_atomic(&bak, &old)?;
            }
            Ok(())
        };
        match serde_json::from_slice::<Value>(&old)
            .ok()
            .as_ref()
            .and_then(schema_of)
        {
            Some(n) if n > current => Err(Error::TooNew {
                name: name.to_owned(),
                found: n,
            }),
            Some(n) if n < current => keep_bak(),
            Some(_) => Ok(()),
            None if overwrite_invalid => keep_bak(),
            None => Err(Error::Invalid {
                name: name.to_owned(),
                why: "the existing file is not a valid preset; not overwriting it".to_owned(),
            }),
        }
    }

    /// Saves a text preset (.kbd) atomically, byte for byte.
    ///
    /// # Errors
    /// `NameTaken` if `name` is an app preset, or `Io`.
    pub fn save_text(&self, name: &str, text: &str) -> Result<(), Error> {
        check_name(name)?;
        if fs::metadata(self.path(name, Kind::App)).is_ok() {
            return Err(Error::NameTaken(name.to_owned()));
        }
        fsutil::write_atomic(&self.path(name, Kind::Text), text.as_bytes())?;
        Ok(())
    }

    /// Deletes a preset, and the backup an older schema's save left beside it (`<name>.json.bak`).
    ///
    /// # Errors
    /// `InvalidName`, `NotFound`, `NameTaken` when both kinds exist on disk, or `Io`.
    pub fn delete(&self, name: &str) -> Result<(), Error> {
        let (_, path) = self.find(name)?;
        fs::remove_file(&path)?;
        match fs::remove_file(self.path(name, Kind::App).with_extension("json.bak")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Renames a preset, with its backup when it has one and `to` has none (a backup that cannot be moved stays under
    /// the old name). A preset of either kind named `to` is never replaced.
    ///
    /// # Errors
    /// `InvalidName` for either name, `NotFound`, `NameTaken` when `to` is taken (or both kinds of `from` exist on
    /// disk), or `Io`.
    pub fn rename(&self, from: &str, to: &str) -> Result<(), Error> {
        check_name(to)?;
        let (kind, path) = self.find(from)?;
        if from == to {
            return Ok(());
        }
        // Check-then-act: see the module docs on concurrency.
        let taken = [Kind::App, Kind::Text]
            .iter()
            .any(|k| fs::symlink_metadata(self.path(to, *k)).is_ok());
        if taken {
            return Err(Error::NameTaken(to.to_owned()));
        }
        fs::rename(&path, self.path(to, kind))?;
        let (bak, new_bak) = (
            self.path(from, Kind::App).with_extension("json.bak"),
            self.path(to, Kind::App).with_extension("json.bak"),
        );
        if fs::symlink_metadata(&bak).is_ok() && fs::symlink_metadata(&new_bak).is_err() {
            // why: the preset is renamed already; a backup left under the old name is still a backup, and failing here
            // would report a rename that happened as one that did not
            fs::rename(bak, new_bak).ok();
        }
        Ok(())
    }

    /// Resolves the active preset from the name the app's state holds: `wanted` if a readable
    /// preset has that name, otherwise `DEFAULT_NAME` if that one is readable, otherwise the first
    /// readable preset by name, otherwise `None`. Pure: it writes nothing, so a dangling name
    /// is the caller's to correct.
    ///
    /// # Errors
    /// I/O errors from listing.
    pub fn resolve_active(&self, wanted: Option<&str>) -> Result<Option<String>, Error> {
        let usable: Vec<String> = self
            .list()?
            .into_iter()
            .filter(|e| e.status == Status::Readable && self.find(&e.name).is_ok())
            .map(|e| e.name)
            .collect();
        let pick = |n: &str| usable.iter().find(|u| *u == n).cloned();
        Ok(wanted
            .and_then(pick)
            .or_else(|| pick(DEFAULT_NAME))
            .or_else(|| usable.first().cloned()))
    }

    /// On a store with no presets, creates the identity preset `DEFAULT_NAME` (one empty base
    /// layer, so every key passes through, on `layout`) and returns its name. A store with any
    /// preset, readable or not, is left alone and gives `None`.
    ///
    /// # Errors
    /// I/O errors.
    pub fn ensure_default(&self, layout: LayoutId) -> Result<Option<String>, Error> {
        if !self.list()?.is_empty() {
            return Ok(None);
        }
        self.save(DEFAULT_NAME, &Preset::new(layout))?;
        Ok(Some(DEFAULT_NAME.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil::testutil::TempDir;
    use crate::preset::Action;
    use serde_json::json;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::Duration;

    fn open(d: &TempDir) -> Store {
        Store::open(&d.path().join("kanata-gui")).unwrap()
    }

    fn sample() -> Preset {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(30, Action::Key { code: 31 });
        p
    }

    fn write_file(s: &Store, name: &str, kind: Kind, body: &str) {
        fs::write(s.path(name, kind), body).unwrap();
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn delete_removes_the_preset_and_its_backup() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        fs::write(s.path("a", Kind::App).with_extension("json.bak"), "{}").unwrap();
        s.save_text("t", "(defsrc)").unwrap();
        s.delete("a").unwrap();
        s.delete("t").unwrap();
        assert_eq!(s.list().unwrap(), []);
        assert!(fs::read_dir(s.presets()).unwrap().next().is_none());
        assert!(matches!(s.delete("a"), Err(Error::NotFound(_))));
    }

    #[test]
    fn rename_moves_the_preset_and_never_replaces_another() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        fs::write(s.path("a", Kind::App).with_extension("json.bak"), "{}").unwrap();
        s.save_text("t", "(defsrc)").unwrap();
        assert!(matches!(s.rename("a", "t"), Err(Error::NameTaken(_))));
        assert!(matches!(s.rename("a", "x/y"), Err(Error::InvalidName(_))));
        assert!(matches!(s.rename("nope", "b"), Err(Error::NotFound(_))));
        s.rename("a", "a").unwrap();
        s.rename("a", "b").unwrap();
        s.rename("t", "u").unwrap();
        assert_eq!(s.load("b").unwrap(), Loaded::App(sample()));
        assert_eq!(s.load("u").unwrap(), Loaded::Text("(defsrc)".to_owned()));
        assert!(s.path("b", Kind::App).with_extension("json.bak").exists());
        let names: Vec<String> = s.list().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["b", "u"]);
    }

    #[test]
    fn save_then_load_round_trips() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("work", &sample()).unwrap();
        assert_eq!(s.load("work").unwrap(), Loaded::App(sample()));
        assert_eq!(
            s.list().unwrap(),
            [Entry {
                name: "work".into(),
                kind: Kind::App,
                status: Status::Readable
            }]
        );
    }

    #[test]
    fn text_presets_round_trip_byte_for_byte() {
        let d = TempDir::new();
        let s = open(&d);
        let text = "(defsrc a)\r\n(deflayer base b) ;; é\n";
        s.save_text("mine", text).unwrap();
        assert_eq!(s.load("mine").unwrap(), Loaded::Text(text.to_owned()));
        assert!(matches!(
            s.save("mine", &sample()),
            Err(Error::NameTaken(_))
        ));
        s.save("app", &sample()).unwrap();
        assert!(matches!(s.save_text("app", "x"), Err(Error::NameTaken(_))));
    }

    #[test]
    fn a_text_preset_that_is_not_utf8_is_invalid() {
        let d = TempDir::new();
        let s = open(&d);
        fs::write(s.path("bin", Kind::Text), [0xff, 0xfe, b'a']).unwrap();
        assert!(matches!(&s.list().unwrap()[0].status, Status::Invalid(w) if w.contains("UTF-8")));
        assert!(matches!(s.load("bin"), Err(Error::Invalid { .. })));
    }

    #[test]
    fn dirs_and_files_are_private_and_wider_dirs_are_tightened() {
        let d = TempDir::new();
        let root = d.path().join("kanata-gui");
        fs::create_dir_all(root.join("presets")).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(root.join("presets"), fs::Permissions::from_mode(0o777)).unwrap();
        let s = Store::open(&root).unwrap();
        s.save("a", &sample()).unwrap();
        assert_eq!(mode(&root), 0o700);
        assert_eq!(mode(&s.presets()), 0o700);
        assert_eq!(mode(&s.path("a", Kind::App)), 0o600);
    }

    #[test]
    fn a_crashed_write_leaves_no_visible_partial_file_and_open_cleans_it() {
        let d = TempDir::new();
        let proc = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        let tmp = s.presets().join(".a.json.9.0.tmp");
        let user = s.presets().join(".keep.tmp");
        fs::write(&tmp, "{\"schema\":").unwrap();
        fs::write(&user, "mine").unwrap();
        assert_eq!(s.list().unwrap().len(), 1);
        assert_eq!(s.load("a").unwrap(), Loaded::App(sample()));
        // pid 9 is alive: left alone
        fs::create_dir(proc.path().join("9")).unwrap();
        Store::open_with(&s.root, proc.path(), Duration::ZERO).unwrap();
        assert!(tmp.exists());
        fs::remove_dir(proc.path().join("9")).unwrap();
        let s = Store::open_with(&s.root, proc.path(), Duration::ZERO).unwrap();
        assert!(!tmp.exists());
        assert!(user.exists());
        assert_eq!(s.load("a").unwrap(), Loaded::App(sample()));
    }

    #[test]
    fn empty_store_gets_the_identity_default_once() {
        let d = TempDir::new();
        let s = open(&d);
        assert_eq!(s.resolve_active(None).unwrap(), None);
        assert_eq!(
            s.ensure_default(LayoutId::Abnt2).unwrap().as_deref(),
            Some(DEFAULT_NAME)
        );
        let Loaded::App(p) = s.load(DEFAULT_NAME).unwrap() else {
            panic!("not an app preset")
        };
        assert_eq!(p, Preset::new(LayoutId::Abnt2));
        assert_eq!(p.layers.len(), 1);
        assert!(p.layers[0].keys.is_empty());
        s.save("other", &sample()).unwrap();
        assert_eq!(s.ensure_default(LayoutId::Ansi).unwrap(), None);
        assert_eq!(s.list().unwrap().len(), 2);
    }

    #[test]
    fn unknown_schema_is_refused_and_the_file_untouched() {
        let d = TempDir::new();
        let s = open(&d);
        let file = s.path("new", Kind::App);
        let text = r#"{"schema":99,"layout":"ansi","layers":[],"future":true}"#;
        fs::write(&file, text).unwrap();
        assert!(matches!(
            s.load("new"),
            Err(Error::TooNew { found: 99, .. })
        ));
        assert!(matches!(
            s.save("new", &sample()),
            Err(Error::TooNew { found: 99, .. })
        ));
        assert!(matches!(
            s.save_over_invalid("new", &sample()),
            Err(Error::TooNew { found: 99, .. })
        ));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(s.list().unwrap()[0].status, Status::TooNew(99));
        assert_eq!(s.ensure_default(LayoutId::Ansi).unwrap(), None);
    }

    #[test]
    fn invalid_files_are_reported_with_the_reason() {
        let d = TempDir::new();
        let s = open(&d);
        for (n, body) in [
            ("a", "nope"),
            ("b", r#"{"layout":"ansi"}"#),
            ("c", r#"{"schema":"1"}"#),
            ("d", r#"{"schema":0}"#),
            ("e", r#"{"schema":1,"layout":"qwerty","layers":[]}"#),
        ] {
            write_file(&s, n, Kind::App, body);
            let Err(Error::Invalid { why, .. }) = s.load(n) else {
                panic!("{n}")
            };
            assert!(!why.is_empty(), "{n}");
        }
        let entries = s.list().unwrap();
        assert!(
            entries
                .iter()
                .all(|e| matches!(&e.status, Status::Invalid(w) if !w.is_empty()))
        );
        assert!(matches!(&entries[4].status, Status::Invalid(w) if w.contains("qwerty")));
    }

    #[test]
    fn an_unreadable_file_is_an_io_error() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        let f = s.path("a", Kind::App);
        fs::set_permissions(&f, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&f).is_ok() {
            return; // running as root: permissions do not apply
        }
        let Err(e @ Error::Io(_)) = s.load("a") else {
            panic!("expected Io")
        };
        assert!(StdError::source(&e).is_some());
        assert!(matches!(s.save("a", &sample()), Err(Error::Io(_))));
        assert!(matches!(&s.list().unwrap()[0].status, Status::Invalid(_)));
    }

    #[test]
    fn an_existing_invalid_file_is_not_overwritten_unless_asked() {
        let d = TempDir::new();
        let s = open(&d);
        let f = s.path("a", Kind::App);
        for body in ["hand edited, not json", r#"{"layout":"ansi"}"#] {
            fs::write(&f, body).unwrap();
            assert!(matches!(s.save("a", &sample()), Err(Error::Invalid { .. })));
            assert_eq!(fs::read_to_string(&f).unwrap(), body);
        }
        fs::write(&f, "hand edited, not json").unwrap();
        s.save_over_invalid("a", &sample()).unwrap();
        assert_eq!(s.load("a").unwrap(), Loaded::App(sample()));
        let bak = s.presets().join("a.json.bak");
        assert_eq!(fs::read_to_string(&bak).unwrap(), "hand edited, not json");
    }

    #[test]
    fn resolve_active_prefers_wanted_then_default_then_first() {
        let d = TempDir::new();
        let s = open(&d);
        s.ensure_default(LayoutId::Ansi).unwrap();
        s.save("work", &sample()).unwrap();
        assert_eq!(
            s.resolve_active(Some("work")).unwrap().as_deref(),
            Some("work")
        );
        assert_eq!(
            s.resolve_active(Some("gone")).unwrap().as_deref(),
            Some(DEFAULT_NAME)
        );
        assert_eq!(
            s.resolve_active(None).unwrap().as_deref(),
            Some(DEFAULT_NAME)
        );
        // an unreadable wanted preset is not used
        write_file(&s, "bad", Kind::App, "x");
        assert_eq!(
            s.resolve_active(Some("bad")).unwrap().as_deref(),
            Some(DEFAULT_NAME)
        );
        fs::remove_file(s.path(DEFAULT_NAME, Kind::App)).unwrap();
        s.save("Zed", &sample()).unwrap();
        s.save("abe", &sample()).unwrap();
        assert_eq!(
            s.resolve_active(Some("gone")).unwrap().as_deref(),
            Some("abe")
        );
        // it wrote nothing
        assert_eq!(s.list().unwrap().len(), 4);
    }

    #[test]
    fn unsafe_names_are_refused() {
        let d = TempDir::new();
        let s = open(&d);
        let long = "x".repeat(201);
        let wide = "é".repeat(101); // 202 bytes, 101 characters
        for n in [
            "",
            ".hidden",
            "..",
            "a/b",
            "../x",
            "a\\b",
            "a\0b",
            "a\nb",
            " a",
            "a ",
            "  ",
            "\u{a0}",
            "a\u{200b}b",
            "\u{202e}gnp",
            "a\u{feff}",
            "\u{ad}",
            long.as_str(),
            wide.as_str(),
        ] {
            assert!(matches!(check_name(n), Err(Error::InvalidName(_))), "{n:?}");
            assert!(matches!(s.save(n, &sample()), Err(Error::InvalidName(_))));
            assert!(matches!(s.save_text(n, ""), Err(Error::InvalidName(_))));
            assert!(matches!(s.load(n), Err(Error::InvalidName(_))));
        }
        let ok_wide = "é".repeat(100); // 200 bytes
        for n in [
            "work",
            "my layout",
            "é-ü",
            "a.b",
            "日本語",
            "x".repeat(200).as_str(),
            ok_wide.as_str(),
        ] {
            check_name(n).unwrap();
        }
    }

    #[test]
    fn the_longest_name_still_fits_a_file_name_with_its_temp_and_backup() {
        let d = TempDir::new();
        let s = open(&d);
        let name = "é".repeat(100);
        s.save(&name, &sample()).unwrap();
        s.guard_existing(&name, u64::from(SCHEMA) + 1, false)
            .unwrap(); // a file of an older schema: writes the longest, the .json.bak
        let bak = s.presets().join(format!("{name}.json.bak"));
        assert!(bak.exists());
        assert_eq!(s.load(&name).unwrap(), Loaded::App(sample()));
    }

    #[test]
    fn listing_ignores_foreign_files_sorts_without_case_and_skips_non_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let d = TempDir::new();
        let s = open(&d);
        s.save("b", &sample()).unwrap();
        s.save("B", &sample()).unwrap();
        s.save_text("a", "(defsrc)").unwrap();
        s.save("C", &sample()).unwrap();
        for f in [".hidden.json", "c.json.bak", "notes.txt", "noext"] {
            fs::write(s.presets().join(f), "{}").unwrap();
        }
        fs::write(
            s.presets()
                .join(std::ffi::OsStr::from_bytes(b"bad\xff.json")),
            "{}",
        )
        .unwrap();
        fs::create_dir(s.presets().join("dir.json")).unwrap();
        let got: Vec<_> = s.list().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(got, ["a", "B", "b", "C"]);
    }

    #[test]
    fn symlinked_presets_are_followed_by_list_load_and_save() {
        let d = TempDir::new();
        let s = open(&d);
        let outside = d.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(
            outside.join("real.json"),
            serde_json::to_vec(&sample()).unwrap(),
        )
        .unwrap();
        symlink(outside.join("real.json"), s.path("link", Kind::App)).unwrap();
        symlink(outside.join("nowhere.json"), s.path("dangling", Kind::App)).unwrap();
        let got: Vec<_> = s.list().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(got, ["link"]);
        assert_eq!(s.load("link").unwrap(), Loaded::App(sample()));
        assert!(matches!(s.load("dangling"), Err(Error::NotFound(_))));
        let mut changed = sample();
        changed.layers[0].name = "changed".into();
        s.save("link", &changed).unwrap();
        assert!(
            fs::symlink_metadata(s.path("link", Kind::App))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(s.load("link").unwrap(), Loaded::App(changed));
        let direct: Preset =
            serde_json::from_slice(&fs::read(outside.join("real.json")).unwrap()).unwrap();
        assert_eq!(direct.layers[0].name, "changed");
    }

    #[test]
    fn the_same_name_in_both_kinds_on_disk_is_ambiguous() {
        let d = TempDir::new();
        let s = open(&d);
        write_file(&s, "x", Kind::Text, "");
        s.save("x", &sample()).unwrap_err();
        fs::remove_file(s.path("x", Kind::Text)).unwrap();
        s.save("x", &sample()).unwrap();
        write_file(&s, "x", Kind::Text, "");
        assert!(matches!(s.load("x"), Err(Error::NameTaken(_))));
        assert_eq!(s.resolve_active(Some("x")).unwrap(), None);
    }

    // Migration with a synthetic chain: step 1 renames "old" to "layout". The fixtures hold a
    // document of each version.
    const V1: &str = include_str!("../tests/fixtures/presets/synthetic-v1.json");
    const V2: &str = include_str!("../tests/fixtures/presets/synthetic-v2.json");

    fn v1_to_v2(mut v: Value) -> Result<Value, String> {
        let old = v
            .as_object_mut()
            .and_then(|o| o.remove("old"))
            .ok_or("no old field")?;
        v["layout"] = old;
        Ok(v)
    }

    fn v2_to_v3(mut v: Value) -> Result<Value, String> {
        v.as_object_mut()
            .ok_or("not an object")?
            .insert("extra".into(), json!(true));
        Ok(v)
    }

    #[test]
    fn migration_runs_the_chain_in_order() {
        let steps: &[Step] = &[v1_to_v2, v2_to_v3];
        let want = json!({"schema":3,"layout":"iso","layers":[{"id":0,"name":"base","keys":{}}],"extra":true});
        let v1: Value = serde_json::from_str(V1).unwrap();
        let v2: Value = serde_json::from_str(V2).unwrap();
        assert_eq!(migrate_with(v1, steps, 3).unwrap(), want);
        assert_eq!(migrate_with(v2.clone(), steps, 3).unwrap(), want);
        assert_eq!(migrate_with(want.clone(), steps, 3).unwrap(), want);
        assert_eq!(migrate_with(v2.clone(), &steps[..1], 2).unwrap(), v2);
    }

    #[test]
    fn migration_refuses_newer_missing_and_failing() {
        let steps: &[Step] = &[v1_to_v2];
        let fail = |v: Value, steps: &[Step]| migrate_with(v, steps, 2).err().unwrap();
        assert!(matches!(fail(json!({"schema":3}), steps), Fail::TooNew(3)));
        assert!(matches!(fail(json!({}), steps), Fail::Invalid(_)));
        assert!(matches!(
            fail(json!({"schema":1.5}), steps),
            Fail::Invalid(_)
        ));
        let Fail::Invalid(why) = fail(json!({"schema":1}), steps) else {
            panic!()
        };
        assert!(why.contains("no old field"), "{why}");
        let Fail::Invalid(why) = fail(json!({"schema":1,"old":"x"}), &[]) else {
            panic!()
        };
        assert!(why.contains("no migration"), "{why}");
    }

    #[test]
    fn the_real_chain_reaches_the_current_schema() {
        assert_eq!(STEPS.len() + 1, SCHEMA as usize);
    }

    /// A preset of schema 1 (before the tap-hold) and one of schema 2, 3 or 4 migrate to the current schema with
    /// everything they had, one of schema 4 with a macro reads as it is, and one of schema 5 holds its settings; a
    /// schema this app does not know is too new, never invalid.
    #[test]
    fn real_presets_of_each_schema_read_and_a_newer_one_is_too_new() {
        let v1 = parse_app(
            "v1",
            include_bytes!("../tests/fixtures/presets/app-v1.json"),
        )
        .unwrap();
        assert_eq!(v1.schema, SCHEMA);
        assert_eq!(v1.layers[0].keys[&30], Action::Key { code: 31 });
        assert_eq!(v1.layers[1].keys[&36], Action::NoOp);
        assert_eq!(v1.tap_hold, crate::preset::TapHoldTimings::default());

        let v2 = parse_app(
            "v2",
            include_bytes!("../tests/fixtures/presets/app-v2-tap-hold.json"),
        )
        .unwrap();
        assert_eq!(v2.schema, SCHEMA);
        assert!(
            v2.layers[0]
                .keys
                .values()
                .all(|a| !matches!(a, Action::Macro { .. }))
        );
        assert!(matches!(
            v2.layers[0].keys[&36],
            Action::TapHold {
                hold_timeout: Some(300),
                ..
            }
        ));
        assert_eq!(v2.tap_hold.hold_timeout, 250);
        // what the app writes is what it reads
        assert_eq!(
            parse_app("again", serde_json::to_string(&v2).unwrap().as_bytes()).unwrap(),
            v2
        );

        assert!(v1.excluded_devices.is_empty() && !v1.process_unmapped_keys);
        assert!(v2.excluded_devices.is_empty() && !v2.process_unmapped_keys);
    }

    #[test]
    fn a_preset_with_a_one_shot_reads_and_a_newer_one_is_too_new() {
        let v3 = parse_app(
            "v3",
            include_bytes!("../tests/fixtures/presets/app-v3-one-shot.json"),
        )
        .unwrap();
        assert_eq!(v3.schema, SCHEMA);
        assert!(matches!(
            v3.layers[0].keys[&36],
            Action::OneShot {
                timeout: Some(300),
                ..
            }
        ));
        assert_eq!(v3.one_shot_timeout, 800);
        assert_eq!(
            parse_app("again", serde_json::to_string(&v3).unwrap().as_bytes()).unwrap(),
            v3
        );

        let v4 = parse_app(
            "v4",
            include_bytes!("../tests/fixtures/presets/app-v4-macro.json"),
        )
        .unwrap();
        assert_eq!(v4.schema, SCHEMA);
        assert!(matches!(
            &v4.layers[0].keys[&30],
            Action::Macro { steps } if steps.len() == 4
        ));
        assert_eq!(
            parse_app("again", serde_json::to_string(&v4).unwrap().as_bytes()).unwrap(),
            v4
        );

        let newer = include_str!("../tests/fixtures/presets/app-v3-one-shot.json")
            .replace("\"schema\": 3", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    #[test]
    fn a_preset_with_settings_reads_and_a_newer_one_is_too_new() {
        let v4 = parse_app(
            "v4",
            include_bytes!("../tests/fixtures/presets/app-v5-settings.json"),
        )
        .unwrap();
        assert_eq!(v4.schema, SCHEMA);
        assert!(v4.process_unmapped_keys);
        assert_eq!(
            v4.excluded_devices
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["Das \"Keyboard\" 4", "Keychron K2"]
        );
        assert_eq!(v4.tap_hold.hold_timeout, 180);
        assert_eq!(
            parse_app("again", serde_json::to_string(&v4).unwrap().as_bytes()).unwrap(),
            v4
        );

        let newer = include_str!("../tests/fixtures/presets/app-v5-settings.json")
            .replace("\"schema\": 5", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    #[test]
    fn a_preset_with_unicode_and_mouse_actions_reads_and_a_newer_one_is_too_new() {
        let v6 = parse_app(
            "v6",
            include_bytes!("../tests/fixtures/presets/app-v6-unicode-mouse.json"),
        )
        .unwrap();
        assert_eq!(v6.schema, SCHEMA);
        assert_eq!(
            v6.layers[0].keys[&30],
            Action::Unicode { codepoint: 0x1F686 }
        );
        assert!(matches!(
            v6.layers[0].keys[&31],
            Action::MouseButton {
                button: crate::preset::MouseButton::Left
            }
        ));
        assert!(matches!(
            v6.layers[0].keys[&32],
            Action::MouseWheel {
                interval: None,
                distance: Some(240),
                ..
            }
        ));
        assert!(matches!(
            v6.layers[0].keys[&33],
            Action::MouseMove {
                interval: Some(2),
                distance: None,
                ..
            }
        ));
        assert_eq!(v6.mouse.wheel_interval, 30);
        assert_eq!(
            parse_app("again", serde_json::to_string(&v6).unwrap().as_bytes()).unwrap(),
            v6
        );

        let newer = include_str!("../tests/fixtures/presets/app-v6-unicode-mouse.json")
            .replace("\"schema\": 6", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    /// A preset of schema 7 holds its other `defcfg` options and its raw list, and reads back as it was written.
    #[test]
    fn a_preset_with_defcfg_options_reads_and_a_newer_one_is_too_new() {
        let v7 = parse_app(
            "v7",
            include_bytes!("../tests/fixtures/presets/app-v7-defcfg.json"),
        )
        .unwrap();
        assert_eq!(v7.schema, SCHEMA);
        assert!(v7.defcfg.continue_if_no_devs_found && v7.defcfg.block_unmapped_keys);
        assert_eq!(
            v7.defcfg.device_detect_mode,
            Some(crate::defcfg_options::DetectMode::KeyboardOnly)
        );
        assert_eq!(v7.defcfg.rapid_event_delay, 12);
        assert!(v7.defcfg.drop_hardware_repeat);
        assert_eq!(
            v7.defcfg.x11_repeat,
            Some(crate::defcfg_options::RepeatRate {
                delay: 400,
                rate: 50
            })
        );
        assert_eq!(v7.defcfg.raw.len(), 1);
        assert_eq!(
            parse_app("again", serde_json::to_string(&v7).unwrap().as_bytes()).unwrap(),
            v7
        );

        let newer = include_str!("../tests/fixtures/presets/app-v7-defcfg.json")
            .replace("\"schema\": 7", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    const V8: &str = include_str!("../tests/fixtures/presets/app-v8-custom-layout.json");

    #[test]
    fn a_preset_with_its_own_keyboard_reads_and_a_newer_one_is_too_new() {
        let p = parse_app("v8", V8.as_bytes()).unwrap();
        assert_eq!(p.schema, SCHEMA);
        let layout = p.custom_layout.as_ref().unwrap();
        assert_eq!(layout.name, "Split 2x2");
        assert_eq!(layout.keys.len(), 4);
        assert_eq!(
            parse_app("again", serde_json::to_string(&p).unwrap().as_bytes()).unwrap(),
            p
        );
        // an older preset has none
        let old = parse_app(
            "v5",
            include_bytes!("../tests/fixtures/presets/app-v5-settings.json"),
        )
        .unwrap();
        assert!(old.custom_layout.is_none());
        let newer = V8.replace("\"schema\": 8", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    #[test]
    fn a_preset_whose_keyboard_is_not_a_layout_is_refused_with_the_reason() {
        let key =
            |code: u16, x: f32, w: f32| format!(r#"{{"code":{code},"x":{x},"y":0,"w":{w},"h":1}}"#);
        let with = |keys: &str| {
            let doc = format!(
                r#"{{"schema":8,"layout":"ansi","custom_layout":{{"name":"x","keys":[{keys}]}},"layers":[{{"id":0,"name":"base","keys":{{}}}}]}}"#
            );
            parse_app("hand-edited", doc.as_bytes())
        };
        assert!(with(&key(30, 0.0, 1.0)).is_ok());
        let cases = [
            (String::new(), "no keys"),
            (
                format!("{},{}", key(30, 0.0, 1.0), key(31, 0.5, 1.0)),
                "overlap",
            ),
            (
                format!("{},{}", key(30, 0.0, 1.0), key(30, 2.0, 1.0)),
                "appears twice",
            ),
            (key(0, 0.0, 1.0), "no kanata name"),
            (key(30, 0.0, 0.0), "not positive"),
        ];
        for (keys, why) in cases {
            let Err(Error::Invalid { why: reason, .. }) = with(&keys) else {
                panic!("{why}: accepted");
            };
            assert!(reason.contains(why), "{why}: {reason}");
            assert!(reason.contains("keyboard layout"), "{reason}");
        }
    }

    #[test]
    fn a_preset_with_the_tap_variants_reads_and_a_newer_one_is_too_new() {
        let v9 = parse_app(
            "v9",
            include_bytes!("../tests/fixtures/presets/app-v9-tap-variants.json"),
        )
        .unwrap();
        assert_eq!(v9.schema, SCHEMA);
        assert!(matches!(
            v9.layers[0].keys[&33],
            Action::TapHold {
                variant: crate::preset::TapHoldVariant::TapHoldOppositeHand,
                prior_idle: Some(150),
                ..
            }
        ));
        assert!(matches!(
            &v9.layers[0].keys[&30],
            Action::TapDance { steps, timeout: Some(250) } if steps.len() == 3
        ));
        assert_eq!(
            v9.layers[0].keys[&58],
            Action::CapsWord {
                toggle: true,
                timeout: None
            }
        );
        assert!(v9.needs_hands());
        assert_eq!(
            parse_app("again", serde_json::to_string(&v9).unwrap().as_bytes()).unwrap(),
            v9
        );

        let newer = include_str!("../tests/fixtures/presets/app-v9-tap-variants.json")
            .replace("\"schema\": 9", "\"schema\": 99");
        assert!(matches!(
            parse_app("newer", newer.as_bytes()),
            Err(Error::TooNew { found: 99, .. })
        ));
    }

    #[test]
    fn a_preset_with_chords_and_sequences_reads_and_round_trips() {
        let v10 = parse_app(
            "v10",
            include_bytes!("../tests/fixtures/presets/app-v10-chords-sequences.json"),
        )
        .unwrap();
        assert_eq!(v10.schema, SCHEMA);
        assert_eq!(v10.chords.len(), 2);
        assert_eq!(v10.chords[0].keys, [36, 37].into_iter().collect());
        assert_eq!(v10.chords[0].timeout, 40);
        assert_eq!(
            v10.chords[1].release,
            crate::preset::ChordRelease::AllReleased
        );
        assert_eq!(
            v10.chords[1].disabled_layers,
            [crate::preset::LayerId(1)].into_iter().collect()
        );
        assert_eq!(v10.chords_min_idle, 20);
        assert_eq!(v10.layers[0].keys[&58], Action::Leader);
        assert_eq!(v10.sequences.len(), 2);
        assert_eq!(v10.sequences[1].keys, [2, 3, 4]);
        assert_eq!(v10.sequence_timeout, 600);
        assert_eq!(
            v10.sequence_input_mode,
            crate::preset::SequenceInputMode::VisibleBackspaced
        );
        assert_eq!(
            parse_app("again", serde_json::to_string(&v10).unwrap().as_bytes()).unwrap(),
            v10
        );
    }

    #[test]
    fn schema_10_moves_the_raw_chords_and_sequence_options_to_their_settings() {
        let v9 = json!({
            "schema": 9,
            "layout": "iso",
            "layers": [{ "id": 0, "name": "base", "keys": {} }],
            "defcfg": { "raw": [
                { "name": "chords-v2-min-idle", "value": " 30 " },
                { "name": "sequence-timeout", "value": "600" },
                { "name": "sequence-input-mode", "value": "visible-backspaced" },
                { "name": "linux-use-trackpoint-property", "value": "yes" }
            ] }
        });
        let v10 = v9_to_v10(v9).unwrap();
        assert_eq!(v10["chords_min_idle"], json!(30));
        assert_eq!(v10["sequence_timeout"], json!(600));
        assert_eq!(v10["sequence_input_mode"], json!("visible-backspaced"));

        assert_eq!(
            v10["defcfg"]["raw"],
            json!([{ "name": "linux-use-trackpoint-property", "value": "yes" }])
        );

        let odd = json!({ "defcfg": { "raw": [{ "name": "chords-v2-min-idle", "value": "2" }] } });
        let kept = v9_to_v10(odd.clone()).unwrap();
        assert_eq!(kept, odd);
    }

    #[test]
    fn load_and_save_through_a_migration_keep_one_backup() {
        let d = TempDir::new();
        let s = open(&d);
        let steps: &[Step] = &[v1_to_v2];
        write_file(&s, "m", Kind::App, V1);
        let bak = s.presets().join("m.json.bak");

        // load migrates in memory; the file is untouched
        let Loaded::App(p) = s.load_with("m", steps, 2).unwrap() else {
            panic!()
        };
        assert_eq!((p.schema, p.layout), (2, LayoutId::Iso));
        assert_eq!(fs::read_to_string(s.path("m", Kind::App)).unwrap(), V1);
        assert!(!bak.exists());

        // the first save keeps the old file as .bak and writes the migrated model
        s.save_with("m", &p, 2, false).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), V1);
        assert_eq!(s.load_with("m", steps, 2).unwrap(), Loaded::App(p.clone()));
        let on_disk: Value =
            serde_json::from_slice(&fs::read(s.path("m", Kind::App)).unwrap()).unwrap();
        assert_eq!(on_disk["schema"], 2);

        // the second save leaves that backup alone
        let mut again = p.clone();
        again.layers[0].name = "second".into();
        s.save_with("m", &again, 2, false).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), V1);
        assert_eq!(s.load_with("m", steps, 2).unwrap(), Loaded::App(again));

        // a preset at the wrong schema is refused
        let mut old = sample();
        old.schema = 1;
        assert!(matches!(
            s.save_with("m", &old, 2, false),
            Err(Error::Invalid { .. })
        ));
    }
}
