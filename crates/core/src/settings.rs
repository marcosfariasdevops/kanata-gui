//! The settings and the state files (ADR 0010): `settings.toml` holds what the user chooses and
//! `state.toml` what the app remembers.
//!
//! What exists: the TCP port, the kanata binary, the keyboard layout, whether the keyboard view follows kanata's
//! active layer and the keyboards claimed by an instance of their own ([`Claim`], ADR 0029) in [`Settings`], the active
//! preset of each instance in [`State`], and a frontend's window in [`WindowState`]. A key that has no field here is not
//! read and not written.
//!
//! A file is a [`Slot`]: the value in memory, and the problem that made the file untrusted, if any. The caller
//! resolves the directory (`$XDG_CONFIG_HOME/kanata-gui` for the settings, `$XDG_STATE_HOME/kanata-gui` for the
//! state) and passes it; nothing here reads the environment.
//!
//! # Trust
//! A file that cannot be read, is not TOML, has no valid `version`, has a version newer than this build knows, or
//! holds a value of the wrong type is reported as a [`Problem`] and never written: the slot runs on the defaults
//! and a change lasts until the app quits.
//!
//! # Migrations
//! Version 1 is the first version. A change a reader of the previous version cannot read bumps the version by adding
//! one [`Step`] to [`Document::STEPS`]: step `i` turns a version `i + 1` table into a version `i + 2` one. The migrated value
//! lives in memory; the first save keeps the old file as `<name>.toml.bak`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::fsutil;
use crate::instance::InstanceId;
use crate::layout::LayoutId;
use crate::text::{self, Message};

/// One migration: a pure function over the parsed file, from a version to the next.
pub type Step = fn(&mut toml::Table);

/// What a file holds, and how its older versions become this one.
pub trait Document: Serialize + DeserializeOwned + Default + Clone + PartialEq {
    /// The file name, in the directory the caller passes.
    const FILE: &'static str;
    /// The migrations, oldest first; the current version is one more than their number.
    const STEPS: &'static [Step];

    /// Why the value is not acceptable, when it is not: a file holding such a value is untrusted, and
    /// [`Slot::set`] refuses it.
    ///
    /// # Errors
    /// The reason.
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

/// What the user chooses. Every key has a default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The TCP port kanata listens on; `None` is the port derived from the user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The kanata binary; `None` is to look on `PATH` and in `~/.cargo/bin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kanata: Option<PathBuf>,
    /// The physical keyboard layout of the default preset; `None` until the user picks one, while a guess from the
    /// desktop's layout stands in (`first_run::guess_layout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutId>,
    /// The id of an imported keyboard geometry in the library (#46, [`crate::geometry::Library`]); when set it is the
    /// physical layout in use, in place of `layout`. A new preset takes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_layout: Option<String>,
    /// The keyboard view shows kanata's active layer when it changes (#22); off by default.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow_layer: bool,
    /// The keyboards that run a kanata of their own, each with its instance and port (ADR 0029).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keyboards: Vec<Claim>,
}

/// A keyboard with a preset of its own: the kernel's name of it, the instance that runs on it and that instance's port
/// ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    /// The device's name, as `/proc/bus/input/devices` reports it.
    pub name: String,
    /// The number of its instance, `kanata-gui-kanata@<instance>.service`.
    pub instance: u32,
    pub port: u16,
}

impl Claim {
    /// Its instance.
    #[must_use]
    pub const fn id(&self) -> InstanceId {
        InstanceId::Keyboard(self.instance)
    }
}

impl Settings {
    /// The claim of `instance`, when it is a claimed keyboard's.
    #[must_use]
    pub fn claim(&self, instance: InstanceId) -> Option<&Claim> {
        self.keyboards.iter().find(|c| c.id() == instance)
    }

    /// Every instance there is: the default one first, then the claimed keyboards' in the order of their claims.
    #[must_use]
    pub fn instances(&self) -> Vec<InstanceId> {
        std::iter::once(InstanceId::Default)
            .chain(self.keyboards.iter().map(Claim::id))
            .collect()
    }
}

