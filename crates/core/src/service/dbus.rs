//! The user manager over D-Bus: [`Systemd`] on `org.freedesktop.systemd1` with the typed proxies of [`proxy`] (ADR 0013).
//!
//! One implementation serves the native app and the Flatpak: the user manager on the session bus (not its private
//! socket, which a Flatpak cannot reach), the system manager on the system bus where the sandbox allows it. zbus 6
//! is async only and runs on its own runtime, driven by a thread inside [`zbus::block_on`] or else by a helper
//! thread; each call of the synchronous trait is one `block_on`, on the session's std threads, never inside a task.
//! Only the journal is not on the bus: natively it is `journalctl --user`, in a Flatpak it is reported as
//! unavailable with the host command ([`Sandbox::journal_command`]).

use std::fmt::Write as _;
use std::future::{Future, poll_fn};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use zbus::export::futures_core::Stream;
use zbus::{Connection, OwnedObjectPath, Variant};

use super::journalctl;
use super::{
    Action, Change, ListedUnit, Scope, Systemd, SystemdError, TransientTimer, UnitChanges,
    UnitProperties, is_enabled_state,
};
use crate::sandbox::Sandbox;
use crate::text::{self, Message};

pub mod proxy;

#[cfg(test)]
mod tests;

use proxy::{ManagerProxy, ServiceProxy, TimerProxy, UnitProxy};

/// The well-known name of systemd's manager.
const MANAGER_NAME: &str = "org.freedesktop.systemd1";

/// The mode of a job: `replace` is what `systemctl` sends.
const MODE: &str = "replace";

/// The `Description` of the revert timer and its service, which `systemctl --user list-timers` and the journal show.
const REVERT_DESCRIPTION: &str = "kanata-gui: revert an unconfirmed change";

/// Which bus a manager is reached on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusAddress {
    /// The user's session bus, `DBUS_SESSION_BUS_ADDRESS`.
    Session,
    /// The system bus.
    System,
    /// A bus at this address: a private one in a test.
    Address(String),
}

impl BusAddress {
    /// A connection to the bus.
    ///
    /// # Errors
    /// When the bus cannot be reached.
    pub async fn connect(&self) -> zbus::Result<Connection> {
        match self {
            Self::Session => Connection::session().await,
            Self::System => Connection::system().await,
            Self::Address(a) => zbus::connection::Builder::address(a.as_str()).build().await,
        }
    }
}

/// A connection, made on first use and made again after one that broke, so a bus that appears later is found.
struct Bus {
    address: BusAddress,
    /// The connection, and whether it has called `Subscribe` (needed before systemd sends `JobRemoved`).
    slot: Mutex<Option<(Connection, bool)>>,
}

impl Bus {
    fn new(address: BusAddress) -> Self {
        Self {
            address,
            slot: Mutex::new(None),
        }
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<(Connection, bool)>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn connection(&self) -> Result<Connection, SystemdError> {
        let known = self.slot().as_ref().map(|(c, _)| c.clone());
        if let Some(c) = known {
            return Ok(c);
        }
        let c = self
            .address
            .connect()
            .await
            .map_err(|e| SystemdError(format!("the D-Bus: {e}")))?;
        *self.slot() = Some((c.clone(), false));
        Ok(c)
    }

    /// Forgets the connection after anything but an answer of systemd's (an error reply says the bus works), so the
    /// next call connects again.
    fn forget_if_broken(&self, e: &zbus::Error) {
        if !matches!(e, zbus::Error::MethodError(..)) {
            *self.slot() = None;
        }
    }

    fn subscribed(&self) -> bool {
        self.slot().as_ref().is_some_and(|(_, done)| *done)
    }

    fn set_subscribed(&self) {
        if let Some((_, done)) = self.slot().as_mut() {
            *done = true;
        }
    }
}

/// The changes of one unit's properties, as systemd announces them: `PropertiesChanged` on the unit's object, taken only
/// from the owner of the manager's name.
pub struct UnitWatch {
    changes: Receiver<()>,
}

impl UnitWatch {
    /// Waits up to `timeout` for a change; whether one came. Changes that arrived meanwhile count as one. What changed
    /// is read again with [`Systemd::properties`]: the announcement can carry only a name, as `ExecStart` does.
    #[must_use]
    pub fn wait(&self, timeout: Duration) -> bool {
        self.next(timeout) == Change::Changed
    }

