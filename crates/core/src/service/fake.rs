//! A fake systemd that models unit state: loading from files at `daemon-reload` and `NeedDaemonReload` when a
//! file changed since, start and stop, the failed state, a crashing `Type=notify` unit that is retried until the
//! start limit (driven by [`FakeSystemd::advance`]), `reset-failed`, the emergency-exit stop, a journal, and transient
//! timers on a clock of its own that fire when the test says ([`FakeSystemd::fire`]). A template (`name@.service`) is no unit;
//! its instances load from it and from their drop-ins (`name@instance.service.d/*.conf`), as systemd loads them on demand.

use std::collections::HashMap;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::{
    Action, Change, ListedUnit, Scope, Systemd, SystemdError, TransientTimer, UnitChanges,
    UnitProperties, is_enabled_state,
};

/// Where the fake's monotonic clock stands: a machine up for a while.
const BOOTED: Duration = Duration::from_secs(1000);

/// `StartLimitBurst` in the unit text.
const BURST: u32 = 5;

#[derive(Default)]
struct Inner {
    units: HashMap<(Scope, String), UnitProperties>,
    /// The text of the unit file as of the last `daemon-reload`.
    loaded_text: HashMap<String, String>,
    calls: Vec<String>,
    unit_dir: Option<PathBuf>,
    crashing: bool,
    crash_count: u32,
    journal: Vec<String>,
    next_pid: u32,
    unreachable: bool,
    fail_reload: bool,
    /// Counts reads, which are no change a watch should announce.
    batches: AtomicU32,
    /// The transient timers that wait, with when each fires on the fake's clock.
    timers: HashMap<String, (TransientTimer, Duration)>,
}

/// How many times the state was written: what a watch waits on.
#[derive(Default)]
struct Pulse {
    writes: Mutex<u64>,
    written: Condvar,
}

impl Pulse {
    fn writes(&self) -> MutexGuard<'_, u64> {
        self.writes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The state, locked; a write through it wakes the watches when it is dropped.
struct Guard<'a> {
    inner: MutexGuard<'a, Inner>,
    pulse: &'a Pulse,
    written: bool,
}

impl Deref for Guard<'_> {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.inner
    }
}

impl DerefMut for Guard<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        self.written = true;
        &mut self.inner
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if self.written {
            *self.pulse.writes() += 1;
            self.pulse.written.notify_all();
        }
    }
}

/// A watch on the fake: changes when the state was written since the last wait.
struct FakeWatch {
    pulse: Arc<Pulse>,
    seen: Mutex<u64>,
}

impl UnitChanges for FakeWatch {
    fn wait(&self, timeout: Duration) -> Change {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let (writes, _) = self
            .pulse
            .written
            .wait_timeout_while(self.pulse.writes(), timeout, |writes| *writes == *seen)
            .unwrap_or_else(PoisonError::into_inner);
        if *writes == *seen {
            return Change::Quiet;
        }
        *seen = *writes;
        Change::Changed
    }
}

#[derive(Default)]
pub struct FakeSystemd(Mutex<Inner>, Arc<Pulse>);

/// A loaded unit with the given state.
#[must_use]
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
        ..UnitProperties::default()
    }
}

fn missing(name: &str) -> UnitProperties {
    UnitProperties {
        id: name.into(),
        load_state: "not-found".into(),
        active_state: "inactive".into(),
        sub_state: "dead".into(),
        result: "success".into(),
        ..UnitProperties::default()
    }
}

/// The template an instance name is made of: `a@b.service` is `a@.service`'s; `None` for a name that is no instance.
fn template_of(name: &str) -> Option<String> {
    let (prefix, rest) = name.split_once('@')?;
    let instance = rest.strip_suffix(".service")?;
    (!instance.is_empty()).then(|| format!("{prefix}@.service"))
}

/// What a user unit is loaded from in `dir`: its own file, or for an instance its template's text followed by its
/// drop-ins' in name order. `None` when there is no such file.
fn source(dir: &std::path::Path, name: &str) -> Option<String> {
    if let Ok(text) = fs::read_to_string(dir.join(name)) {
        return Some(text);
    }
    let mut text = fs::read_to_string(dir.join(template_of(name)?)).ok()?;
    let mut dropins: Vec<PathBuf> = match fs::read_dir(dir.join(format!("{name}.d"))) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "conf"))
            .collect(),
        Err(_) => Vec::new(),
    };
    dropins.sort();
    for path in dropins {
        text.push_str(&fs::read_to_string(path).unwrap_or_default());
    }
    Some(text)
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::System => "system",
    }
}

