use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::kanata::tcp::fake::Fake;
use crate::kanata::tcp::{TcpLink, Timing};
use crate::layout::LayoutId;
use crate::preset::Action;
use crate::revert::Kept;
use crate::service::REVERT_TIMER;
use crate::service::fake::FakeSystemd;

const KEY_A: u16 = 30;

fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(5),
        connect_timeout: Duration::from_millis(500),
        // far past every wait here: a kanata that does not answer is NoAnswer, never TooOld
        hello_timeout: Duration::from_secs(30),
        backoff_initial: Duration::from_millis(10),
        backoff_max: Duration::from_millis(40),
        stable_after: Duration::from_secs(10),
        reload_grace: Duration::from_millis(100),
    }
}

/// A user's directories, a fake systemd and a `kanata --check` that passes until `fail_check`.
struct World {
    dir: TempDir,
    systemd: FakeSystemd,
    tcp: Fake,
}

impl World {
    fn new() -> Self {
        let dir = TempDir::new();
        fs::create_dir_all(dir.path().join("units")).unwrap();
        let kanata = dir.path().join("kanata");
        fs::write(
            &kanata,
            "#!/bin/sh\necho 'bad config'\nexit $(cat \"$(dirname \"$0\")/check-exit\")\n",
        )
        .unwrap();
        fs::write(dir.path().join("check-exit"), "0").unwrap();
        fs::set_permissions(&kanata, fs::Permissions::from_mode(0o755)).unwrap();
        let systemd = FakeSystemd::with_unit_dir(&dir.path().join("units"));
        let tcp = Fake::start(|conn| {
            conn.handshake();
            conn.hold();
        });
        Self { dir, systemd, tcp }
    }

    fn state_dir(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    fn active(&self) -> String {
        fs::read_to_string(self.state_dir().join(ACTIVE_FILE)).unwrap_or_default()
    }

    fn service(&self) -> Service<&FakeSystemd> {
        Service::new(&self.systemd, self.dir.path().join("units"))
    }

    fn apply(&self, preset: &Preset, wait: Duration) -> Result<Activated, Error> {
        let setup = Setup {
            kanata: self.dir.path().join("kanata"),
            state_dir: self.state_dir(),
            port: Fake::unused_addr().port(),
            layout: LayoutId::Ansi,
            wait,
        };
        let countdown = Countdown {
            ctl: PathBuf::from("/usr/libexec/kanata-gui/kanata-gui-ctl"),
            length: COUNTDOWN,
        };
        let addr = self.tcp.addr;
        apply(
            "main",
            preset,
            Some("before"),
            &self.service(),
            &self.systemd,
            |_port| TcpLink::connect(addr, fast()),
            &setup,
            &countdown,
            &UinputAccess::Ready,
        )
        .map(|(activated, _link)| activated)
    }

    fn revert(&self) -> revert::Reverted {
        let addr = self.tcp.addr;
        revert::revert(
            &self.state_dir(),
            &self.systemd,
            |_port| TcpLink::connect(addr, fast()),
            &Waits::default(),
        )
        .unwrap()
    }
}

fn edited() -> Preset {
    let mut preset = Preset::new(LayoutId::Ansi);
    preset.layers[0].keys.insert(KEY_A, Action::NoOp);
    preset
}

const WAIT: Duration = Duration::from_secs(3);

#[test]
fn a_config_kanata_refuses_writes_no_record_and_makes_no_timer() {
    let w = World::new();
    fs::write(w.dir.path().join("check-exit"), "1").unwrap();
    let e = w.apply(&edited(), WAIT).unwrap_err();
    assert!(
        matches!(e, Error::Activate(activate::Error::Check { .. })),
        "{e:?}"
    );
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
    assert_eq!(w.active(), "");
}

#[test]
fn an_apply_runs_the_change_and_waits_for_keep() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    fs::write(w.state_dir().join(ACTIVE_FILE), "old").unwrap();

    let got = w.apply(&edited(), WAIT).unwrap();

    assert_eq!((got.preset.as_str(), got.layer.as_str()), ("main", "base"));
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.previous_text.as_deref(), Some("old"));
    assert_eq!(record.previous_preset.as_deref(), Some("before"));
    assert_eq!(record.class, Class::Restart);
    assert!(!record.was_active);
    let timer = w.systemd.timer(REVERT_TIMER).unwrap();
    assert_eq!(timer.after, COUNTDOWN + revert::RESTART_DELAY);
    assert_eq!(w.service().status().unwrap(), Status::Running);
    // a second apply waits for the answer to the first
    assert!(matches!(w.apply(&edited(), WAIT), Err(Error::Pending)));

    assert_eq!(
        revert::keep(&w.state_dir(), &w.systemd).unwrap(),
        Kept::Kept
    );
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
}

#[test]
fn an_unanswered_apply_is_reverted_when_the_timer_fires() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    fs::write(w.state_dir().join(ACTIVE_FILE), "old").unwrap();
    w.apply(&edited(), WAIT).unwrap();

    assert!(w.systemd.fire(REVERT_TIMER).is_some());
    assert_eq!(w.revert(), revert::Reverted::Reverted);

    assert_eq!(w.active(), "old");
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    // kanata had no unit before the apply, so the revert takes the unit file away and kanata does not run
    assert_eq!(w.service().status().unwrap(), Status::NotInstalled);
}

#[test]
fn a_kanata_that_does_not_answer_is_reverted_at_once() {
    let w = World::new();
    let w = World {
        tcp: Fake::start(crate::kanata::tcp::fake::Conn::hold),
        ..w
    };
    let e = w.apply(&edited(), Duration::from_millis(300)).unwrap_err();
    assert!(
        matches!(e, Error::Reverted(activate::Error::NoAnswer { .. })),
        "{e:?}"
    );
    assert_eq!(w.active(), "");
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
}
