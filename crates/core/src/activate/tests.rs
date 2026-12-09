use std::cell::Cell;
use std::fs;
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::kanata::tcp::fake::Fake;
use crate::kanata::tcp::{TcpLink, Timing};
use crate::preset::Preset;
use crate::service::Scope;
use crate::service::UNIT_NAME;
use crate::service::fake::{FakeSystemd, props};

/// The default instance's active file.
const ACTIVE: &str = "active@default.kbd";
const START: &str = "user start kanata-gui-kanata@default.service";
const RESTART: &str = "user restart kanata-gui-kanata@default.service";
const STOP: &str = "user stop kanata-gui-kanata@default.service";

fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(5),
        connect_timeout: Duration::from_millis(500),
        hello_timeout: Duration::from_millis(300),
        backoff_initial: Duration::from_millis(10),
        backoff_max: Duration::from_millis(40),
        stable_after: Duration::from_secs(10),
        reload_grace: Duration::from_millis(100),
    }
}

/// The directories of one user, a fake systemd over its unit directory, and a stand-in for
/// `kanata --check` that logs its arguments and exits with the code in `<root>/check-exit`.
struct World {
    dir: TempDir,
    systemd: FakeSystemd,
    links: Cell<u32>,
}

impl World {
    fn new() -> Self {
        let dir = TempDir::new();
        let unit_dir = dir.path().join("config/systemd/user");
        fs::create_dir_all(&unit_dir).unwrap();
        let kanata = dir.path().join("kanata");
        let log = dir.path().join("check.log");
        let code = dir.path().join("check-exit");
        fs::write(&code, "0").unwrap();
        fs::write(
            &kanata,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\necho 'kanata says: bad config'\nexit $(cat '{}')\n",
                log.display(),
                code.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&kanata, fs::Permissions::from_mode(0o755)).unwrap();
        let systemd = FakeSystemd::with_unit_dir(&unit_dir);
        Self {
            dir,
            systemd,
            links: Cell::new(0),
        }
    }

    fn store(&self) -> Store {
        Store::open(&self.dir.path().join("config/kanata-gui")).unwrap()
    }

    fn service(&self) -> Service<&FakeSystemd> {
        Service::new(&self.systemd, self.dir.path().join("config/systemd/user"))
    }

    fn state_dir(&self) -> PathBuf {
        self.dir.path().join("state/kanata-gui")
    }

    fn active(&self) -> PathBuf {
        self.state_dir().join(ACTIVE)
    }

    fn setup(&self, port: u16) -> Setup {
        Setup {
            kanata: self.dir.path().join("kanata"),
            state_dir: self.state_dir(),
            instance: InstanceId::Default,
            devices: Devices::Alone,
            port,
            layout: LayoutId::Iso,
            wait: Duration::from_secs(3),
        }
    }

    fn fail_check(&self) {
        fs::write(self.dir.path().join("check-exit"), "1").unwrap();
    }

    fn check_log(&self) -> String {
        fs::read_to_string(self.dir.path().join("check.log")).unwrap_or_default()
    }

    fn run(&self, addr: SocketAddr, port: u16, wanted: Option<&str>) -> Result<Activated, Error> {
        self.run_with(addr, &self.setup(port), wanted, &UinputAccess::Ready)
    }

    /// Runs `activate` with a link to `addr`, counting the links made.
    fn run_with(
        &self,
        addr: SocketAddr,
        setup: &Setup,
        wanted: Option<&str>,
        uinput: &UinputAccess,
    ) -> Result<Activated, Error> {
        let connect = || {
            self.links.set(self.links.get() + 1);
            TcpLink::connect(addr, fast())
        };
        activate(
            &self.store(),
            &self.service(),
            connect,
            setup,
            wanted,
            uinput,
        )
        .map(|(activated, _link)| activated)
    }
}

/// A kanata that greets every connection and keeps it open.
fn kanata() -> Fake {
    Fake::start(|conn| {
        conn.handshake();
        conn.hold();
    })
}