    /// Like [`UnitWatch::wait`], and says when the watch is over.
    #[must_use]
    pub fn next(&self, timeout: Duration) -> Change {
        match self.changes.recv_timeout(timeout) {
            Ok(()) => {
                while self.changes.try_recv().is_ok() {}
                Change::Changed
            }
            Err(RecvTimeoutError::Timeout) => Change::Quiet,
            Err(RecvTimeoutError::Disconnected) => Change::Ended,
        }
    }
}

/// systemd over the session and the system bus.
pub struct DbusSystemd {
    user: Bus,
    system: Bus,
    sandbox: Sandbox,
    journalctl: PathBuf,
    job_timeout: Duration,
}

/// How long a start, stop or restart job is waited for: past systemd's own `TimeoutStartSec` of 90 seconds, so that a
/// job systemd gives up on is reported by systemd, and a lost announcement does not hold the caller for ever.
pub const JOB_TIMEOUT: Duration = Duration::from_secs(120);

fn failed(e: &zbus::Error) -> SystemdError {
    // why: a D-Bus error carries the member and a message; the message is what systemd says
    SystemdError(match e {
        zbus::Error::MethodError(_, Some(detail), _) => detail.clone(),
        other => other.to_string(),
    })
}

async fn next<S: Stream + Unpin>(stream: &mut S) -> Option<S::Item> {
    poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await
}

impl DbusSystemd {
    /// Starts following a unit's properties; a change between the unit being loaded and the watch starting is missed,
    /// so the caller reads [`Systemd::properties`] once after this returns. The listener thread ends at the first change
    /// after the watch was dropped.
    ///
    /// # Errors
    /// When the manager cannot be reached.
    pub fn watch(&self, scope: Scope, unit: &str) -> Result<UnitWatch, SystemdError> {
        let unit = unit.to_owned();
        let (conn, path) = self.with_manager(scope, |conn, manager| async move {
            let path = manager.load_unit(&unit).await?;
            Ok((conn, path))
        })?;
        let (changes, receiver) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || {
            zbus::block_on(async move {
                let stream = async {
                    let properties = zbus::fdo::PropertiesProxy::builder(&conn)
                        .destination(MANAGER_NAME)
                        .path(path)
                        .build()
                        .await?;
                    properties.receive_properties_changed().await
                };
                let mut stream = match stream.await {
                    Ok(s) => {
                        let _ = ready.send(Ok(()));
                        s
                    }
                    Err(e) => {
                        let _ = ready.send(Err(failed(&e)));
                        return;
                    }
                };
                while next(&mut stream).await.is_some() && changes.send(()).is_ok() {}
            });
        });
        started
            .recv()
            .map_err(|_| SystemdError("the watch ended before it started".to_owned()))??;
        Ok(UnitWatch { changes: receiver })
    }

    /// The session and the system bus of the process's environment.
    #[must_use]
    pub fn new(sandbox: Sandbox) -> Self {
        Self::on(
            BusAddress::Session,
            BusAddress::System,
            sandbox,
            "journalctl".into(),
        )
    }

    /// The given buses and `journalctl` program, for a private bus in a test.
    #[must_use]
    pub fn on(user: BusAddress, system: BusAddress, sandbox: Sandbox, journalctl: PathBuf) -> Self {
        Self {
            user: Bus::new(user),
            system: Bus::new(system),
            sandbox,
            journalctl,
            job_timeout: JOB_TIMEOUT,
        }
    }

    /// The same with another wait for jobs.
    #[must_use]
    pub fn with_job_timeout(mut self, timeout: Duration) -> Self {
        self.job_timeout = timeout;
        self
    }

    fn bus(&self, scope: Scope) -> Result<&Bus, SystemdError> {
        match scope {
            Scope::User => Ok(&self.user),
            // why: a Flatpak has no `--system-talk-name=org.freedesktop.systemd1` (ADR 0013), so the system manager is
            // not searched there; the caller lists it as skipped
            Scope::System if self.sandbox.is_flatpak() => Err(SystemdError(
                "the system manager is not reachable from a Flatpak".to_owned(),
            )),
            Scope::System => Ok(&self.system),
        }
    }