/// Settings version 1 to 2: the claimed keyboards came (ADR 0029). A version 1 file has none, which is an empty list.
fn add_keyboards(table: &mut toml::Table) {
    table
        .entry("keyboards")
        .or_insert_with(|| toml::Value::Array(Vec::new()));
}

impl Document for Settings {
    const FILE: &'static str = "settings.toml";
    const STEPS: &'static [Step] = &[add_keyboards];

    fn check(&self) -> Result<(), String> {
        if self.port == Some(0) {
            return Err("port 0 is not a port".to_owned());
        }
        let mut names = BTreeSet::new();
        let mut instances = BTreeSet::new();
        let mut ports = BTreeSet::new();
        for claim in &self.keyboards {
            if !names.insert(claim.name.as_str()) {
                // two instances would grab one keyboard
                return Err(format!("the keyboard {:?} is claimed twice", claim.name));
            }
            if claim.instance == 0 || !instances.insert(claim.instance) {
                return Err(format!(
                    "instance {} is not one claim's own",
                    claim.instance
                ));
            }
            if claim.port == 0 || Some(claim.port) == self.port || !ports.insert(claim.port) {
                return Err(format!("port {} is not one claim's own", claim.port));
            }
        }
        if self
            .kanata
            .as_deref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            return Err("the kanata path is empty".to_owned());
        }
        Ok(())
    }
}

/// What the app remembers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The name of the preset the last start ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_preset: Option<String>,
    /// The names of the presets that were kept at least once, which the tray offers
    /// ([ADR 0022](../../../docs/adr/0022-kept-presets.md)).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// In a Flatpak, whether the Background portal's last answer said the app starts at login: the portal cannot be asked
    /// again, so this seeds the setting on the next run (ADR 0020).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub autostart: bool,
    /// The preset each claimed keyboard's instance last ran, by the instance's number (ADR 0029); the default instance's is
    /// `active_preset`. An older reader ignores the table.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub instances: BTreeMap<String, String>,
}

impl State {
    /// The preset `instance` last ran.
    #[must_use]
    pub fn active(&self, instance: InstanceId) -> Option<&str> {
        match instance {
            InstanceId::Default => self.active_preset.as_deref(),
            InstanceId::Keyboard(_) => self.instances.get(&instance.key()).map(String::as_str),
        }
    }

    /// Sets the preset `instance` runs, or that it runs none.
    pub fn set_active(&mut self, instance: InstanceId, preset: Option<String>) {
        match (instance, preset) {
            (InstanceId::Default, preset) => self.active_preset = preset,
            (InstanceId::Keyboard(_), Some(preset)) => {
                self.instances.insert(instance.key(), preset);
            }
            (InstanceId::Keyboard(_), None) => {
                self.instances.remove(&instance.key());
            }
        }
    }
}

impl Document for State {
    const FILE: &'static str = "state.toml";
    const STEPS: &'static [Step] = &[];
}

/// A frontend's own window, in the `state.toml` of its own directory (`$XDG_STATE_HOME/kanata-gui-kde`, ADR 0009): its
/// size in the toolkit's logical pixels, and whether it was maximized. No position: Wayland gives a window none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// The size of the window when not maximized; `None` is the frontend's own default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
}

impl Document for WindowState {
    const FILE: &'static str = "state.toml";
    const STEPS: &'static [Step] = &[];

    fn check(&self) -> Result<(), String> {
        if self.width == Some(0) || self.height == Some(0) {
            return Err("a window size of 0".to_owned());
        }
        Ok(())
    }
}

