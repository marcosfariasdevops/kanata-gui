//! The move from the single unit `kanata-gui-kanata.service` and its `active.kbd` to the default instance of the template
//! ([ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md), "Migration from the single unit").
//!
//! It waits while a revert record is pending: that record is the old unit's, and its revert puts back `active.kbd` and
//! restarts the old unit. Each step looks at what is done already, so a start after a crash runs the rest. Until the last
//! step the old unit file and its config both stay, and the new instance's config exists before the instance is enabled.

use std::fs;
use std::io;
use std::path::Path;

use super::{
    Action, LEGACY_UNIT_NAME, Scope, Service, ServiceError, Status, Systemd, UinputAccess,
    UnitSpec, is_enabled_state,
};
use crate::activate::{ACTIVE_FILE, active_file};
use crate::fsutil;
use crate::instance::InstanceId;
use crate::revert;

/// What the migration did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Migration {
    /// There is nothing of the old unit: nothing to do.
    NotNeeded,
    /// A revert record is pending, which is the old unit's: the migration runs once it is answered.
    Deferred,
    /// The old unit is gone and the default instance has taken its place.
    Done,
}

/// Whether an `ActiveState` is a unit that runs or is on its way to.
fn up(active_state: &str) -> bool {
    matches!(active_state, "active" | "activating" | "reloading")
}

/// Removes `path`; one that is not there is already gone.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Moves from the old unit to the default instance of `service` (which must be the default instance's), whose template and
/// drop-in `spec` describes: the old port and the kanata binary found now. `state_dir` holds the old `active.kbd`.
///
/// # Errors
/// The first step that failed; the next call goes on from what is done.
pub fn migrate<S: Systemd, T: Systemd>(
    service: &Service<S>,
    systemd: &T,
    spec: &UnitSpec,
    uinput: &UinputAccess,
) -> Result<Migration, ServiceError> {
    let state_dir = spec.state_dir.as_path();
    let old_file = service.unit_dir().join(LEGACY_UNIT_NAME);
    let old_config = state_dir.join(ACTIVE_FILE);
    let new_config = state_dir.join(active_file(InstanceId::Default));
    if !old_file.exists() {
        // a crash after the old unit file went leaves only the old config to remove
        if old_config.exists() && new_config.exists() {
            remove(&old_config)?;
            return Ok(Migration::Done);
        }
        return Ok(Migration::NotNeeded);
    }
    // a record that cannot be read is not taken for none: its revert may still need the old unit
    if !matches!(revert::read(state_dir), Ok(None)) {
        return Ok(Migration::Deferred);
    }
    // 1. what the old unit was doing; after a crash in step 3 the new instance already does it
    let old = systemd.properties(Scope::User, LEGACY_UNIT_NAME)?;
    let new = systemd.properties(Scope::User, &service.unit())?;
    let enabled = is_enabled_state(&old.unit_file_state) || is_enabled_state(&new.unit_file_state);
    let active = up(&old.active_state) || up(&new.active_state);
    // 2. the new config first, then the template and the drop-in with the old port
    if !new_config.exists()
        && let Ok(text) = fs::read(&old_config)
    {
        fsutil::ensure_private_dir(state_dir)?;
        fsutil::write_atomic(&new_config, &text)?;
    }
    // 3. the instance takes the old unit's place
    service.install(spec)?;
    if enabled {
        systemd.action(Scope::User, Action::Enable, &service.unit())?;
    }
    if up(&old.active_state) {
        systemd.action(Scope::User, Action::Stop, LEGACY_UNIT_NAME)?;
    }
    if active
        && new_config.exists()
        && service.status()? != Status::Running
        && let Err(e) = service.start(spec, uinput)
    {
        // the old unit is started again rather than leave both stopped; the next start of the session moves it again
        if up(&old.active_state)
            && let Err(again) = systemd.action(Scope::User, Action::Start, LEGACY_UNIT_NAME)
        {
            crate::log::error(&format!("the old unit did not start again: {again}"));
        }
        return Err(e);
    }
    if is_enabled_state(&old.unit_file_state) {
        systemd.action(Scope::User, Action::Disable, LEGACY_UNIT_NAME)?;
    }
    // 4. last, the old unit and its config
    remove(&old_file)?;
    systemd.daemon_reload(Scope::User)?;
    remove(&old_config)?;
    Ok(Migration::Done)
}

#[cfg(test)]
mod tests {
    use super::super::fake::FakeSystemd;
    use super::*;
    use crate::service::{UNIT_NAME, unit};

    struct Rig {
        dir: std::path::PathBuf,
        fake: FakeSystemd,
    }

