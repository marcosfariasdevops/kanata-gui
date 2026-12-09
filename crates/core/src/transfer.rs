//! Importing and exporting presets (#30): the files that cross the store's boundary.
//!
//! An app preset exports as JSON (the file the store keeps, with its schema number, ADR 0004) or as the .kbd it generates;
//! a text preset exports as its .kbd, byte for byte. The format is told by the destination's extension: `.kbd` is a .kbd,
//! anything else JSON. The .kbd export is one way: it is not a preset again until a text preset is imported (#66). Only
//! JSON is imported here.
//!
//! A file to import is input the app does not control, so it is treated as untrusted ([`parse`], the input of the fuzz
//! target `import`): it must be a regular file of at most [`MAX_BYTES`], valid JSON of a schema this app reads (an older
//! one is migrated, a newer one refused, as the store does), and a preset the generator accepts, so that every layer an
//! action points at exists and every key is on its layout.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use crate::kbd;
use crate::preset::Preset;
use crate::store::{self, check_name};

/// The largest file taken as a preset, in bytes. A preset of every key on every layer is a few tens of kilobytes.
pub const MAX_BYTES: usize = 1 << 20;

/// Which file an export writes, from its destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The preset as the store keeps it.
    Json,
    /// kanata's config.
    Kbd,
}

impl Format {
    /// `.kbd` (in any case) is a .kbd, anything else JSON.
    #[must_use]
    pub fn of(dest: &Path) -> Format {
        if dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kbd"))
        {
            Format::Kbd
        } else {
            Format::Json
        }
    }
}

/// Why a file is not imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The file is larger than [`MAX_BYTES`].
    TooBig,
    /// Written by a newer app: this schema number.
    TooNew(u64),
    /// Not a preset this app can use; the reason is short and fit to show.
    Invalid(String),
    /// The file could not be read; the system's message.
    Io(String),
}

fn io_error(e: &io::Error) -> ImportError {
    ImportError::Io(e.to_string())
}

/// Reads the file to import: a regular file (a symlink is followed) of at most [`MAX_BYTES`].
///
/// # Errors
/// `Io`, `Invalid` for a file that is not a regular one, `TooBig`.
pub fn read(path: &Path) -> Result<Vec<u8>, ImportError> {
    if !fs::metadata(path).map_err(|e| io_error(&e))?.is_file() {
        return Err(ImportError::Invalid("it is not a file".to_owned()));
    }
    let limit = u64::try_from(MAX_BYTES).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| io_error(&e))?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(&e))?;
    if bytes.len() > MAX_BYTES {
        Err(ImportError::TooBig)
    } else {
        Ok(bytes)
    }
}

/// Checks the bytes of a preset file and returns the preset, at the current schema. Any input is a preset or an error,
/// never a panic.
///
/// # Errors
/// `TooBig`, `TooNew`, or `Invalid` with the parser's, the migration's or the generator's message.
pub fn parse(bytes: &[u8]) -> Result<Preset, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooBig);
    }
    let preset = store::parse_app("import", bytes).map_err(|e| match e {
        store::Error::TooNew { found, .. } => ImportError::TooNew(found),
        store::Error::Invalid { why, .. } => ImportError::Invalid(why),
        other => ImportError::Invalid(other.to_string()),
    })?;
    kbd::generate(&preset).map_err(|e| ImportError::Invalid(e.to_string()))?;
    Ok(preset)
}

/// The JSON an export writes: what the store keeps, and a final newline.
///
/// # Errors
/// The serializer's.
pub fn to_json(preset: &Preset) -> Result<Vec<u8>, serde_json::Error> {
    let mut bytes = serde_json::to_vec_pretty(preset)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// The name a preset imported from `path` is first given: the file's name without its extension, when a preset can
/// have it.
#[must_use]
pub fn stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.trim().to_owned();
    check_name(&stem).ok().map(|()| stem)
}

#[cfg(test)]
mod tests;