/// A port nothing listens on, for the unit; the link goes to the fake's own address.
fn free_port() -> u16 {
    Fake::unused_addr().port()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn an_empty_store_runs_the_default_preset_end_to_end() {
    let w = World::new();
    let fake = kanata();
    let port = free_port();

    let got = w.run(fake.addr, port, None).unwrap();

    assert_eq!(
        got,
        Activated {
            preset: "default".into(),
            version: "1.12.0".into(),
            layer: "base".into(),
        }
    );
    // active.kbd is the default preset's generated text, private, with no temp file left
    let want = kbd::generate(&Preset::new(LayoutId::Iso)).unwrap();
    assert_eq!(fs::read_to_string(w.active()).unwrap(), want);
    assert_eq!(names(&w.state_dir()), [ACTIVE]);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&w.active()), 0o600);
    assert_eq!(mode(&w.state_dir()), 0o700);
    // the check ran on the candidate, by path, in the state directory
    let log = w.check_log();
    let candidate = format!("--check --cfg {}/.{ACTIVE}.", w.state_dir().display());
    assert!(log.starts_with(&candidate), "{log}");
    // the default instance runs that file on that port
    let unit = fs::read_to_string(w.service().unit_path()).unwrap();
    assert!(
        unit.contains(&format!(
            "--cfg {}/active@%i.kbd --port 127.0.0.1:${{KANATA_GUI_PORT}} ",
            w.state_dir().display()
        )),
        "{unit}"
    );
    let dropin = fs::read_to_string(w.service().dropin_path()).unwrap();
    assert!(
        dropin.contains(&format!("KANATA_GUI_PORT={port}\n")),
        "{dropin}"
    );
    assert!(w.systemd.calls().contains(&START.to_owned()));
    assert_eq!(w.service().status().unwrap(), Status::Running);
    assert_eq!(w.store().list().unwrap().len(), 1);
    assert_eq!(w.links.get(), 1);
}

#[test]
fn a_config_kanata_refuses_changes_nothing_and_starts_nothing() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    fs::write(w.active(), "old").unwrap();
    w.store().save_text("broken", "(defsrc a)").unwrap();
    w.fail_check();
    let fake = kanata();

    let err = w.run(fake.addr, free_port(), Some("broken")).unwrap_err();

    let Error::Check { diagnostics } = err else {
        panic!("{err:?}")
    };
    assert!(diagnostics.contains("bad config"), "{diagnostics}");
    assert_eq!(fs::read_to_string(w.active()).unwrap(), "old");
    assert_eq!(names(&w.state_dir()), [ACTIVE]);
    assert!(w.systemd.calls().is_empty(), "{:?}", w.systemd.calls());
    assert!(!w.service().unit_path().exists());
    assert_eq!(w.links.get(), 0);
}

#[test]
fn a_taken_port_writes_and_starts_nothing() {
    let w = World::new();
    let foreign = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = foreign.local_addr().unwrap().port();

    let err = w.run(Fake::unused_addr(), port, None).unwrap_err();

    assert!(matches!(err, Error::PortTaken(p) if p == port), "{err:?}");
    assert!(!w.active().exists());
    assert!(w.systemd.calls().is_empty(), "{:?}", w.systemd.calls());
    assert_eq!(w.links.get(), 0);
}

#[test]
fn a_running_unit_is_restarted_with_a_text_preset_copied_as_it_is() {
    let w = World::new();
    w.systemd.add(
        Scope::User,
        UNIT_NAME,
        props("active", "running", "success", 42, "disabled", ""),
    );
    let text = "(defsrc a)\n;; mine\n(deflayer base b)\n";
    w.store().save_text("mine", text).unwrap();
    let fake = kanata();
    // our running kanata holds the port, so the probe must not run
    let port = fake.addr.port();

    let got = w.run(fake.addr, port, Some("mine")).unwrap();

    assert_eq!(got.preset, "mine");
    assert_eq!(fs::read_to_string(w.active()).unwrap(), text);
    let calls = w.systemd.calls();
    assert!(calls.contains(&RESTART.to_owned()), "{calls:?}");
    assert!(!calls.contains(&START.to_owned()), "{calls:?}");
}

#[test]
fn a_stopping_unit_is_restarted_without_probing_the_port_it_still_holds() {
    let w = World::new();
    w.systemd.add(
        Scope::User,
        UNIT_NAME,
        props(
            "deactivating",
            "stop-sigterm",
            "success",
            42,
            "disabled",
            "",
        ),
    );
    let fake = kanata();

    let got = w.run(fake.addr, fake.addr.port(), None).unwrap();

    assert_eq!(got.layer, "base");
    assert!(w.systemd.calls().contains(&RESTART.to_owned()));
}

#[test]
fn a_temp_file_left_by_a_crashed_apply_is_removed() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    // pid 0 never names a live process in /proc
    let stale = w.state_dir().join(format!(".{ACTIVE}.0.0.tmp"));
    let f = fs::File::create(&stale).unwrap();
    f.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let fake = kanata();

    w.run(fake.addr, free_port(), None).unwrap();

    assert_eq!(names(&w.state_dir()), [ACTIVE]);
}

