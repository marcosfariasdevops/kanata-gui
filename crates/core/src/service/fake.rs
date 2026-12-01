//! A fake systemd that models unit state: loading from files after `daemon-reload`, start and stop, the failed state
//! and the start limit, `reset-failed`, the emergency-exit stop, and a journal.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use super::{Action, Scope, Systemd, SystemdError, UnitProperties};

#[derive(Default)]
struct Inner {
    units: HashMap<(Scope, String), UnitProperties>,
    calls: Vec<String>,
    unit_dir: Option<PathBuf>,
    crashing: bool,
    journal: Vec<String>,
    next_pid: u32,
    unreachable: bool,
}

#[derive(Default)]
pub struct FakeSystemd(RefCell<Inner>);

pub fn props(
    active: &str,
    sub: &str,
    result: &str,
    pid: u32,
    file_state: &str,
    exec: &str,
) -> UnitProperties {
    UnitProperties {
        load_state: "loaded".into(),
        active_state: active.into(),
        sub_state: sub.into(),
        result: result.into(),
        main_pid: pid,
        unit_file_state: file_state.into(),
        exec_start: exec.into(),
    }
}

fn missing() -> UnitProperties {
    UnitProperties {
        load_state: "not-found".into(),
        ..props("inactive", "dead", "success", 0, "", "")
    }
}

impl FakeSystemd {
    /// A fake whose user units are loaded from the `.service` files in `dir` at `daemon-reload`.
    pub fn with_unit_dir(dir: &std::path::Path) -> Self {
        let fake = Self::default();
        fake.0.borrow_mut().unit_dir = Some(dir.to_path_buf());
        fake
    }

    /// Adds a unit as if it were loaded already.
    pub fn add(&self, scope: Scope, name: &str, p: UnitProperties) {
        self.0
            .borrow_mut()
            .units
            .insert((scope, name.to_owned()), p);
    }

    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub fn clear_calls(&self) {
        self.0.borrow_mut().calls.clear();
    }

    /// While set, every start of a unit makes kanata exit with an error until the start limit is hit.
    pub fn set_crashing(&self, on: bool) {
        self.0.borrow_mut().crashing = on;
    }

    pub fn set_journal(&self, lines: &[&str]) {
        self.0.borrow_mut().journal = lines.iter().map(|s| (*s).to_owned()).collect();
    }

    /// Makes every call fail as if there were no bus.
    pub fn set_unreachable(&self, on: bool) {
        self.0.borrow_mut().unreachable = on;
    }

    /// kanata ended by SIGTERM (the emergency exit): systemd counts it as a clean stop.
    pub fn emergency_exit(&self, unit: &str) {
        let mut inner = self.0.borrow_mut();
        let u = inner
            .units
            .get_mut(&(Scope::User, unit.to_owned()))
            .expect("unit exists");
        *u = UnitProperties {
            unit_file_state: u.unit_file_state.clone(),
            ..props("inactive", "dead", "success", 0, "", "")
        };
        u.load_state = "loaded".into();
    }
}

impl Systemd for FakeSystemd {
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        let mut inner = self.0.borrow_mut();
        inner
            .calls
            .push(format!("{} daemon-reload", scope_name(scope)));
        if inner.unreachable {
            return Err(SystemdError("no bus".into()));
        }
        if let (Scope::User, Some(dir)) = (scope, inner.unit_dir.clone()) {
            for entry in fs::read_dir(dir)
                .map_err(|e| SystemdError(e.to_string()))?
                .flatten()
            {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".service") && !name.starts_with('.') {
                    inner
                        .units
                        .entry((Scope::User, name))
                        .or_insert_with(|| props("inactive", "dead", "success", 0, "disabled", ""));
                }
            }
        }
        Ok(())
    }

    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        let mut inner = self.0.borrow_mut();
        let verb = format!("{action:?}")
            .to_lowercase()
            .replace("resetfailed", "reset-failed");
        inner
            .calls
            .push(format!("{} {verb} {unit}", scope_name(scope)));
        if inner.unreachable {
            return Err(SystemdError("no bus".into()));
        }
        let crashing = inner.crashing;
        inner.next_pid += 1;
        let pid = 1000 + inner.next_pid;
        let u = inner
            .units
            .get_mut(&(scope, unit.to_owned()))
            .ok_or_else(|| SystemdError(format!("Unit {unit} not found.")))?;
        match action {
            Action::Start | Action::Restart => {
                if action == Action::Start && u.active_state == "active" {
                    return Ok(());
                }
                if u.active_state == "failed" && u.result == "start-limit-hit" {
                    return Err(SystemdError(format!("Unit {unit} failed: start-limit-hit")));
                }
                if crashing {
                    // Restart=on-failure retries until StartLimitBurst, then the unit is failed
                    *u = UnitProperties {
                        unit_file_state: u.unit_file_state.clone(),
                        ..props("failed", "failed", "start-limit-hit", 0, "", "")
                    };
                    return Err(SystemdError(format!(
                        "Job for {unit} failed because of the start-limit-hit. See the journal."
                    )));
                }
                u.active_state = "active".into();
                u.sub_state = "running".into();
                u.result = "success".into();
                u.main_pid = pid;
            }
            Action::Stop => {
                u.active_state = "inactive".into();
                u.sub_state = "dead".into();
                u.result = "success".into();
                u.main_pid = 0;
            }
            Action::Enable => u.unit_file_state = "enabled".into(),
            Action::Disable => u.unit_file_state = "disabled".into(),
            Action::ResetFailed => {
                if u.active_state == "failed" {
                    u.active_state = "inactive".into();
                    u.sub_state = "dead".into();
                    u.result = "success".into();
                }
            }
        }
        Ok(())
    }

    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        let inner = self.0.borrow();
        if inner.unreachable {
            return Err(SystemdError("no bus".into()));
        }
        Ok(inner
            .units
            .get(&(scope, unit.to_owned()))
            .cloned()
            .unwrap_or_else(missing))
    }

    fn list_services(&self, scope: Scope) -> Result<Vec<String>, SystemdError> {
        let inner = self.0.borrow();
        if inner.unreachable {
            return Err(SystemdError("no bus".into()));
        }
        let mut names: Vec<String> = inner
            .units
            .keys()
            .filter(|(s, _)| *s == scope)
            .map(|(_, n)| n.clone())
            .collect();
        names.sort();
        Ok(names)
    }

    fn journal(&self, _unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        let inner = self.0.borrow();
        let skip = inner.journal.len().saturating_sub(lines);
        Ok(inner.journal[skip..].to_vec())
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::System => "system",
    }
}
