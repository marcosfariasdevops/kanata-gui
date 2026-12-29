//! The D-Bus implementation against a private bus: the fake manager below serves `org.freedesktop.systemd1` over the
//! state machine of [`FakeSystemd`], so the seam's behaviour is the one the existing tests pin. Needs `dbus-daemon`,
//! which the CI image has.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use zbus::Variant;
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, block_on, connection, interface};

use super::proxy::{Change, ExecCommand, ListedUnit as BusUnit};
use super::{BusAddress, DbusSystemd, MANAGER_NAME};
use crate::sandbox::Sandbox;
use crate::service::fake::{FakeSystemd, props};
use crate::service::{
    Action, REVERT_SERVICE, REVERT_TIMER, Scope, Service, Status, Systemd, TransientTimer,
    UNIT_NAME, UinputAccess, UnitSpec, template_text,
};

const MANAGER_PATH: &str = "/org/freedesktop/systemd1";
const OK: UinputAccess = UinputAccess::Ready;

/// A `dbus-daemon` of its own, killed with the value.
struct PrivateBus {
    daemon: Child,
    address: String,
}

impl PrivateBus {
    fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is in the CI image");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().expect("piped"))
            .read_line(&mut address)
            .expect("the daemon prints its address");
        Self {
            daemon,
            address: address.trim().to_owned(),
        }
    }

    fn address(&self) -> BusAddress {
        BusAddress::Address(self.address.clone())
    }

    async fn connection(&self) -> Connection {
        connection::Builder::address(self.address.as_str())
            .build()
            .await
            .expect("a connection to the private bus")
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn unit_path(name: &str) -> OwnedObjectPath {
    let escaped: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                char::from(b).to_string()
            } else {
                format!("_{b:02x}")
            }
        })
        .collect();
    OwnedObjectPath::try_from(format!("{MANAGER_PATH}/unit/{escaped}")).expect("a valid path")
}

fn failure(e: &impl ToString) -> fdo::Error {
    fdo::Error::Failed(e.to_string())
}

/// What a test does between a job being queued and the manager announcing it ended.
type Hook = Arc<dyn Fn() -> bool + Send + Sync>;