/// Why a file is not trusted, or could not be written. Every variant names the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The file exists and cannot be read.
    Unreadable { path: PathBuf, reason: String },
    /// The file is not valid TOML.
    NotToml { path: PathBuf, reason: String },
    /// `version` is missing, not an integer, or below 1.
    BadVersion { path: PathBuf },
    /// The file was written by a newer version of the app.
    Newer {
        path: PathBuf,
        found: i64,
        known: i64,
    },
    /// A value has the wrong type, or is out of range.
    Invalid { path: PathBuf, reason: String },
    /// The file could not be written; the value stays in memory.
    Unwritable { path: PathBuf, reason: String },
}

impl Problem {
    /// The file the problem is about.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Unreadable { path, .. }
            | Self::NotToml { path, .. }
            | Self::BadVersion { path }
            | Self::Newer { path, .. }
            | Self::Invalid { path, .. }
            | Self::Unwritable { path, .. } => path,
        }
    }
}

impl Problem {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        let path = self.path().display().to_string();
        match self {
            Self::Unreadable { reason, .. } => Message::SettingsUnreadable {
                path,
                reason: reason.clone(),
            },
            Self::NotToml { reason, .. } => Message::SettingsNotToml {
                path,
                reason: reason.clone(),
            },
            Self::BadVersion { .. } => Message::SettingsBadVersion { path },
            Self::Newer { found, known, .. } => Message::SettingsNewer {
                path,
                found: *found,
                known: *known,
            },
            Self::Invalid { reason, .. } => Message::SettingsInvalid {
                path,
                reason: reason.clone(),
            },
            Self::Unwritable { reason, .. } => Message::SettingsUnwritable {
                path,
                reason: reason.clone(),
            },
        }
    }
}

// why: for a log; what the user reads is `Problem::message`
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text::english(&self.message()))
    }
}

impl std::error::Error for Problem {}

/// A file's value in memory, and what the file allows.
#[derive(Debug)]
pub struct Slot<T: Document> {
    path: PathBuf,
    value: T,
    problem: Option<Problem>,
    /// The file on disk is of an older version than this build's.
    migrated: bool,
    /// The value in memory is not what the file holds: a write failed.
    unsaved: bool,
}

impl<T: Document> Slot<T> {
    /// Reads `dir/T::FILE`. A missing file is the defaults with no problem; a file that cannot be trusted is
    /// the defaults with its [`Problem`]. Nothing is written.
    #[must_use]
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(T::FILE);
        let (value, problem, migrated) = match read::<T>(&path) {
            Ok(Some((value, migrated))) => (value, None, migrated),
            Ok(None) => (T::default(), None, false),
            Err(problem) => (T::default(), Some(problem), false),
        };
        Self {
            path,
            value,
            problem,
            migrated,
            unsaved: false,
        }
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    /// Why the file is not trusted, if it is not.
    #[must_use]
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// Makes `value` the value. It is written when it differs from the current one, or the last write failed, and the
    /// file is trusted;
    /// the first write of a migrated file keeps the old one as `<name>.toml.bak`. The value stays in memory
    /// when the write fails.
    ///
    /// # Errors
    /// [`Problem::Invalid`] when [`Document::check`] refuses `value`, which is then not taken;
    /// [`Problem::Unwritable`] when the file could not be written.
    pub fn set(&mut self, value: T) -> Result<(), Problem> {
        if let Err(reason) = value.check() {
            return Err(Problem::Invalid {
                path: self.path.clone(),
                reason,
            });
        }
        if value == self.value && !self.unsaved {
            return Ok(());
        }
        self.value = value;
        if self.problem.is_some() {
            return Ok(());
        }
        self.unsaved = true;
        self.write().map_err(|e| Problem::Unwritable {
            path: self.path.clone(),
            reason: e.to_string(),
        })
    }

    fn write(&mut self) -> io::Result<()> {
        let dir = self.path.parent().unwrap_or(Path::new("."));
        fsutil::ensure_private_dir(dir)?;
        if self.migrated {
            let mut backup = self.path.clone().into_os_string();
            backup.push(".bak");
            fsutil::write_atomic(Path::new(&backup), &fs::read(&self.path)?)?;
        }
        let body = toml::to_string(&self.value).map_err(io::Error::other)?;
        let version = T::STEPS.len() + 1;
        fsutil::write_atomic(
            &self.path,
            format!("version = {version}\n{body}").as_bytes(),
        )?;
        self.migrated = false;
        self.unsaved = false;
        Ok(())
    }
}

