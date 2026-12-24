//! The imported layouts on disk: `<config>/kanata-gui/layouts/<id>.json`, each in the app's layout JSON (ADR 0005), saved
//! atomically with the private modes of ADR 0004. The id is the layout's name made safe for a file name.

use crate::fsutil;
use crate::layout::Layout;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The directory of imported layouts.
#[derive(Clone, Debug)]
pub struct Library {
    dir: PathBuf,
}

/// A layout in the library, with the id it is stored and picked by.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub id: String,
    pub layout: Layout,
}

/// A file name for `name`: lower-case letters and digits, with single dashes between the runs of anything else. `None` when
/// nothing is left.
pub(super) fn slug(name: &str) -> Option<String> {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    (!out.is_empty()).then_some(out)
}

impl Library {
    /// The library under the config directory `config` (`$XDG_CONFIG_HOME/kanata-gui`, ADR 0010).
    #[must_use]
    pub fn new(config: &Path) -> Library {
        Library {
            dir: config.join("layouts"),
        }
    }

    /// Saves `layout` and returns the id. A layout already saved under the same id is never replaced.
    ///
    /// # Errors
    /// `AlreadyExists` when a file has the id, `InvalidInput` when the name has nothing a file name can hold ([`super::Draft::build`] refuses such a name first); any I/O
    /// error from the write.
    pub fn save(&self, layout: &Layout) -> io::Result<String> {
        let id = slug(&layout.name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the layout has no name"))?;
        let json = serde_json::to_string_pretty(layout).map_err(io::Error::other)?;
        fsutil::ensure_private_dir(&self.dir)?;
        // why: a name that makes the file name of a layout already saved must not overwrite it
        if self.file(&id).symlink_metadata().is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a layout with this name is saved",
            ));
        }
        fsutil::write_atomic(&self.file(&id), format!("{json}\n").as_bytes())?;
        Ok(id)
    }

    /// The layouts saved, by id. A file that is not a valid layout is left out (and left alone).
    #[must_use]
    pub fn list(&self) -> Vec<Stored> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut found: Vec<Stored> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = e.path();
                let id = path.file_stem()?.to_str()?.to_owned();
                (path.extension()? == "json").then_some(())?;
                let layout = Layout::parse(&fs::read_to_string(&path).ok()?).ok()?;
                Some(Stored { id, layout })
            })
            .collect();
        found.sort_by(|a, b| a.id.cmp(&b.id));
        found
    }

    /// One layout by id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<Layout> {
        if slug(id).as_deref() != Some(id) {
            return None;
        }
        Layout::parse(&fs::read_to_string(self.file(id)).ok()?).ok()
    }

    /// Deletes the layout with this id; a missing one is not an error.
    ///
    /// # Errors
    /// Any I/O error other than the file not being there.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        if slug(id).as_deref() != Some(id) {
            return Ok(());
        }
        match fs::remove_file(self.file(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}
