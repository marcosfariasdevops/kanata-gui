//! The preset store: app presets (.json) and text presets (.kbd) under one root directory, plus
//! the active-preset pointer (ADR 0004).
//!
//! The caller resolves `$XDG_CONFIG_HOME/kanata-gui` and passes it as the root; nothing here reads
//! the environment. Layout under the root:
//!
//! - `presets/<name>.json` an app preset, `presets/<name>.kbd` a text preset;
//! - `active-preset` the name of the active preset, as plain text.
//!
//! Names are file stems. A name is valid when it is 1 to 100 characters, does not start with a
//! dot, and has no path separator, NUL or other control character. Names are unique across kinds.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::fsutil;
use crate::layout::LayoutId;
use crate::preset::{Preset, SCHEMA};

/// The name of the preset created at first run.
pub const DEFAULT_NAME: &str = "default";
const MAX_NAME: usize = 100;
const POINTER: &str = "active-preset";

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Loads (after migration, for an older schema), or is a text preset.
    Readable,
    /// Written by a newer app (schema number given): refused, never overwritten.
    TooNew(u64),
    /// Not a preset this app can read: bad JSON, no integer `schema`, or a wrong shape.
    Invalid,
}

/// One preset in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub status: Status,
}

/// A loaded preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    App(Preset),
    Text(String),
}