/// The value of the file and whether it was migrated; `None` when there is no file.
fn read<T: Document>(path: &Path) -> Result<Option<(T, bool)>, Problem> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Problem::Unreadable {
                path: path.to_owned(),
                reason: e.to_string(),
            });
        }
    };
    let mut table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| Problem::NotToml {
            path: path.to_owned(),
            reason: e.to_string(),
        })?;
    let found = match table.remove("version") {
        Some(toml::Value::Integer(v)) if v >= 1 => v,
        _ => {
            return Err(Problem::BadVersion {
                path: path.to_owned(),
            });
        }
    };
    let known = i64::try_from(T::STEPS.len() + 1).unwrap_or(i64::MAX);
    if found > known {
        return Err(Problem::Newer {
            path: path.to_owned(),
            found,
            known,
        });
    }
    // found is in 1..=known, so the index is in range
    for step in &T::STEPS[usize::try_from(found - 1).unwrap_or(0)..] {
        step(&mut table);
    }
    let invalid = |reason: String| Problem::Invalid {
        path: path.to_owned(),
        reason,
    };
    let value: T = table
        .try_into()
        .map_err(|e: toml::de::Error| invalid(e.to_string()))?;
    value.check().map_err(invalid)?;
    Ok(Some((value, found < known)))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::fsutil::testutil::TempDir;

    fn file(dir: &TempDir, name: &str) -> PathBuf {
        dir.path().join(name)
    }

    #[test]
    fn a_missing_file_is_the_defaults_and_nothing_is_written() {
        let dir = TempDir::new();
        let slot = Slot::<Settings>::open(dir.path());
        assert_eq!(slot.value(), &Settings::default());
        assert_eq!(slot.problem(), None);
        assert!(!file(&dir, "settings.toml").exists());
    }

    #[test]
    fn a_value_written_comes_back_with_private_modes() {
        let dir = TempDir::new();
        let sub = dir.path().join("kanata-gui");
        let wanted = Settings {
            port: Some(21_000),
            kanata: Some("/opt/kanata".into()),
            layout: Some(LayoutId::Abnt2),
            custom_layout: Some("corne".to_owned()),
            follow_layer: true,
            keyboards: vec![Claim {
                name: "Keychron K2".into(),
                instance: 1,
                port: 21_001,
            }],
        };
        let mut slot = Slot::<Settings>::open(&sub);
        slot.set(wanted.clone()).unwrap();
        let again = Slot::<Settings>::open(&sub);
        assert_eq!(again.value(), &wanted);
        assert_eq!(again.problem(), None);
        let text = fs::read_to_string(sub.join("settings.toml")).unwrap();
        assert!(text.starts_with("version = 2\n"), "{text}");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&sub), 0o700);
        assert_eq!(mode(&sub.join("settings.toml")), 0o600);
    }

    #[test]
    fn state_round_trips_and_default_keys_are_left_out() {
        let dir = TempDir::new();
        let mut slot = Slot::<State>::open(dir.path());
        slot.set(State {
            active_preset: Some("work".into()),
            kept: vec!["home".into()],
            autostart: true,
            instances: [("1".to_owned(), "games".to_owned())].into(),
        })
        .unwrap();
        assert!(Slot::<State>::open(dir.path()).value().autostart);
        assert_eq!(
            Slot::<State>::open(dir.path()).value().kept,
            vec!["home".to_owned()]
        );
        assert_eq!(
            Slot::<State>::open(dir.path())
                .value()
                .active_preset
                .as_deref(),
            Some("work")
        );
        let mut slot = Slot::<Settings>::open(dir.path());
        slot.set(Settings {
            layout: Some(LayoutId::Iso),
            ..Settings::default()
        })
        .unwrap();
        let text = fs::read_to_string(file(&dir, "settings.toml")).unwrap();
        assert_eq!(text, "version = 2\nlayout = \"iso\"\n");
    }

    #[test]
    fn the_window_state_round_trips_and_a_zero_size_is_refused() {
        let dir = TempDir::new();
        let mut slot = Slot::<WindowState>::open(dir.path());
        let wanted = WindowState {
            width: Some(900),
            height: Some(600),
            maximized: true,
        };
        slot.set(wanted).unwrap();
        assert_eq!(Slot::<WindowState>::open(dir.path()).value(), &wanted);
        let text = fs::read_to_string(file(&dir, "state.toml")).unwrap();
        assert_eq!(
            text,
            "version = 1\nwidth = 900\nheight = 600\nmaximized = true\n"
        );
        let zero = WindowState {
            width: Some(0),
            ..wanted
        };
        assert!(matches!(slot.set(zero), Err(Problem::Invalid { .. })));
        assert_eq!(slot.value(), &wanted);
    }

    #[test]
    fn a_value_equal_to_the_current_one_writes_nothing() {
        let dir = TempDir::new();
        let mut slot = Slot::<Settings>::open(dir.path());
        slot.set(Settings::default()).unwrap();
        assert!(!file(&dir, "settings.toml").exists());
    }

    #[test]
    fn unknown_keys_are_ignored_and_missing_keys_take_the_default() {
        let dir = TempDir::new();
        fs::write(
            file(&dir, "settings.toml"),
            "version = 1\nport = 22000\nfuture = { a = 1 }\n",
        )
        .unwrap();
        let slot = Slot::<Settings>::open(dir.path());
        assert_eq!(slot.problem(), None);
        assert_eq!(slot.value().port, Some(22_000));
        assert_eq!(slot.value().layout, None);
    }

    #[test]
    fn a_newer_version_is_reported_and_never_overwritten() {
        let dir = TempDir::new();
        let text = "version = 3\nport = 22000\nnew_key = true\n";
        fs::write(file(&dir, "settings.toml"), text).unwrap();
        let mut slot = Slot::<Settings>::open(dir.path());
        assert_eq!(
            slot.problem(),
            Some(&Problem::Newer {
                path: file(&dir, "settings.toml"),
                found: 3,
                known: 2
            })
        );
        assert_eq!(slot.value(), &Settings::default());
        slot.set(Settings {
            port: Some(23_000),
            ..Settings::default()
        })
        .unwrap();
        assert_eq!(slot.value().port, Some(23_000));
        assert_eq!(
            fs::read_to_string(file(&dir, "settings.toml")).unwrap(),
            text
        );
    }

    #[test]
    fn a_file_that_cannot_be_trusted_is_reported_with_defaults_and_left_alone() {
        let cases = [
            ("not = [toml", "NotToml"),
            ("port = 1\n", "BadVersion"),
            ("version = \"1\"\n", "BadVersion"),
            ("version = 0\n", "BadVersion"),
            ("version = 1\nport = \"x\"\n", "Invalid"),
            ("version = 1\nport = 70000\n", "Invalid"),
            ("version = 1\nport = 0\n", "Invalid"),
            ("version = 1\nkanata = \"\"\n", "Invalid"),
            ("version = 1\nlayout = \"dvorak\"\n", "Invalid"),
        ];
        for (text, kind) in cases {
            let dir = TempDir::new();
            fs::write(file(&dir, "settings.toml"), text).unwrap();
            let mut slot = Slot::<Settings>::open(dir.path());
            let problem = slot.problem().unwrap_or_else(|| panic!("{text}"));
            assert!(
                format!("{problem:?}").starts_with(kind),
                "{text}: {problem:?}"
            );
            assert_eq!(problem.path(), file(&dir, "settings.toml"));
            assert_eq!(slot.value(), &Settings::default());
            slot.set(Settings {
                port: Some(23_000),
                ..Settings::default()
            })
            .unwrap();
            assert_eq!(
                fs::read_to_string(file(&dir, "settings.toml")).unwrap(),
                text
            );
        }
    }

    #[test]
    fn an_unreadable_file_is_reported() {
        let dir = TempDir::new();
        // a directory where the file should be cannot be read as one
        fs::create_dir(file(&dir, "settings.toml")).unwrap();
        let slot = Slot::<Settings>::open(dir.path());
        assert!(matches!(slot.problem(), Some(Problem::Unreadable { .. })));
    }

    #[test]
    fn a_failed_write_is_reported_and_the_value_stays() {
        let dir = TempDir::new();
        let mut slot = Slot::<Settings>::open(&file(&dir, "blocked"));
        // the directory is a file by now, so it cannot be created
        fs::write(file(&dir, "blocked"), "").unwrap();
        let problem = slot
            .set(Settings {
                port: Some(23_000),
                ..Settings::default()
            })
            .unwrap_err();
        assert!(matches!(problem, Problem::Unwritable { .. }));
        assert_eq!(slot.value().port, Some(23_000));
    }

    #[test]
    fn a_port_zero_or_an_empty_path_is_refused_and_not_taken() {
        let dir = TempDir::new();
        let mut slot = Slot::<Settings>::open(dir.path());
        for bad in [
            Settings {
                port: Some(0),
                ..Settings::default()
            },
            Settings {
                kanata: Some(PathBuf::new()),
                ..Settings::default()
            },
        ] {
            assert!(matches!(slot.set(bad), Err(Problem::Invalid { .. })));
            assert_eq!(slot.value(), &Settings::default());
        }
        assert!(!file(&dir, "settings.toml").exists());
    }

    #[test]
    fn a_repeat_after_a_failed_write_tries_again() {
        let dir = TempDir::new();
        let sub = file(&dir, "sub");
        let mut slot = Slot::<Settings>::open(&sub);
        let wanted = Settings {
            port: Some(23_000),
            ..Settings::default()
        };
        // a file where the directory should be makes the write fail
        fs::write(&sub, "").unwrap();
        assert!(matches!(
            slot.set(wanted.clone()),
            Err(Problem::Unwritable { .. })
        ));
        fs::remove_file(&sub).unwrap();
        slot.set(wanted.clone()).unwrap();
        assert_eq!(Slot::<Settings>::open(&sub).value(), &wanted);
    }

    /// A test document at version 3: v1 had `name`, v2 renamed it to `title`, v3 added `count` as a string
    /// that became an integer.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    struct Fixture {
        title: String,
        count: u8,
    }

    impl Document for Fixture {
        const FILE: &'static str = "fixture.toml";
        const STEPS: &'static [Step] = &[
            |t| {
                if let Some(name) = t.remove("name") {
                    t.insert("title".into(), name);
                }
            },
            |t| {
                if let Some(toml::Value::String(s)) = t.get("count") {
                    let n = s.parse().unwrap_or(0);
                    t.insert("count".into(), toml::Value::Integer(n));
                }
            },
        ];
    }

    #[test]
    fn an_old_file_migrates_step_by_step_and_the_first_save_keeps_a_backup() {
        let dir = TempDir::new();
        let old = "version = 1\nname = \"x\"\ncount = \"4\"\n";
        fs::write(file(&dir, "fixture.toml"), old).unwrap();
        let mut slot = Slot::<Fixture>::open(dir.path());
        assert_eq!(slot.problem(), None);
        let want = Fixture {
            title: "x".into(),
            count: 4,
        };
        assert_eq!(slot.value(), &want);
        // reading rewrote nothing
        assert_eq!(fs::read_to_string(file(&dir, "fixture.toml")).unwrap(), old);

        slot.set(Fixture {
            count: 5,
            ..want.clone()
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(file(&dir, "fixture.toml.bak")).unwrap(),
            old
        );
        let mode = fs::metadata(file(&dir, "fixture.toml.bak"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(file(&dir, "fixture.toml")).unwrap(),
            "version = 3\ntitle = \"x\"\ncount = 5\n"
        );

        // a later save keeps the first backup
        slot.set(Fixture { count: 6, ..want }).unwrap();
        assert_eq!(
            fs::read_to_string(file(&dir, "fixture.toml.bak")).unwrap(),
            old
        );
    }

    #[test]
    fn a_file_from_the_middle_version_runs_only_the_later_steps() {
        let dir = TempDir::new();
        fs::write(
            file(&dir, "fixture.toml"),
            "version = 2\ntitle = \"t\"\ncount = \"7\"\n",
        )
        .unwrap();
        let slot = Slot::<Fixture>::open(dir.path());
        assert_eq!(
            slot.value(),
            &Fixture {
                title: "t".into(),
                count: 7
            }
        );
    }

    /// ADR 0029: a version 1 file has no claims and reads as version 2 with none; a file with one keyboard in two claims, or
    /// one instance or port in two, cannot be trusted.
    #[test]
    fn claims_migrate_from_version_1_and_a_keyboard_claimed_twice_is_refused() {
        let dir = TempDir::new();
        fs::write(file(&dir, "settings.toml"), "version = 1\nport = 22000\n").unwrap();
        let slot = Slot::<Settings>::open(dir.path());
        assert_eq!(slot.problem(), None);
        assert_eq!(slot.value().keyboards, Vec::new());
        assert_eq!(slot.value().instances(), [InstanceId::Default]);
        let claim = |name: &str, instance: u32, port: u16| {
            format!("[[keyboards]]\nname = \"{name}\"\ninstance = {instance}\nport = {port}\n")
        };
        for (claims, bad) in [
            (claim("K2", 1, 21001) + &claim("Mx", 2, 21002), false),
            (claim("K2", 1, 21001) + &claim("K2", 2, 21002), true),
            (claim("K2", 1, 21001) + &claim("Mx", 1, 21002), true),
            (claim("K2", 1, 21001) + &claim("Mx", 2, 21001), true),
            (claim("K2", 0, 21001), true),
            // the default instance's port
            (claim("K2", 1, 22000), true),
        ] {
            let dir = TempDir::new();
            fs::write(
                file(&dir, "settings.toml"),
                format!("version = 2\nport = 22000\n{claims}"),
            )
            .unwrap();
            let slot = Slot::<Settings>::open(dir.path());
            assert_eq!(
                matches!(slot.problem(), Some(Problem::Invalid { .. })),
                bad,
                "{claims}"
            );
            if !bad {
                assert_eq!(
                    slot.value().instances(),
                    [
                        InstanceId::Default,
                        InstanceId::Keyboard(1),
                        InstanceId::Keyboard(2)
                    ]
                );
                assert_eq!(
                    slot.value().claim(InstanceId::Keyboard(2)).map(|c| c.port),
                    Some(21002)
                );
            }
        }
    }

    #[test]
    fn each_instance_has_its_active_preset() {
        let mut state = State::default();
        state.set_active(InstanceId::Default, Some("work".into()));
        state.set_active(InstanceId::Keyboard(1), Some("games".into()));
        assert_eq!(state.active(InstanceId::Default), Some("work"));
        assert_eq!(state.active(InstanceId::Keyboard(1)), Some("games"));
        assert_eq!(state.active(InstanceId::Keyboard(2)), None);
        let dir = TempDir::new();
        let mut slot = Slot::<State>::open(dir.path());
        slot.set(state.clone()).unwrap();
        let text = fs::read_to_string(file(&dir, "state.toml")).unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert!(text.contains("[instances]\n1 = \"games\"\n"), "{text}");
        assert_eq!(Slot::<State>::open(dir.path()).value(), &state);
        state.set_active(InstanceId::Keyboard(1), None);
        assert_eq!(state.instances, BTreeMap::new());
    }
}