struct FakeManager {
    fake: Arc<FakeSystemd>,
    jobs: AtomicU32,
    subscribed: AtomicU32,
    before_announcing: Option<Hook>,
}

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl FakeManager {
    fn subscribe(&self) {
        self.subscribed.fetch_add(1, Ordering::SeqCst);
    }

    async fn load_unit(
        &self,
        name: String,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        let path = unit_path(&name);
        let object = FakeUnit {
            name,
            fake: self.fake.clone(),
        };
        // a second `at` for the same path returns false, which is fine
        let served = conn.object_server();
        served
            .at(path.clone(), object.clone())
            .await
            .map_err(|e| failure(&e))?;
        if object.name.rsplit('.').next() == Some("timer") {
            served
                .at(path.clone(), FakeTimer(object))
                .await
                .map_err(|e| failure(&e))?;
        } else {
            served
                .at(path.clone(), FakeService(object))
                .await
                .map_err(|e| failure(&e))?;
        }
        Ok(path)
    }

    async fn start_unit(
        &self,
        name: String,
        mode: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(mode, "replace");
        self.job(Action::Start, &name, &emitter).await
    }

    async fn stop_unit(
        &self,
        name: String,
        mode: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(mode, "replace");
        self.job(Action::Stop, &name, &emitter).await
    }

    async fn restart_unit(
        &self,
        name: String,
        mode: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(mode, "replace");
        self.job(Action::Restart, &name, &emitter).await
    }

    /// Takes what `DbusSystemd` sends for the revert timer, and refuses anything else ADR 0012 does not ask for. Like
    /// systemd, a name that is still loaded fails the call itself, not its job.
    async fn start_transient_unit(
        &self,
        name: String,
        mode: String,
        properties: Vec<(String, OwnedVariant)>,
        aux: Vec<(String, Vec<(String, OwnedVariant)>)>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(mode, "replace");
        let timer = transient(name, &properties, &aux).map_err(fdo::Error::InvalidArgs)?;
        self.fake
            .start_transient_timer(&timer)
            .map_err(|e| failure(&e))?;
        let id = self.jobs.fetch_add(1, Ordering::SeqCst) + 1;
        let job = OwnedObjectPath::try_from(format!("{MANAGER_PATH}/job/{id}"))
            .map_err(|e| failure(&e))?;
        Self::job_removed(&emitter, id, job.clone(), timer.timer, "done".to_owned())
            .await
            .map_err(|e| failure(&e))?;
        Ok(job)
    }

    fn reset_failed_unit(&self, name: &str) -> fdo::Result<()> {
        self.fake
            .action(Scope::User, Action::ResetFailed, name)
            .map_err(|e| failure(&e))
    }

    fn reload(&self) -> fdo::Result<()> {
        self.fake
            .daemon_reload(Scope::User)
            .map_err(|e| failure(&e))
    }

    fn enable_unit_files(
        &self,
        files: Vec<String>,
        runtime: bool,
        force: bool,
    ) -> fdo::Result<(bool, Vec<Change>)> {
        // what `systemctl enable` sends
        assert!(!runtime && !force);
        for f in files {
            self.fake
                .action(Scope::User, Action::Enable, &f)
                .map_err(|e| failure(&e))?;
        }
        Ok((true, Vec::new()))
    }

    fn disable_unit_files(&self, files: Vec<String>, runtime: bool) -> fdo::Result<Vec<Change>> {
        assert!(!runtime);
        for f in files {
            self.fake
                .action(Scope::User, Action::Disable, &f)
                .map_err(|e| failure(&e))?;
        }
        Ok(Vec::new())
    }

    fn list_units(&self) -> fdo::Result<Vec<BusUnit>> {
        let listed = self
            .fake
            .list_services(Scope::User)
            .map_err(|e| failure(&e))?;
        Ok(listed
            .into_iter()
            .map(|u| {
                let active = if u.active { "active" } else { "inactive" };
                (
                    u.name.clone(),
                    String::new(),
                    "loaded".to_owned(),
                    active.to_owned(),
                    String::new(),
                    String::new(),
                    unit_path(&u.name),
                    0,
                    String::new(),
                    OwnedObjectPath::try_from("/").expect("a valid path"),
                )
            })
            .collect())
    }

    fn list_unit_files(&self) -> fdo::Result<Vec<(String, String)>> {
        let listed = self
            .fake
            .list_services(Scope::User)
            .map_err(|e| failure(&e))?;
        Ok(listed
            .into_iter()
            .map(|u| {
                let state = if u.enabled { "enabled" } else { "disabled" };
                (
                    format!("/usr/lib/systemd/user/{}", u.name),
                    state.to_owned(),
                )
            })
            .collect())
    }

    #[zbus(signal)]
    async fn job_removed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        job: OwnedObjectPath,
        unit: String,
        result: String,
    ) -> zbus::Result<()>;
}

impl FakeManager {
    async fn job(
        &self,
        action: Action,
        name: &str,
        emitter: &SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        let id = self.jobs.fetch_add(1, Ordering::SeqCst) + 1;
        let job = OwnedObjectPath::try_from(format!("{MANAGER_PATH}/job/{id}"))
            .map_err(|e| failure(&e))?;
        let result = match self.fake.action(Scope::User, action, name) {
            Ok(()) => "done",
            Err(_) => "failed",
        };
        if self.before_announcing.as_ref().is_none_or(|hook| hook()) {
            Self::job_removed(emitter, id, job.clone(), name.to_owned(), result.to_owned())
                .await
                .map_err(|e| failure(&e))?;
        }
        Ok(job)
    }
}

/// One property of a transient unit, converted.
fn property<T: TryFrom<OwnedVariant>>(
    properties: &[(String, OwnedVariant)],
    name: &str,
) -> Result<T, String> {
    let (_, value) = properties
        .iter()
        .find(|(n, _)| n == name)
        .ok_or_else(|| format!("no {name}"))?;
    let value = value.try_clone().map_err(|e| e.to_string())?;
    T::try_from(value).map_err(|_| format!("{name} has the wrong type"))
}