#[test]
fn a_kanata_too_old_is_stopped() {
    let w = World::new();
    let fake = Fake::start(|conn| {
        conn.send("layer_change_base");
        conn.recv();
        conn.send("hello_ok_old");
        conn.hold();
    });

    let err = w.run(fake.addr, free_port(), None).unwrap_err();

    assert!(matches!(err, Error::TooOld { version: Some(_) }), "{err:?}");
    assert!(w.systemd.calls().contains(&STOP.to_owned()));
    assert_eq!(w.service().status().unwrap(), Status::Stopped);
}

#[test]
fn silence_on_the_port_reports_the_unit_and_its_journal() {
    let w = World::new();
    w.systemd
        .set_journal(&["kanata: could not grab the keyboard"]);
    let mut setup = w.setup(free_port());
    setup.wait = Duration::from_millis(300);

    let err = w
        .run_with(Fake::unused_addr(), &setup, None, &UinputAccess::Ready)
        .unwrap_err();

    let Error::NoAnswer { status, journal } = err else {
        panic!("{err:?}")
    };
    assert_eq!(status, Status::Running);
    assert_eq!(journal, ["kanata: could not grab the keyboard"]);
}

#[test]
fn a_session_without_the_uinput_group_writes_the_config_but_starts_nothing() {
    let w = World::new();

    let err = w
        .run_with(
            Fake::unused_addr(),
            &w.setup(free_port()),
            None,
            &UinputAccess::NeedsRelogin {
                group: "uinput".into(),
            },
        )
        .unwrap_err();

    assert!(
        matches!(err, Error::Service(ServiceError::LogOutAndBackIn { .. })),
        "{err:?}"
    );
    assert!(w.active().exists());
    assert!(
        !w.systemd.calls().iter().any(|c| c == START),
        "{:?}",
        w.systemd.calls()
    );
}

#[test]
fn preparing_writes_the_active_preset_config_and_starts_nothing() {
    let w = World::new();

    let path = prepare(&w.store(), &w.setup(free_port()), None).unwrap();

    assert_eq!(path, w.active());
    assert!(w.active().is_file());
    assert!(w.systemd.calls().is_empty(), "{:?}", w.systemd.calls());

    // a config kanata refuses is an error, and active.kbd stays as it was
    fs::write(w.active(), "old").unwrap();
    w.store().save_text("broken", "(defsrc a)").unwrap();
    w.fail_check();
    let err = prepare(&w.store(), &w.setup(free_port()), Some("broken")).unwrap_err();
    assert!(matches!(err, Error::Check { .. }), "{err:?}");
    assert_eq!(fs::read_to_string(w.active()).unwrap(), "old");
}

/// ADR 0029: before a file replaces an instance's, the configs of every instance must read each keyboard once at most; a
/// text preset cannot run while a keyboard is claimed.
#[test]
fn no_two_instances_read_one_keyboard() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    let claims = vec![crate::settings::Claim {
        name: "Keychron K2".into(),
        instance: 1,
        port: 21_001,
    }];
    let mut keyboard = w.setup(free_port());
    keyboard.instance = InstanceId::Keyboard(1);
    keyboard.devices = Devices::of(keyboard.instance, &claims);
    let path = prepare(&w.store(), &keyboard, None).unwrap();
    assert_eq!(path, w.state_dir().join("active@1.kbd"));
    // the default instance without the claimed name excluded would read it too
    let err = prepare(&w.store(), &w.setup(free_port()), None).unwrap_err();
    assert!(
        matches!(&err, Error::DeviceClash { name } if name == "Keychron K2"),
        "{err:?}"
    );
    assert!(!w.active().exists());
    let mut default = w.setup(free_port());
    default.devices = Devices::of(InstanceId::Default, &claims);
    prepare(&w.store(), &default, None).unwrap();
    assert!(w.active().exists());
    // a second claim of the name is refused the same way
    let mut twin = keyboard.clone();
    twin.instance = InstanceId::Keyboard(2);
    let err = prepare(&w.store(), &twin, None).unwrap_err();
    assert!(matches!(err, Error::DeviceClash { .. }), "{err:?}");
    assert!(!w.state_dir().join("active@2.kbd").exists());
    // verify checks and writes nothing
    fs::remove_file(w.state_dir().join("active@1.kbd")).unwrap();
    verify(&w.store(), &keyboard, None).unwrap();
    assert!(!w.state_dir().join("active@1.kbd").exists());
    // a text preset needs the instance alone
    w.store().save_text("mine", "(defsrc a)").unwrap();
    let err = prepare(&w.store(), &default, Some("mine")).unwrap_err();
    assert!(matches!(err, Error::TextWhileClaimed), "{err:?}");
}