    /// Runs `call` on the scope's manager, to completion.
    fn with_manager<T, F, Fut>(&self, scope: Scope, call: F) -> Result<T, SystemdError>
    where
        F: FnOnce(Connection, ManagerProxy<'static>) -> Fut,
        Fut: Future<Output = zbus::Result<T>>,
    {
        let bus = self.bus(scope)?;
        zbus::block_on(async {
            let conn = bus.connection().await?;
            let manager = ManagerProxy::new(&conn).await.map_err(|e| failed(&e))?;
            call(conn, manager).await.map_err(|e| {
                bus.forget_if_broken(&e);
                failed(&e)
            })
        })
    }

    /// Queues a job and waits for it, as `systemctl` does: it listens to `JobRemoved` before the call and waits for
    /// the job the call returned. A result other than `done` is a failure.
    fn run_job<F, Fut>(&self, unit: &str, queue: F) -> Result<(), SystemdError>
    where
        F: FnOnce(ManagerProxy<'static>) -> Fut,
        Fut: Future<Output = zbus::Result<OwnedObjectPath>>,
    {
        let bus = self.bus(Scope::User)?;
        let timeout = self.job_timeout;
        let outcome = self.with_manager(Scope::User, |_, manager| async move {
            if !bus.subscribed() {
                manager.subscribe().await?;
                bus.set_subscribed();
            }
            // the stream must exist before the job is queued: a quick job can end before the call returns
            let mut removed = manager.receive_job_removed().await?;
            let job = queue(manager.clone()).await?;
            let wait = job_result(&mut removed, job);
            match zruntime::SharedRuntime::current()
                .map_err(zbus::Error::from)?
                .timeout(timeout, wait)
                .await
            {
                Ok(outcome) => outcome,
                Err(_) => Ok("timeout".to_owned()),
            }
        })?;
        if outcome == "done" {
            Ok(())
        } else {
            // i18n: not shown, the detail of a Message: systemd's own wording, as `systemctl` prints a failed job
            Err(SystemdError(format!("Job for {unit} failed: {outcome}")))
        }
    }
}

/// The result of `job` (`done`, `failed`, ...) once its `JobRemoved` signal arrives.
async fn job_result<S>(removed: &mut S, job: OwnedObjectPath) -> zbus::Result<String>
where
    S: Stream<Item = proxy::JobRemoved> + Unpin,
{
    while let Some(signal) = next(removed).await {
        let args = signal.args()?;
        if args.job == job {
            return Ok(args.result);
        }
    }
    Err(zbus::Error::Failure(
        "the connection closed before the job ended".to_owned(),
    ))
}

/// A duration in systemd's microseconds, saturating.
fn usec(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// `NextElapseUSecMonotonic` as a time, or `None` for systemd's "never" (0 or `USEC_INFINITY`).
fn elapse(usec: u64) -> Option<Duration> {
    (usec != 0 && usec != u64::MAX).then(|| Duration::from_micros(usec))
}

/// `systemctl show`'s rendering of the first `ExecStart` command, from which the conflict search reads the path.
fn exec_text(commands: &[proxy::ExecCommand]) -> String {
    let Some((path, argv, ignore, ..)) = commands.first() else {
        return String::new();
    };
    let mut out = format!(
        "{{ path={path} ; argv[]={} ; ignore_errors=",
        argv.join(" ")
    );
    out.push_str(if *ignore { "yes" } else { "no" });
    let _ = write!(out, " }}");
    out
}

impl UnitChanges for UnitWatch {
    fn wait(&self, timeout: Duration) -> Change {
        self.next(timeout)
    }
}

impl Systemd for DbusSystemd {
    fn watch_unit(
        &self,
        scope: Scope,
        unit: &str,
    ) -> Result<Option<Box<dyn UnitChanges>>, SystemdError> {
        self.watch(scope, unit)
            .map(|watch| Some(Box::new(watch) as Box<dyn UnitChanges>))
    }

    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        self.with_manager(scope, |_, m| async move { m.reload().await })
    }

    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        if scope == Scope::System {
            return Err(SystemdError(
                "the app does not change the system manager".to_owned(),
            ));
        }
        let unit_name = unit.to_owned();
        match action {
            Action::Start => self.run_job(
                unit,
                |m| async move { m.start_unit(&unit_name, MODE).await },
            ),
            Action::Stop => {
                self.run_job(unit, |m| async move { m.stop_unit(&unit_name, MODE).await })
            }
            Action::Restart => {
                self.run_job(
                    unit,
                    |m| async move { m.restart_unit(&unit_name, MODE).await },
                )
            }
            Action::ResetFailed => self.with_manager(scope, |_, m| async move {
                m.reset_failed_unit(&unit_name).await
            }),
            // like `systemctl enable` and `disable`: change the links, then reload
            Action::Enable => self.with_manager(scope, |_, m| async move {
                m.enable_unit_files(&[&unit_name], false, false).await?;
                m.reload().await
            }),
            Action::Disable => self.with_manager(scope, |_, m| async move {
                m.disable_unit_files(&[&unit_name], false).await?;
                m.reload().await
            }),
        }
    }

    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        let unit = unit.to_owned();
        self.with_manager(scope, |conn, manager| async move {
            // LoadUnit answers for a unit that was never loaded too: its LoadState is `not-found`
            let path = manager.load_unit(&unit).await?;
            // each proxy reads all the properties of its interface in one call and answers from that snapshot
            let u = UnitProxy::builder(&conn).path(&path).build().await?;
            let mut p = UnitProperties {
                id: u.id().await?,
                load_state: u.load_state().await?,
                active_state: u.active_state().await?,
                sub_state: u.sub_state().await?,
                unit_file_state: u.unit_file_state().await?,
                need_daemon_reload: u.need_daemon_reload().await?,
                ..UnitProperties::default()
            };
            // only a service has the rest
            if unit.ends_with(".service") {
                let s = ServiceProxy::builder(&conn).path(&path).build().await?;
                p.result = s.result().await?;
                p.main_pid = s.main_pid().await?;
                p.exec_start = exec_text(&s.exec_start().await?);
            }
            Ok(p)
        })
    }