/// The timer `StartTransientUnit` was asked for, when it is the one ADR 0012 describes.
fn transient(
    name: String,
    timer: &[(String, OwnedVariant)],
    aux: &[(String, Vec<(String, OwnedVariant)>)],
) -> Result<TransientTimer, String> {
    let monotonic: Vec<(String, u64)> = property(timer, "TimersMonotonic")?;
    let [(base, after)] = &monotonic[..] else {
        return Err(format!("one monotonic timer, not {monotonic:?}"));
    };
    if base != "OnActiveSec" || property::<bool>(timer, "RemainAfterElapse")? {
        return Err("OnActiveSec with RemainAfterElapse=false".to_owned());
    }
    let [(service, on_service)] = aux else {
        return Err("one auxiliary service".to_owned());
    };
    if property::<String>(on_service, "Type")? != "oneshot"
        || property::<String>(on_service, "CollectMode")? != "inactive-or-failed"
    {
        return Err("a oneshot service collected when inactive or failed".to_owned());
    }
    let exec: Vec<(String, Vec<String>, bool)> = property(on_service, "ExecStart")?;
    let [(path, command, false)] = &exec[..] else {
        return Err(format!("one ExecStart that is not ignored, not {exec:?}"));
    };
    if command.first() != Some(path) {
        return Err("argv[0] is the path".to_owned());
    }
    Ok(TransientTimer {
        timer: name,
        service: service.clone(),
        after: Duration::from_micros(*after),
        accuracy: Duration::from_micros(property(timer, "AccuracyUSec")?),
        command: command.clone(),
    })
}

#[derive(Clone)]
struct FakeUnit {
    name: String,
    fake: Arc<FakeSystemd>,
}

impl FakeUnit {
    fn now(&self) -> fdo::Result<crate::service::UnitProperties> {
        self.fake
            .properties(Scope::User, &self.name)
            .map_err(|e| failure(&e))
    }
}

#[interface(name = "org.freedesktop.systemd1.Unit")]
impl FakeUnit {
    #[zbus(property)]
    fn id(&self) -> String {
        self.name.clone()
    }
    #[zbus(property)]
    fn load_state(&self) -> fdo::Result<String> {
        Ok(self.now()?.load_state)
    }
    #[zbus(property)]
    fn active_state(&self) -> fdo::Result<String> {
        Ok(self.now()?.active_state)
    }
    #[zbus(property)]
    fn sub_state(&self) -> fdo::Result<String> {
        Ok(self.now()?.sub_state)
    }
    #[zbus(property)]
    fn unit_file_state(&self) -> fdo::Result<String> {
        Ok(self.now()?.unit_file_state)
    }
    #[zbus(property)]
    fn need_daemon_reload(&self) -> fdo::Result<bool> {
        Ok(self.now()?.need_daemon_reload)
    }
}

struct FakeService(FakeUnit);

#[interface(name = "org.freedesktop.systemd1.Service")]
impl FakeService {
    #[zbus(property)]
    fn result(&self) -> fdo::Result<String> {
        Ok(self.0.now()?.result)
    }
    #[zbus(property, name = "MainPID")]
    fn main_pid(&self) -> fdo::Result<u32> {
        Ok(self.0.now()?.main_pid)
    }
    #[zbus(property)]
    fn exec_start(&self) -> fdo::Result<Vec<ExecCommand>> {
        // the fake keeps the `systemctl show` text; the path is what the app reads
        let text = self.0.now()?.exec_start;
        Ok(text
            .split_once("path=")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .map(|path| {
                (
                    path.to_owned(),
                    vec![path.to_owned(), "--cfg".to_owned(), "x.kbd".to_owned()],
                    false,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                )
            })
            .into_iter()
            .collect())
    }
}

struct FakeTimer(FakeUnit);

#[interface(name = "org.freedesktop.systemd1.Timer")]
impl FakeTimer {
    /// 0 when it does not wait, as systemd says
    #[zbus(property, name = "NextElapseUSecMonotonic")]
    fn next_elapse_usec_monotonic(&self) -> fdo::Result<u64> {
        let at = self
            .0
            .fake
            .next_elapse(&self.0.name)
            .map_err(|e| failure(&e))?;
        Ok(at.map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX)))
    }
}

/// A private bus, a fake manager on it and the real client.
struct Rig {
    bus: PrivateBus,
    fake: Arc<FakeSystemd>,
    manager: Connection,
    dir: PathBuf,
    client: DbusSystemd,
}

impl Rig {
    fn new(name: &str) -> Self {
        Self::with(name, None, Sandbox::None)
    }