    impl Rig {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("kanata-gui-migrate-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("units")).unwrap();
            fs::create_dir_all(dir.join("state")).unwrap();
            Self {
                fake: FakeSystemd::with_unit_dir(&dir.join("units")),
                dir,
            }
        }
        fn service(&self) -> Service<&FakeSystemd> {
            Service::new(&self.fake, self.dir.join("units"))
        }
        fn spec(&self) -> UnitSpec {
            UnitSpec {
                binary: "/usr/bin/kanata".into(),
                state_dir: self.dir.join("state"),
                port: 21000,
            }
        }
        /// The old unit, enabled and running on its active.kbd.
        fn old_unit(&self, enabled: bool, active: bool) {
            unit::write_atomic(
                &self.dir.join("units"),
                LEGACY_UNIT_NAME,
                "[Service]\nExecStart=/usr/bin/kanata\n",
            )
            .unwrap();
            fs::write(self.dir.join("state").join(ACTIVE_FILE), "(defsrc a)").unwrap();
            self.fake.daemon_reload(Scope::User).unwrap();
            if enabled {
                self.fake
                    .action(Scope::User, Action::Enable, LEGACY_UNIT_NAME)
                    .unwrap();
            }
            if active {
                self.fake
                    .action(Scope::User, Action::Start, LEGACY_UNIT_NAME)
                    .unwrap();
            }
            self.fake.clear_calls();
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_running_enabled_old_unit_becomes_the_default_instance() {
        let rig = Rig::new("running");
        rig.old_unit(true, true);
        let service = rig.service();
        let done = migrate(&service, &rig.fake, &rig.spec(), &UinputAccess::Ready).unwrap();
        assert_eq!(done, Migration::Done);
        let state = rig.dir.join("state");
        assert_eq!(
            fs::read_to_string(state.join("active@default.kbd")).unwrap(),
            "(defsrc a)"
        );
        assert!(!state.join(ACTIVE_FILE).exists());
        assert!(!rig.dir.join("units").join(LEGACY_UNIT_NAME).exists());
        assert_eq!(service.status().unwrap(), Status::Running);
        assert!(service.is_enabled().unwrap());
        let calls = rig.fake.calls();
        let at = |what: &str| {
            calls
                .iter()
                .position(|c| c == what)
                .unwrap_or_else(|| panic!("{what} in {calls:?}"))
        };
        assert!(
            at(&format!("user enable {UNIT_NAME}")) < at("user stop kanata-gui-kanata.service")
        );
        assert!(at("user stop kanata-gui-kanata.service") < at(&format!("user start {UNIT_NAME}")));
        assert!(
            at(&format!("user start {UNIT_NAME}")) < at("user disable kanata-gui-kanata.service")
        );
        // nothing is left to do
        assert_eq!(
            migrate(&service, &rig.fake, &rig.spec(), &UinputAccess::Ready).unwrap(),
            Migration::NotNeeded
        );
    }

    #[test]
    fn a_failed_start_of_the_instance_starts_the_old_unit_again() {
        let rig = Rig::new("failed-start");
        rig.old_unit(true, true);
        rig.fake.set_crashing(true);
        let service = rig.service();
        assert!(migrate(&service, &rig.fake, &rig.spec(), &UinputAccess::Ready).is_err());
        let calls = rig.fake.calls();
        let stop = calls
            .iter()
            .position(|c| c == "user stop kanata-gui-kanata.service");
        let again = calls
            .iter()
            .rposition(|c| c == "user start kanata-gui-kanata.service");
        assert_ne!(stop, None, "{calls:?}");
        assert!(again > stop, "{calls:?}");
        // the old unit stays, so the next start moves it again
        assert!(rig.dir.join("units").join(LEGACY_UNIT_NAME).exists());
        assert!(rig.dir.join("state").join(ACTIVE_FILE).exists());
    }

    #[test]
    fn a_stopped_disabled_old_unit_leaves_the_instance_stopped() {
        let rig = Rig::new("stopped");
        rig.old_unit(false, false);
        let service = rig.service();
        migrate(&service, &rig.fake, &rig.spec(), &UinputAccess::Ready).unwrap();
        assert_eq!(service.status().unwrap(), Status::Stopped);
        assert!(!service.is_enabled().unwrap());
    }

    #[test]
    fn a_pending_record_defers_it_and_touches_nothing() {
        let rig = Rig::new("deferred");
        rig.old_unit(true, true);
        fs::write(
            rig.dir.join("state").join(revert::RECORD_FILE),
            "version = 1\nactive = \"/x\"\nwas_active = true\nclass = \"restart\"\nport = 1\n",
        )
        .unwrap();
        let service = rig.service();
        assert_eq!(
            migrate(&service, &rig.fake, &rig.spec(), &UinputAccess::Ready).unwrap(),
            Migration::Deferred
        );
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
        assert!(rig.dir.join("units").join(LEGACY_UNIT_NAME).exists());
    }

    #[test]
    fn a_crash_before_the_old_config_went_is_finished_at_the_next_start() {
        let rig = Rig::new("crash");
        let state = rig.dir.join("state");
        fs::write(state.join(ACTIVE_FILE), "old").unwrap();
        fs::write(state.join("active@default.kbd"), "old").unwrap();
        assert_eq!(
            migrate(&rig.service(), &rig.fake, &rig.spec(), &UinputAccess::Ready).unwrap(),
            Migration::Done
        );
        assert!(!state.join(ACTIVE_FILE).exists());
        assert!(state.join("active@default.kbd").exists());
    }
}