    fn properties_many(
        &self,
        scope: Scope,
        units: &[String],
    ) -> Result<Vec<UnitProperties>, SystemdError> {
        units.iter().map(|u| self.properties(scope, u)).collect()
    }

    fn list_services(&self, scope: Scope) -> Result<Vec<ListedUnit>, SystemdError> {
        let (loaded, files) = self.with_manager(scope, |_, m| async move {
            Ok((m.list_units().await?, m.list_unit_files().await?))
        })?;
        let enabled: Vec<String> = files
            .into_iter()
            .filter(|(_, state)| is_enabled_state(state))
            .filter_map(|(path, _)| path.rsplit('/').next().map(str::to_owned))
            .filter(|name| name.ends_with(".service"))
            .collect();
        let mut out: Vec<ListedUnit> = loaded
            .into_iter()
            .filter(|u| u.0.ends_with(".service"))
            .map(|u| ListedUnit {
                active: matches!(u.3.as_str(), "active" | "activating" | "reloading"),
                enabled: enabled.contains(&u.0),
                name: u.0,
            })
            .collect();
        // installed and enabled but not loaded: it starts at the next login
        for name in enabled {
            if !out.iter().any(|u| u.name == name) {
                out.push(ListedUnit {
                    name,
                    active: false,
                    enabled: true,
                });
            }
        }
        Ok(out)
    }

    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        if self.sandbox.is_flatpak() {
            return Err(SystemdError(
                text::show(&Message::JournalOnHost {
                    command: Sandbox::journal_command(),
                })
                .text,
            ));
        }
        journalctl::run(&self.journalctl, &journalctl::journal_args(unit, lines))
            .map(|t| t.lines().map(str::to_owned).collect())
    }

    /// The properties `systemd-run --user --on-active=<after> --timer-property=AccuracySec=1s
    /// --timer-property=RemainAfterElapse=no --collect --service-type=oneshot <command>` sends (ADR 0012).
    fn start_transient_timer(&self, timer: &TransientTimer) -> Result<(), SystemdError> {
        let Some(program) = timer.command.first().cloned() else {
            return Err(SystemdError(
                "the timer's service has no command".to_owned(),
            ));
        };
        let t = timer.clone();
        self.run_job(&timer.timer, |m| async move {
            let on_timer = [
                ("Description", Variant::from(REVERT_DESCRIPTION)),
                (
                    "TimersMonotonic",
                    Variant::from(vec![("OnActiveSec".to_owned(), usec(t.after))]),
                ),
                ("AccuracyUSec", Variant::from(usec(t.accuracy))),
                ("RemainAfterElapse", Variant::from(false)),
            ];
            let on_service = [
                ("Description", Variant::from(REVERT_DESCRIPTION)),
                ("Type", Variant::from("oneshot")),
                (
                    "ExecStart",
                    Variant::from(vec![(program, t.command.clone(), false)]),
                ),
                ("CollectMode", Variant::from("inactive-or-failed")),
            ];
            m.start_transient_unit(
                &t.timer,
                MODE,
                &on_timer,
                &[(t.service.as_str(), &on_service[..])],
            )
            .await
        })
    }

    fn next_elapse(&self, timer: &str) -> Result<Option<Duration>, SystemdError> {
        let timer = timer.to_owned();
        self.with_manager(Scope::User, |conn, manager| async move {
            let path = manager.load_unit(&timer).await?;
            let u = UnitProxy::builder(&conn).path(&path).build().await?;
            if u.load_state().await? == "not-found" || u.sub_state().await? != "waiting" {
                return Ok(None);
            }
            let t = TimerProxy::builder(&conn).path(&path).build().await?;
            Ok(elapse(t.next_elapse_usec_monotonic().await?))
        })
    }
}