    fn with(name: &str, before_announcing: Option<Hook>, sandbox: Sandbox) -> Self {
        let dir =
            std::env::temp_dir().join(format!("kanata-gui-dbus-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let fake = Arc::new(FakeSystemd::with_unit_dir(&dir));
        let bus = PrivateBus::start();
        let manager = block_on(async {
            let conn = bus.connection().await;
            conn.object_server()
                .at(
                    MANAGER_PATH,
                    FakeManager {
                        fake: fake.clone(),
                        jobs: AtomicU32::new(0),
                        subscribed: AtomicU32::new(0),
                        before_announcing,
                    },
                )
                .await
                .expect("the manager is served");
            conn.request_name(MANAGER_NAME)
                .await
                .expect("the name is free");
            conn
        });
        let client = DbusSystemd::on(
            bus.address(),
            bus.address(),
            sandbox,
            "journalctl-not-run".into(),
        );
        Self {
            bus,
            fake,
            manager,
            dir,
            client,
        }
    }

    fn service(&self) -> Service<&DbusSystemd> {
        Service::new(&self.client, self.dir.clone())
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn spec(port: u16) -> UnitSpec {
    UnitSpec {
        binary: "/usr/local/bin/kanata".into(),
        state_dir: "/state/kanata-gui".into(),
        port,
    }
}

#[test]
fn an_unknown_unit_is_not_found_and_not_an_error() {
    let rig = Rig::new("unknown");
    let p = rig.client.properties(Scope::User, UNIT_NAME).unwrap();
    assert_eq!(p.id, UNIT_NAME);
    assert_eq!(p.load_state, "not-found");
    assert_eq!(rig.service().status().unwrap(), Status::NotInstalled);
}

#[test]
fn install_start_stop_restart_enable_disable_over_the_bus() {
    let rig = Rig::new("lifecycle");
    let svc = rig.service();
    svc.start(&spec(21000), &OK).unwrap();
    assert!(rig.fake.calls().contains(&"user daemon-reload".to_owned()));
    assert_eq!(svc.status().unwrap(), Status::Running);
    let pid = svc.main_pid().unwrap();
    assert!(pid > 0);
    svc.restart(&spec(21000), &OK).unwrap();
    assert_eq!(svc.status().unwrap(), Status::Running);
    assert_ne!(svc.main_pid().unwrap(), pid);
    svc.stop().unwrap();
    assert_eq!(svc.status().unwrap(), Status::Stopped);
    svc.enable(&spec(21000)).unwrap();
    assert!(svc.is_enabled().unwrap());
    svc.disable().unwrap();
    assert!(!svc.is_enabled().unwrap());
}

#[test]
fn a_port_change_reloads_and_restarts_a_running_unit() {
    let rig = Rig::new("port");
    let svc = rig.service();
    svc.start(&spec(21000), &OK).unwrap();
    let pid = svc.main_pid().unwrap();
    assert!(svc.apply(&spec(22000), &OK).unwrap());
    assert_ne!(svc.main_pid().unwrap(), pid);
    // the port is the instance's drop-in's (ADR 0029)
    assert!(
        fs::read_to_string(svc.dropin_path())
            .unwrap()
            .contains("KANATA_GUI_PORT=22000")
    );
}

#[test]
fn a_failed_job_is_an_error_with_systemds_result() {
    let rig = Rig::new("failed");
    rig.fake.set_crashing(true);
    let svc = rig.service();
    let err = svc.start(&spec(21000), &OK).unwrap_err();
    let crate::service::ServiceError::StartFailed { message, .. } = err else {
        panic!("a start that fails is StartFailed: {err:?}");
    };
    assert!(message.contains("failed"), "{message}");
}

#[test]
fn the_exec_start_of_a_service_names_its_path() {
    let rig = Rig::new("exec");
    rig.fake.add(
        Scope::User,
        "kanata.service",
        props(
            "active",
            "running",
            "success",
            7,
            "enabled",
            "{ path=/usr/bin/kanata ; argv[]=x }",
        ),
    );
    let p = rig
        .client
        .properties(Scope::User, "kanata.service")
        .unwrap();
    assert!(
        p.exec_start
            .starts_with("{ path=/usr/bin/kanata ; argv[]=/usr/bin/kanata --cfg x.kbd"),
        "{}",
        p.exec_start
    );
    assert_eq!(p.main_pid, 7);
}

#[test]
fn services_are_listed_with_their_state() {
    let rig = Rig::new("list");
    rig.fake.add(
        Scope::User,
        "kanata.service",
        props(
            "active",
            "running",
            "success",
            7,
            "enabled",
            "{ path=/usr/bin/kanata }",
        ),
    );
    let listed = rig.client.list_services(Scope::User).unwrap();
    let k = listed.iter().find(|u| u.name == "kanata.service").unwrap();
    assert!(k.active);
}

#[test]
fn the_system_scope_is_left_alone_in_a_flatpak() {
    let rig = Rig::with(
        "flatpak-scope",
        None,
        Sandbox::detect(Some("[Instance]\napp-path=/x/files\n")),
    );
    assert!(rig.client.list_services(Scope::System).is_err());
    assert!(rig.client.properties(Scope::User, UNIT_NAME).is_ok());
    assert!(
        rig.client
            .action(Scope::System, Action::Stop, "a.service")
            .is_err()
    );
}

#[test]
fn the_system_manager_is_read_on_the_system_bus() {
    let user = Rig::new("scope-user");
    let system = Rig::new("scope-system");
    system.fake.add(
        Scope::User,
        "other.service",
        props(
            "active",
            "running",
            "success",
            9,
            "enabled",
            "{ path=/usr/bin/other }",
        ),
    );
    let both = DbusSystemd::on(
        user.bus.address(),
        system.bus.address(),
        Sandbox::None,
        "journalctl-not-run".into(),
    );
    assert!(
        both.list_services(Scope::System)
            .unwrap()
            .iter()
            .any(|u| u.name == "other.service")
    );
    assert!(
        !both
            .list_services(Scope::User)
            .unwrap()
            .iter()
            .any(|u| u.name == "other.service")
    );
}

#[test]
fn a_flatpak_reports_the_journal_as_unavailable_with_the_host_command() {
    let rig = Rig::with(
        "flatpak-journal",
        None,
        Sandbox::detect(Some("[Instance]\napp-path=/x/files\n")),
    );
    let err = rig.client.journal(UNIT_NAME, 10).unwrap_err();
    assert!(
        err.0.contains("journalctl --user -u 'kanata-gui-kanata@*'"),
        "{}",
        err.0
    );
}

#[test]
fn a_flatpak_unit_runs_the_files_on_the_host_and_is_rewritten_at_every_start() {
    let info = |root: &str| {
        format!(
            "[Application]\nname=dev.example.App\n[Instance]\napp-path={root}/app/dev.example.App/x86_64/stable/c0/files\n"
        )
    };
    let rig = Rig::with("flatpak-unit", None, Sandbox::None);
    let on_host = |root: &str| Sandbox::detect(Some(&info(root)));
    let in_sandbox = UnitSpec {
        binary: "/app/bin/kanata".into(),
        ..spec(21000)
    };
    let user = Service::new(&rig.client, rig.dir.clone())
        .in_sandbox(on_host("/home/u/.local/share/flatpak"));
    user.start(&in_sandbox, &OK).unwrap();
    let text = fs::read_to_string(user.unit_path()).unwrap();
    assert_eq!(
        text,
        template_text(&UnitSpec {
            binary:
                "/home/u/.local/share/flatpak/app/dev.example.App/current/active/files/bin/kanata"
                    .into(),
            ..in_sandbox.clone()
        })
        .unwrap()
    );
    // reinstalled from user to system: the next start writes the new path, reloads and restarts
    let system = Service::new(&rig.client, rig.dir.clone()).in_sandbox(on_host("/var/lib/flatpak"));
    system.start(&in_sandbox, &OK).unwrap();
    let text = fs::read_to_string(system.unit_path()).unwrap();
    assert!(
        text.contains(
            "ExecStart=/var/lib/flatpak/app/dev.example.App/current/active/files/bin/kanata "
        ),
        "{text}"
    );
    assert_eq!(system.status().unwrap(), Status::Running);
}

#[test]
fn a_job_result_from_another_connection_is_ignored() {
    // once the job is queued the stranger sends a forged `JobRemoved` saying `done` for the job about to fail; the
    // real answer comes 400 ms later, so a client that believed the forgery would have returned by then
    let (queued, was_queued) = mpsc::channel::<()>();
    let (address, to_stranger) = mpsc::channel::<String>();
    let stranger = std::thread::spawn(move || {
        let address = to_stranger.recv().unwrap();
        block_on(async {
            let conn = connection::Builder::address(address.as_str())
                .build()
                .await
                .unwrap();
            was_queued.recv().unwrap();
            conn.emit_signal(
                None::<&str>,
                MANAGER_PATH,
                "org.freedesktop.systemd1.Manager",
                "JobRemoved",
                &(
                    1u32,
                    OwnedObjectPath::try_from(format!("{MANAGER_PATH}/job/1")).unwrap(),
                    UNIT_NAME,
                    "done",
                ),
            )
            .await
            .unwrap();
        });
    });
    let hook: Hook = Arc::new(move || {
        queued.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        true
    });
    let rig = Rig::with("forged", Some(hook), Sandbox::None);
    address.send(rig.bus.address.clone()).unwrap();
    // no unit file was written, so the fake fails the start and the real result is `failed`
    let err = rig.client.action(Scope::User, Action::Start, UNIT_NAME);
    stranger.join().unwrap();
    assert!(err.is_err(), "the forged `done` was believed");
}

#[test]
fn property_changes_come_only_from_the_owner_of_the_name() {
    let rig = Rig::new("watch");
    let watch = rig.client.watch(Scope::User, UNIT_NAME).unwrap();
    let path = unit_path(UNIT_NAME);
    let announce = |conn: &Connection| {
        block_on(async {
            conn.emit_signal(
                None::<&str>,
                &path,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.freedesktop.systemd1.Unit",
                    HashMap::<String, Variant<'_>>::new(),
                    vec!["ActiveState"],
                ),
            )
            .await
            .unwrap();
        });
    };
    announce(&block_on(rig.bus.connection()));
    assert!(
        !watch.wait(Duration::from_millis(300)),
        "a stranger's announcement counted"
    );
    announce(&rig.manager);
    assert!(watch.wait(Duration::from_secs(3)));
}

#[test]
fn a_job_that_is_never_announced_ends_with_the_timeout() {
    let hook: Hook = Arc::new(|| false);
    let rig = Rig::with("silent", Some(hook), Sandbox::None);
    let client = DbusSystemd::on(
        rig.bus.address(),
        rig.bus.address(),
        Sandbox::None,
        "journalctl-not-run".into(),
    )
    .with_job_timeout(Duration::from_millis(300));
    let err = client
        .action(Scope::User, Action::Start, UNIT_NAME)
        .unwrap_err();
    assert!(err.0.contains("timeout"), "{}", err.0);
}

#[test]
fn a_failed_start_in_a_flatpak_carries_the_host_command_as_its_journal() {
    let rig = Rig::with(
        "flatpak-failed",
        None,
        Sandbox::detect(Some("[Instance]\napp-path=/x/files\n")),
    );
    rig.fake.set_crashing(true);
    let err = rig.service().start(&spec(21000), &OK).unwrap_err();
    let crate::service::ServiceError::StartFailed { journal, .. } = err else {
        panic!("a start that fails is StartFailed: {err:?}");
    };
    assert!(
        journal
            .join("\n")
            .contains("journalctl --user -u 'kanata-gui-kanata@*'"),
        "{journal:?}"
    );
}

#[test]
fn the_revert_timer_is_made_stopped_and_read_over_the_bus() {
    let rig = Rig::new("timer");
    let made = TransientTimer::revert(
        std::path::Path::new("/usr/libexec/kanata-gui/kanata-gui-ctl"),
        std::path::Path::new("/home/u/.local/state/kanata-gui"),
        Duration::from_secs(18),
    )
    .unwrap();
    assert_eq!(rig.client.next_elapse(REVERT_TIMER).unwrap(), None);
    rig.client.start_transient_timer(&made).unwrap();
    // the fake manager took the properties apart again: what it rebuilt is what was sent
    assert_eq!(rig.fake.timer(REVERT_TIMER), Some(made.clone()));
    assert_eq!(
        rig.client.next_elapse(REVERT_TIMER).unwrap(),
        Some(rig.fake.monotonic() + Duration::from_secs(18))
    );
    let service = rig.client.properties(Scope::User, REVERT_SERVICE).unwrap();
    assert_eq!(service.load_state, "loaded");
    let again = rig.client.start_transient_timer(&made).unwrap_err();
    assert!(again.0.contains("already loaded"), "{again}");
    rig.client
        .action(Scope::User, Action::Stop, REVERT_TIMER)
        .unwrap();
    assert_eq!(rig.client.next_elapse(REVERT_TIMER).unwrap(), None);
    assert_eq!(
        rig.client
            .properties(Scope::User, REVERT_SERVICE)
            .unwrap()
            .load_state,
        "not-found"
    );
}