impl FakeSystemd {
    /// The state; a test that panicked while holding it leaves it as it was.
    fn inner(&self) -> Guard<'_> {
        Guard {
            inner: self.0.lock().unwrap_or_else(PoisonError::into_inner),
            pulse: &self.1,
            written: false,
        }
    }

    /// A fake whose user units are loaded from the `.service` files in `dir` at `daemon-reload`.
    #[must_use]
    pub fn with_unit_dir(dir: &std::path::Path) -> Self {
        let fake = Self::default();
        fake.inner().unit_dir = Some(dir.to_path_buf());
        fake
    }

    /// Adds a unit as if it were loaded already.
    pub fn add(&self, scope: Scope, name: &str, mut p: UnitProperties) {
        name.clone_into(&mut p.id);
        self.inner().units.insert((scope, name.to_owned()), p);
    }

    pub fn calls(&self) -> Vec<String> {
        self.inner().calls.clone()
    }

    pub fn clear_calls(&self) {
        self.inner().calls.clear();
    }

    /// How many `properties_many` calls were made.
    pub fn batches(&self) -> u32 {
        self.inner().batches.load(Ordering::Relaxed)
    }

    /// While set, kanata exits with an error each time it is started.
    pub fn set_crashing(&self, on: bool) {
        self.inner().crashing = on;
    }

    pub fn set_journal(&self, lines: &[&str]) {
        self.inner().journal = lines.iter().map(|s| (*s).to_owned()).collect();
    }

    /// Makes every call fail as if there were no bus.
    pub fn set_unreachable(&self, on: bool) {
        self.inner().unreachable = on;
    }

    /// The next `daemon-reload` fails once.
    pub fn fail_next_reload(&self) {
        self.inner().fail_reload = true;
    }

    /// Time passes: every unit waiting in `auto-restart` is started again. While kanata keeps crashing the
    /// attempts count towards the start limit and the unit ends `failed` with `start-limit-hit`; once it no
    /// longer crashes the unit becomes active.
    pub fn advance(&self) {
        let mut inner = self.inner();
        let crashing = inner.crashing;
        inner.next_pid += 1;
        let pid = 1000 + inner.next_pid;
        let mut count = inner.crash_count;
        let waiting = inner
            .units
            .values_mut()
            .filter(|u| u.active_state == "activating" && u.sub_state == "auto-restart");
        for u in waiting {
            if crashing {
                count += 1;
                if count >= BURST {
                    u.active_state = "failed".into();
                    u.sub_state = "failed".into();
                    u.result = "start-limit-hit".into();
                }
            } else {
                u.active_state = "active".into();
                u.sub_state = "running".into();
                u.result = "success".into();
                u.main_pid = pid;
            }
        }
        inner.crash_count = count;
    }

    /// Where the fake's `CLOCK_MONOTONIC` stands; it does not move.
    #[must_use]
    pub fn monotonic(&self) -> Duration {
        BOOTED
    }

    /// The transient timer `timer` fires: it is unloaded with its service, as `RemainAfterElapse=false` and
    /// `CollectMode=inactive-or-failed` make them once the service ran. Returns what the service was to run, for the test
    /// to run it; `None` when no such timer waits.
    pub fn fire(&self, timer: &str) -> Option<TransientTimer> {
        let mut inner = self.inner();
        let (t, _) = inner.timers.remove(timer)?;
        inner.units.remove(&(Scope::User, t.timer.clone()));
        inner.units.remove(&(Scope::User, t.service.clone()));
        Some(t)
    }

    /// kanata ended by SIGTERM (the emergency exit): systemd counts it as a clean stop.
    ///
    /// # Panics
    /// When `unit` is not a loaded user unit.
    pub fn emergency_exit(&self, unit: &str) {
        let mut inner = self.inner();
        let u = inner
            .units
            .get_mut(&(Scope::User, unit.to_owned()))
            .expect("unit exists");
        u.active_state = "inactive".into();
        u.sub_state = "dead".into();
        u.result = "success".into();
        u.main_pid = 0;
    }

    fn check_bus(&self) -> Result<(), SystemdError> {
        if self.inner().unreachable {
            return Err(SystemdError("no bus".into()));
        }
        Ok(())
    }

    fn lookup(&self, scope: Scope, unit: &str) -> UnitProperties {
        let inner = self.inner();
        let mut p = inner
            .units
            .get(&(scope, unit.to_owned()))
            .cloned()
            .or_else(|| instance_of_loaded(&inner, scope, unit))
            .unwrap_or_else(|| missing(unit));
        // an instance that is not loaded yet loads on demand from what its template and drop-ins say now: no reload is due
        if let (Scope::User, Some(dir), Some(loaded)) =
            (scope, &inner.unit_dir, inner.loaded_text.get(unit))
            && let Some(text) = source(dir, unit)
        {
            p.need_daemon_reload = &text != loaded;
        }
        p
    }
}