#[derive(Debug)]
pub enum Error {
    /// The name is not a safe file stem.
    InvalidName(String),
    /// No preset with that name.
    NotFound(String),
    /// A preset with that name exists as the other kind, or both kinds exist on disk.
    NameTaken(String),
    /// The file's schema is newer than this app's.
    TooNew {
        name: String,
        found: u64,
    },
    /// The file is not a readable preset.
    Invalid {
        name: String,
        why: String,
    },
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidName(n) => write!(f, "{n:?} is not a valid preset name"),
            Error::NotFound(n) => write!(f, "no preset named {n:?}"),
            Error::NameTaken(n) => write!(
                f,
                "the name {n:?} is already used by another kind of preset"
            ),
            Error::TooNew { name, found } => write!(
                f,
                "preset {name:?} has schema {found}, newer than the {SCHEMA} this app reads"
            ),
            Error::Invalid { name, why } => write!(f, "preset {name:?} cannot be read: {why}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

/// One migration step: takes a preset document at schema N and returns it at N+1.
pub type Step = fn(Value) -> Result<Value, String>;

/// The steps from schema N to N+1, at index N-1. Empty while `SCHEMA` is 1. Changing the model
/// in a way an old reader cannot read bumps `SCHEMA` and appends a step here, in the same change.
const STEPS: &[Step] = &[];

/// Checks a name is a safe file stem.
///
/// # Errors
/// `Error::InvalidName` for an empty or over-long name, a leading dot, a path separator, NUL or a
/// control character.
pub fn check_name(name: &str) -> Result<(), Error> {
    let bad = name.is_empty()
        || name.chars().count() > MAX_NAME
        || name.starts_with('.')
        || name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control());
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
fn migrate_with(mut v: Value, steps: &[Step], current: u64) -> Result<Value, Status> {
    let found = schema_of(&v).ok_or(Status::Invalid)?;
    if found > current {
        return Err(Status::TooNew(found));
    }
    for n in found..current {
        let step = usize::try_from(n - 1)
            .ok()
            .and_then(|i| steps.get(i))
            .ok_or(Status::Invalid)?;
        v = step(v).map_err(|_| Status::Invalid)?;
        v["schema"] = Value::from(n + 1);
    }
    Ok(v)
}

/// The preset store over one root directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Opens the store at `root`: creates it and `presets/` with mode 0700 and removes temp files a
    /// crashed write left behind. Does not create any preset; see `ensure_default`.
    ///
    /// # Errors
    /// I/O errors from creating the directories or cleaning up.
    pub fn open(root: &Path) -> Result<Store, Error> {
        let store = Store {
            root: root.to_owned(),
        };
        fsutil::create_private_dir_all(&store.presets())?;
        fsutil::remove_stale_tmp(&store.presets())?;
        fsutil::remove_stale_tmp(&store.root)?;
        Ok(store)
    }

    fn presets(&self) -> PathBuf {
        self.root.join("presets")
    }

    fn path(&self, name: &str, kind: Kind) -> PathBuf {
        self.presets().join(format!("{name}.{}", kind.ext()))
    }

    /// The preset's file, or why there is none.
    fn find(&self, name: &str) -> Result<(Kind, PathBuf), Error> {
        check_name(name)?;
        let app = self.path(name, Kind::App);
        let text = self.path(name, Kind::Text);
        match (app.is_file(), text.is_file()) {
            (true, false) => Ok((Kind::App, app)),
            (false, true) => Ok((Kind::Text, text)),
            (true, true) => Err(Error::NameTaken(name.to_owned())),
            (false, false) => Err(Error::NotFound(name.to_owned())),
        }
    }

    /// Every preset, sorted by name. Dot files, other extensions and names that are not valid are
    /// skipped.
    ///
    /// # Errors
    /// I/O errors from reading the directory or a file.
    pub fn list(&self) -> Result<Vec<Entry>, Error> {
        let mut out = Vec::new();
        for e in fs::read_dir(self.presets())? {
            let e = e?;
            let file = e.file_name();
            let file = file.to_string_lossy();
            let Some((name, ext)) = file.rsplit_once('.') else {
                continue;
            };
            let kind = match ext {
                "json" => Kind::App,
                "kbd" => Kind::Text,
                _ => continue,
            };
            if check_name(name).is_err() || !e.file_type()?.is_file() {
                continue;
            }
            let status = match kind {
                Kind::Text => Status::Readable,
                Kind::App => match read_app(&e.path()) {
                    Ok(_) => Status::Readable,
                    Err(status) => status,
                },
            };
            out.push(Entry {
                name: name.to_owned(),
                kind,
                status,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.kind.ext().cmp(b.kind.ext())));
        Ok(out)
    }

    /// Loads a preset; an app preset of an older schema is migrated in memory (the file is not
    /// rewritten until the next `save`).
    ///
    /// # Errors
    /// `NotFound`, `TooNew` for a newer schema, `Invalid`, or I/O errors.
    pub fn load(&self, name: &str) -> Result<Loaded, Error> {
        let (kind, path) = self.find(name)?;
        match kind {
            Kind::Text => Ok(Loaded::Text(fs::read_to_string(path)?)),
            Kind::App => match read_app(&path) {
                Ok(p) => Ok(Loaded::App(p)),
                Err(Status::TooNew(found)) => Err(Error::TooNew {
                    name: name.to_owned(),
                    found,
                }),
                Err(_) => Err(Error::Invalid {
                    name: name.to_owned(),
                    why: "not a valid preset file".to_owned(),
                }),
            },
        }
    }

    /// Saves an app preset atomically. The first save over a file of an older schema keeps that
    /// file as `<name>.json.bak`. A file of a newer schema is never overwritten.
    ///
    /// # Errors
    /// `NameTaken` if `name` is a text preset, `TooNew` if the file on disk is newer, or I/O errors.
    pub fn save(&self, name: &str, preset: &Preset) -> Result<(), Error> {
        check_name(name)?;
        if self.path(name, Kind::Text).exists() {
            return Err(Error::NameTaken(name.to_owned()));
        }
        let path = self.path(name, Kind::App);
        self.guard_existing(name, u64::from(SCHEMA))?;
        let json = serde_json::to_vec_pretty(preset).map_err(|e| Error::Invalid {
            name: name.to_owned(),
            why: e.to_string(),
        })?;
        fsutil::write_atomic(&path, &json)?;
        Ok(())
    }

    /// Before a save: refuses to overwrite a file newer than `current`, and keeps one older than
    /// it as `<name>.json.bak` (once).
    fn guard_existing(&self, name: &str, current: u64) -> Result<(), Error> {
        let path = self.path(name, Kind::App);
        let Ok(old) = fs::read(&path) else {
            return Ok(());
        };
        let found = serde_json::from_slice::<Value>(&old)
            .ok()
            .as_ref()
            .and_then(schema_of);
        match found {
            Some(n) if n > current => Err(Error::TooNew {
                name: name.to_owned(),
                found: n,
            }),
            Some(n) if n < current => {
                let bak = path.with_extension("json.bak");
                if !bak.exists() {
                    fsutil::write_atomic(&bak, &old)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Saves a text preset (.kbd) atomically, byte for byte.
    ///
    /// # Errors
    /// `NameTaken` if `name` is an app preset, or I/O errors.
    pub fn save_text(&self, name: &str, text: &str) -> Result<(), Error> {
        check_name(name)?;
        if self.path(name, Kind::App).exists() {
            return Err(Error::NameTaken(name.to_owned()));
        }
        fsutil::write_atomic(&self.path(name, Kind::Text), text.as_bytes())?;
        Ok(())
    }

    /// The active preset's name: the pointer's, if a preset of that name exists; otherwise
    /// `DEFAULT_NAME` if it exists; otherwise the first preset by name; `None` for an empty store.
    ///
    /// # Errors
    /// I/O errors other than a missing pointer file.
    pub fn active(&self) -> Result<Option<String>, Error> {
        let pointed = match fs::read_to_string(self.root.join(POINTER)) {
            Ok(s) => Some(s.trim_end_matches(['\n', '\r']).to_owned()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if let Some(n) = pointed.filter(|n| self.find(n).is_ok()) {
            return Ok(Some(n));
        }
        if self.find(DEFAULT_NAME).is_ok() {
            return Ok(Some(DEFAULT_NAME.to_owned()));
        }
        Ok(self.list()?.into_iter().next().map(|e| e.name))
    }

    /// Points the active preset at `name`, atomically.
    ///
    /// # Errors
    /// `NotFound` if there is no such preset, or I/O errors.
    pub fn set_active(&self, name: &str) -> Result<(), Error> {
        self.find(name)?;
        fsutil::write_atomic(&self.root.join(POINTER), name.as_bytes())?;
        Ok(())
    }

    /// On a store with no presets, creates the identity preset `DEFAULT_NAME` (one empty base
    /// layer, so every key passes through, on `layout`) and makes it active. Returns whether it
    /// did. A store with any preset, readable or not, is left alone.
    ///
    /// # Errors
    /// I/O errors.
    pub fn ensure_default(&self, layout: LayoutId) -> Result<bool, Error> {
        if !self.list()?.is_empty() {
            return Ok(false);
        }
        self.save(DEFAULT_NAME, &Preset::new(layout))?;
        self.set_active(DEFAULT_NAME)?;
        Ok(true)
    }
}

/// Reads an app preset file and migrates it to the current schema.
fn read_app(path: &Path) -> Result<Preset, Status> {
    let bytes = fs::read(path).map_err(|_| Status::Invalid)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| Status::Invalid)?;
    let v = migrate_with(v, STEPS, u64::from(SCHEMA))?;
    serde_json::from_value(v).map_err(|_| Status::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil::testutil::TempDir;
    use crate::preset::Action;
    use serde_json::json;

    fn open(d: &TempDir) -> Store {
        Store::open(&d.path().join("kanata-gui")).unwrap()
    }

    fn sample() -> Preset {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(30, Action::Key { code: 31 });
        p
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
    fn files_and_dirs_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(s.root.clone()), 0o700);
        assert_eq!(mode(s.presets()), 0o700);
        assert_eq!(mode(s.path("a", Kind::App)), 0o600);
    }

    #[test]
    fn a_crashed_write_leaves_no_visible_partial_file() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("a", &sample()).unwrap();
        // what a crash mid-write leaves: a half-written temp file beside the preset
        fs::write(s.presets().join(".a.json.9.0.tmp"), "{\"schema\":").unwrap();
        assert_eq!(s.list().unwrap().len(), 1);
        assert_eq!(s.load("a").unwrap(), Loaded::App(sample()));
        let s = Store::open(&s.root).unwrap();
        assert!(!s.presets().join(".a.json.9.0.tmp").exists());
        assert_eq!(s.load("a").unwrap(), Loaded::App(sample()));
    }

    #[test]
    fn empty_store_gets_the_identity_default_once() {
        let d = TempDir::new();
        let s = open(&d);
        assert_eq!(s.active().unwrap(), None);
        assert!(s.ensure_default(LayoutId::Abnt2).unwrap());
        assert_eq!(s.active().unwrap().as_deref(), Some(DEFAULT_NAME));
        let Loaded::App(p) = s.load(DEFAULT_NAME).unwrap() else {
            panic!("not an app preset")
        };
        assert_eq!(p, Preset::new(LayoutId::Abnt2));
        assert_eq!(p.layers.len(), 1);
        assert!(p.layers[0].keys.is_empty());
        // a second run, or a store with presets, changes nothing
        s.save("other", &sample()).unwrap();
        s.set_active("other").unwrap();
        assert!(!s.ensure_default(LayoutId::Ansi).unwrap());
        assert_eq!(s.active().unwrap().as_deref(), Some("other"));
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
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(s.list().unwrap()[0].status, Status::TooNew(99));
        assert!(!s.ensure_default(LayoutId::Ansi).unwrap());
    }

    #[test]
    fn invalid_files_are_reported_not_loaded() {
        let d = TempDir::new();
        let s = open(&d);
        for (n, body) in [
            ("a", "nope"),
            ("b", r#"{"layout":"ansi"}"#),
            ("c", r#"{"schema":"1"}"#),
            ("d", r#"{"schema":0}"#),
        ] {
            fs::write(s.path(n, Kind::App), body).unwrap();
            assert!(matches!(s.load(n), Err(Error::Invalid { .. })), "{n}");
        }
        assert!(
            s.list()
                .unwrap()
                .iter()
                .all(|e| e.status == Status::Invalid)
        );
    }

    #[test]
    fn active_pointer_survives_a_reopen_and_dangling_falls_back() {
        let d = TempDir::new();
        let s = open(&d);
        s.ensure_default(LayoutId::Ansi).unwrap();
        s.save("work", &sample()).unwrap();
        s.set_active("work").unwrap();
        let s = Store::open(&s.root).unwrap();
        assert_eq!(s.active().unwrap().as_deref(), Some("work"));
        fs::remove_file(s.path("work", Kind::App)).unwrap();
        assert_eq!(s.active().unwrap().as_deref(), Some(DEFAULT_NAME));
        assert!(matches!(s.set_active("work"), Err(Error::NotFound(_))));
        // no default either: the first preset by name
        fs::remove_file(s.path(DEFAULT_NAME, Kind::App)).unwrap();
        s.save("zed", &sample()).unwrap();
        s.save("abe", &sample()).unwrap();
        assert_eq!(s.active().unwrap().as_deref(), Some("abe"));
    }

    #[test]
    fn unsafe_names_are_refused() {
        let d = TempDir::new();
        let s = open(&d);
        let long = "x".repeat(101);
        for n in [
            "",
            ".hidden",
            "..",
            "a/b",
            "../x",
            "a\\b",
            "a\0b",
            "a\nb",
            long.as_str(),
        ] {
            assert!(matches!(check_name(n), Err(Error::InvalidName(_))), "{n:?}");
            assert!(matches!(s.save(n, &sample()), Err(Error::InvalidName(_))));
            assert!(matches!(s.save_text(n, ""), Err(Error::InvalidName(_))));
            assert!(matches!(s.load(n), Err(Error::InvalidName(_))));
            assert!(matches!(s.set_active(n), Err(Error::InvalidName(_))));
        }
        for n in ["work", "my layout", "é-ü", "a.b", "x".repeat(100).as_str()] {
            check_name(n).unwrap();
        }
    }

    #[test]
    fn listing_ignores_foreign_files_and_sorts() {
        let d = TempDir::new();
        let s = open(&d);
        s.save("b", &sample()).unwrap();
        s.save_text("a", "(defsrc)").unwrap();
        for f in [".hidden.json", "c.json.bak", "notes.txt", "noext"] {
            fs::write(s.presets().join(f), "{}").unwrap();
        }
        fs::create_dir(s.presets().join("dir.json")).unwrap();
        let got: Vec<_> = s
            .list()
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.kind))
            .collect();
        assert_eq!(
            got,
            [("a".to_owned(), Kind::Text), ("b".to_owned(), Kind::App)]
        );
    }

    #[test]
    fn the_same_name_in_both_kinds_on_disk_is_ambiguous() {
        let d = TempDir::new();
        let s = open(&d);
        fs::write(s.path("x", Kind::Text), "").unwrap();
        s.save("x", &sample()).unwrap_err();
        fs::remove_file(s.path("x", Kind::Text)).unwrap();
        s.save("x", &sample()).unwrap();
        fs::write(s.path("x", Kind::Text), "").unwrap();
        assert!(matches!(s.load("x"), Err(Error::NameTaken(_))));
    }

    // Migration framework, with a synthetic chain: 1 renames "old" to "layout", 2 adds a field.
    fn v1_to_v2(mut v: Value) -> Result<Value, String> {
        let old = v
            .as_object_mut()
            .and_then(|o| o.remove("old"))
            .ok_or("no old")?;
        v["layout"] = old;
        Ok(v)
    }
    fn v2_to_v3(mut v: Value) -> Result<Value, String> {
        v.as_object_mut()
            .ok_or("not an object")?
            .insert("layers".into(), json!([]));
        Ok(v)
    }

    #[test]
    fn migration_runs_the_chain_in_order() {
        let steps: &[Step] = &[v1_to_v2, v2_to_v3];
        let v = migrate_with(json!({"schema":1,"old":"iso"}), steps, 3).unwrap();
        assert_eq!(v, json!({"schema":3,"layout":"iso","layers":[]}));
        let v = migrate_with(json!({"schema":2,"layout":"iso"}), steps, 3).unwrap();
        assert_eq!(v, json!({"schema":3,"layout":"iso","layers":[]}));
        let v = json!({"schema":3,"layout":"iso","layers":[]});
        assert_eq!(migrate_with(v.clone(), steps, 3).unwrap(), v);
    }

    #[test]
    fn migration_refuses_newer_missing_and_failing() {
        let steps: &[Step] = &[v1_to_v2];
        assert_eq!(
            migrate_with(json!({"schema":3}), steps, 2),
            Err(Status::TooNew(3))
        );
        assert_eq!(migrate_with(json!({}), steps, 2), Err(Status::Invalid));
        assert_eq!(
            migrate_with(json!({"schema":1.5}), steps, 2),
            Err(Status::Invalid)
        );
        assert_eq!(
            migrate_with(json!({"schema":1}), steps, 2),
            Err(Status::Invalid)
        ); // step fails
        assert_eq!(
            migrate_with(json!({"schema":1,"old":"x"}), &[], 2),
            Err(Status::Invalid)
        ); // no step
    }

    #[test]
    fn the_real_chain_reaches_the_current_schema() {
        assert_eq!(STEPS.len() + 1, SCHEMA as usize);
    }

    #[test]
    fn first_save_over_an_older_file_keeps_a_bak() {
        let d = TempDir::new();
        let s = open(&d);
        let file = s.path("a", Kind::App);
        let bak = s.presets().join("a.json.bak");
        fs::write(&file, r#"{"schema":1,"old":"iso"}"#).unwrap();
        // as if the current schema were 2
        s.guard_existing("a", 2).unwrap();
        assert_eq!(
            fs::read_to_string(&bak).unwrap(),
            r#"{"schema":1,"old":"iso"}"#
        );
        // a later guard does not replace the first backup
        fs::write(&file, r#"{"schema":2}"#).unwrap();
        fs::write(&bak, "first").unwrap();
        s.guard_existing("a", 3).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), "first");
        // a save at the current schema makes none
        let d2 = TempDir::new();
        let s2 = open(&d2);
        s2.save("a", &sample()).unwrap();
        s2.save("a", &sample()).unwrap();
        assert!(!s2.presets().join("a.json.bak").exists());
    }
}