/// An instance of a loaded template that nothing started yet: systemd loads it on demand, stopped and disabled.
fn instance_of_loaded(inner: &Inner, scope: Scope, unit: &str) -> Option<UnitProperties> {
    let template = template_of(unit)?;
    (scope == Scope::User && inner.loaded_text.contains_key(&template)).then(|| UnitProperties {
        id: unit.to_owned(),
        ..props("inactive", "dead", "success", 0, "disabled", "")
    })
}

impl Systemd for FakeSystemd {
    fn watch_unit(
        &self,
        _scope: Scope,
        _unit: &str,
    ) -> Result<Option<Box<dyn UnitChanges>>, SystemdError> {
        self.check_bus()?;
        let seen = *self.1.writes();
        Ok(Some(Box::new(FakeWatch {
            pulse: self.1.clone(),
            seen: Mutex::new(seen),
        })))
    }

    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        self.check_bus()?;
        let mut inner = self.inner();
        inner
            .calls
            .push(format!("{} daemon-reload", scope_name(scope)));
        if std::mem::take(&mut inner.fail_reload) {
            return Err(SystemdError("Failed to reload daemon".into()));
        }
        if let (Scope::User, Some(dir)) = (scope, inner.unit_dir.clone()) {
            // a unit loaded from a file whose file is gone is unloaded, as systemd does at a reload; so is an instance whose
            // template is gone
            let gone: Vec<String> = inner
                .loaded_text
                .keys()
                .filter(|name| source(&dir, name).is_none())
                .cloned()
                .collect();
            for name in gone {
                inner.loaded_text.remove(&name);
                inner.units.remove(&(Scope::User, name));
            }
            let instances: Vec<String> = inner
                .units
                .keys()
                .filter(|(s, name)| *s == Scope::User && template_of(name).is_some())
                .map(|(_, name)| name.clone())
                .collect();
            for name in instances {
                if source(&dir, &name).is_none() {
                    inner.units.remove(&(Scope::User, name));
                }
            }
            for entry in fs::read_dir(&dir)
                .map_err(|e| SystemdError(e.to_string()))?
                .flatten()
            {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(instance) = name.strip_suffix(".d")
                    && template_of(instance).is_some()
                    && let Some(text) = source(&dir, instance)
                {
                    // an instance with drop-ins of its own is loaded, as a reference to it would load it
                    inner.loaded_text.insert(instance.to_owned(), text);
                    inner
                        .units
                        .entry((Scope::User, instance.to_owned()))
                        .or_insert_with(|| UnitProperties {
                            id: instance.to_owned(),
                            ..props("inactive", "dead", "success", 0, "disabled", "")
                        });
                    continue;
                }
                if !name.ends_with(".service") || name.starts_with('.') {
                    continue;
                }
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                if name.ends_with("@.service") {
                    // a template is no unit: its instances are
                    inner.loaded_text.insert(name, text);
                    continue;
                }
                inner.loaded_text.insert(name.clone(), text);
                inner
                    .units
                    .entry((Scope::User, name.clone()))
                    .or_insert_with(|| UnitProperties {
                        id: name,
                        ..props("inactive", "dead", "success", 0, "disabled", "")
                    });
            }
            // every loaded instance takes what its files say now
            let loaded: Vec<String> = inner
                .units
                .keys()
                .filter(|(s, name)| *s == Scope::User && template_of(name).is_some())
                .map(|(_, name)| name.clone())
                .collect();
            for name in loaded {
                if let Some(text) = source(&dir, &name) {
                    inner.loaded_text.insert(name, text);
                }
            }
        }
        Ok(())
    }

    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        self.check_bus()?;
        let mut inner = self.inner();
        let verb = match action {
            Action::ResetFailed => "reset-failed".to_owned(),
            other => format!("{other:?}").to_lowercase(),
        };
        inner
            .calls
            .push(format!("{} {verb} {unit}", scope_name(scope)));
        if action == Action::Stop
            && let Some((t, _)) = inner.timers.remove(unit)
        {
            // stopping a waiting transient timer unloads it and its service
            inner.units.remove(&(Scope::User, t.timer));
            inner.units.remove(&(Scope::User, t.service));
            return Ok(());
        }
        if !inner.units.contains_key(&(scope, unit.to_owned()))
            && let Some(p) = instance_of_loaded(&inner, scope, unit)
        {
            // an instance loads on demand, from its template and drop-ins as they are now
            if let Some(text) = inner.unit_dir.clone().and_then(|dir| source(&dir, unit)) {
                inner.loaded_text.insert(unit.to_owned(), text);
            }
            inner.units.insert((scope, unit.to_owned()), p);
        }
        let crashing = inner.crashing;
        inner.next_pid += 1;
        let pid = 1000 + inner.next_pid;
        let mut count = inner.crash_count;
        let u = inner
            .units
            .get_mut(&(scope, unit.to_owned()))
            .ok_or_else(|| SystemdError(format!("Unit {unit} not found.")))?;
        let result = match action {
            Action::Start | Action::Restart => {
                if action == Action::Start && u.active_state == "active" {
                    return Ok(());
                }
                if u.active_state == "failed" && u.result == "start-limit-hit" {
                    return Err(SystemdError(format!(
                        "Job for {unit} failed because of the start-limit-hit."
                    )));
                }
                if crashing {
                    // Type=notify: kanata exits before READY, the start job fails, and Restart=on-failure
                    // schedules the next try; the unit waits in activating (auto-restart)
                    count = 1;
                    u.active_state = "activating".into();
                    u.sub_state = "auto-restart".into();
                    u.result = "exit-code".into();
                    u.main_pid = 0;
                    Err(SystemdError(format!(
                        "Job for {unit} failed because the control process exited with error code."
                    )))
                } else {
                    u.active_state = "active".into();
                    u.sub_state = "running".into();
                    u.result = "success".into();
                    u.main_pid = pid;
                    Ok(())
                }
            }
            Action::Stop => {
                count = 0;
                u.active_state = "inactive".into();
                u.sub_state = "dead".into();
                u.result = "success".into();
                u.main_pid = 0;
                Ok(())
            }
            Action::Enable => {
                u.unit_file_state = "enabled".into();
                Ok(())
            }
            Action::Disable => {
                u.unit_file_state = "disabled".into();
                Ok(())
            }
            Action::ResetFailed => {
                if u.active_state == "failed" {
                    count = 0;
                    u.active_state = "inactive".into();
                    u.sub_state = "dead".into();
                    u.result = "success".into();
                }
                Ok(())
            }
        };
        inner.crash_count = count;
        result
    }

    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        self.check_bus()?;
        Ok(self.lookup(scope, unit))
    }

    fn properties_many(
        &self,
        scope: Scope,
        units: &[String],
    ) -> Result<Vec<UnitProperties>, SystemdError> {
        self.check_bus()?;
        self.inner().batches.fetch_add(1, Ordering::Relaxed);
        Ok(units.iter().map(|u| self.lookup(scope, u)).collect())
    }

    fn list_services(&self, scope: Scope) -> Result<Vec<ListedUnit>, SystemdError> {
        self.check_bus()?;
        let inner = self.inner();
        let mut out: Vec<ListedUnit> = inner
            .units
            .iter()
            .filter(|((s, _), _)| *s == scope)
            .map(|((_, name), p)| ListedUnit {
                name: name.clone(),
                active: matches!(
                    p.active_state.as_str(),
                    "active" | "activating" | "reloading"
                ),
                enabled: is_enabled_state(&p.unit_file_state),
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn journal(&self, _unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        let inner = self.inner();
        let skip = inner.journal.len().saturating_sub(lines);
        Ok(inner.journal[skip..].to_vec())
    }

    fn start_transient_timer(&self, timer: &TransientTimer) -> Result<(), SystemdError> {
        self.check_bus()?;
        let mut inner = self.inner();
        inner
            .calls
            .push(format!("user start-transient {}", timer.timer));
        for name in [&timer.timer, &timer.service] {
            if inner.units.contains_key(&(Scope::User, name.clone())) {
                return Err(SystemdError(format!(
                    "Unit {name} was already loaded or has a fragment file."
                )));
            }
        }
        let mut waiting = props("active", "waiting", "success", 0, "transient", "");
        timer.timer.clone_into(&mut waiting.id);
        let mut service = props("inactive", "dead", "success", 0, "transient", "");
        timer.service.clone_into(&mut service.id);
        inner
            .units
            .insert((Scope::User, timer.timer.clone()), waiting);
        inner
            .units
            .insert((Scope::User, timer.service.clone()), service);
        inner
            .timers
            .insert(timer.timer.clone(), (timer.clone(), BOOTED + timer.after));
        Ok(())
    }

    fn next_elapse(&self, timer: &str) -> Result<Option<Duration>, SystemdError> {
        self.check_bus()?;
        Ok(self.inner().timers.get(timer).map(|(_, at)| *at))
    }
}

impl FakeSystemd {
    /// The transient timer `timer` as it was made, while it waits.
    #[must_use]
    pub fn timer(&self, timer: &str) -> Option<TransientTimer> {
        self.inner().timers.get(timer).map(|(t, _)| t.clone())
    }
}
