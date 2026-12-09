use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::kanata::tcp::fake::{Conn, Fake};
use crate::kanata::tcp::{TcpLink, Timing};
use crate::preset::Preset;
use crate::service::fake::{FakeSystemd, props};
use crate::service::{Status, UNIT_NAME};
use crate::store::{Loaded, Store};

const RESTART: &str = "user restart kanata-gui-kanata@default.service";
const STOP: &str = "user stop kanata-gui-kanata@default.service";
const STOP_TIMER: &str = "user stop kanata-gui-revert.timer";
const RELOAD: &str = "user daemon-reload";
const OLD: &str = "(defsrc a)\n(deflayer base a)\n";
const NEW: &str = "(defsrc a)\n(deflayer base b)\n";
const OLD_UNIT: &str = "[Service]\nExecStart=/usr/bin/kanata --port 127.0.0.1:21000\n";
const NEW_UNIT: &str = "[Service]\nExecStart=/usr/bin/kanata --port 127.0.0.1:22000\n";
const CTL: &str = "/usr/libexec/kanata-gui/kanata-gui-ctl";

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

fn waits() -> Waits {
    Waits {
        connect: Duration::from_millis(500),
        reload: Duration::from_secs(5),
        answer: Duration::from_millis(500),
    }
}

/// kanata that answers a reload with the fixture `result`.
fn kanata(result: &'static str) -> Fake {
    Fake::start(move |conn: &mut Conn| {
        conn.handshake();
        if conn.recv().is_some() {
            conn.send("status_ok");
            conn.send(result);
        }
        conn.hold();
    })
}

/// A state directory, a unit directory, the fake manager and a fake kanata, after an apply changed active.kbd from
/// [`OLD`] to [`NEW`] and the preset from `old` to `new`.
struct Rig {
    dir: TempDir,
    fake: FakeSystemd,
    kanata: Fake,
}

impl Rig {
    fn new(reload_result: &'static str) -> Self {
        let dir = TempDir::new();
        fs::create_dir_all(dir.path().join("units")).unwrap();
        fs::create_dir_all(dir.path().join("state")).unwrap();
        fs::write(dir.path().join("state/active.kbd"), NEW).unwrap();
        fs::write(
            dir.path().join("state/state.toml"),
            "version = 1\nactive_preset = \"new\"\n",
        )
        .unwrap();
        let fake = FakeSystemd::with_unit_dir(&dir.path().join("units"));
        Self {
            dir,
            fake,
            kanata: kanata(reload_result),
        }
    }

    fn state(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    fn unit_file(&self) -> PathBuf {
        self.dir.path().join("units").join(UNIT_NAME)
    }

    /// The record the apply wrote.
    fn record(&self, class: Class) -> Record {
        Record {
            instance: Some(InstanceId::Default),
            active: self.state().join("active.kbd"),
            previous_text: Some(OLD.to_owned()),
            previous_preset: Some("old".to_owned()),
            was_active: true,
            class,
            id: "apply-1".to_owned(),
            port: self.kanata.addr.port(),
            unit: None,
            trial: None,
        }
    }

    /// kanata's unit, loaded with `state`.
    fn unit(&self, active: &str, sub: &str) {
        self.fake.add(
            Scope::User,
            UNIT_NAME,
            props(active, sub, "success", 4242, "enabled", ""),
        );
    }

    /// Writes the record and makes the timer, as the apply does.
    fn apply(&self, record: &Record) {
        write(&self.state(), record).unwrap();
        schedule(
            &self.fake,
            Path::new(CTL),
            &self.state(),
            record.class.timer_length(Duration::from_secs(15)),
        )
        .unwrap();
    }

    /// What `kanata-gui-ctl revert` does.
    fn revert(&self) -> Result<Reverted, Error> {
        revert(
            &self.state(),
            &self.fake,
            |port| TcpLink::connect(SocketAddr::from(([127, 0, 0, 1], port)), fast()),
            &waits(),
        )
    }

    /// The timer fires with the frontend gone: the user manager runs its command, which is `kanata-gui-ctl revert` on
    /// this state directory.
    fn fire(&self) -> Result<Reverted, Error> {
        let t = self.fake.fire(REVERT_TIMER).expect("the timer waits");
        assert_eq!(
            t.command,
            [CTL, "revert", "--state-dir", self.state().to_str().unwrap()]
        );
        self.revert()
    }

    fn active(&self) -> Option<String> {
        fs::read_to_string(self.state().join("active.kbd")).ok()
    }

    fn preset(&self) -> Option<String> {
        Slot::<State>::open(&self.state())
            .value()
            .active_preset
            .clone()
    }

    fn pending(&self) -> bool {
        self.state().join(RECORD_FILE).exists()
    }

    fn reloads_sent(&self) -> usize {
        self.kanata
            .received()
            .iter()
            .filter(|l| l.contains("Reload"))
            .count()
    }
}

use std::net::SocketAddr;

#[test]
fn the_record_round_trips_with_a_version_and_mode_0600() {
    let rig = Rig::new("reload_result_ok");
    let mut record = rig.record(Class::Restart);
    record.unit = Some(UnitBackup {
        path: rig.unit_file(),
        previous_text: None,
    });
    record.previous_text = None;
    write(&rig.state(), &record).unwrap();
    let path = rig.state().join(RECORD_FILE);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("version = 2\n"), "{text}");
    assert!(text.contains("instance = \"default\""), "{text}");
    assert!(text.contains("class = \"restart\""), "{text}");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(read(&rig.state()).unwrap(), Some(record));
}

fn draft() -> Trial {
    Trial::text("work", "(defsrc a)\n(deflayer base b)\n")
}

fn store_of(rig: &Rig) -> Store {
    Store::open(&rig.dir.path().join("config")).unwrap()
}

/// A trial that this build cannot save: the preset is of a schema from the future.
fn future() -> Trial {
    Trial {
        name: "main".to_owned(),
        kind: TrialKind::App,
        content: "{\"schema\":99}".to_owned(),
    }
}

#[test]
fn a_trial_round_trips_in_the_record_and_is_saved_by_keep_from_any_session() {
    let rig = Rig::new("reload_result_ok");
    let mut preset = Preset::new(crate::layout::LayoutId::Ansi);
    preset.layers[0]
        .keys
        .insert(30, crate::preset::Action::NoOp);
    let store = store_of(&rig);
    for trial in [draft(), Trial::app("main", &preset).unwrap()] {
        // the stored preset the apply started from
        match trial.kind {
            TrialKind::Text => store.save_text(&trial.name, "old").unwrap(),
            TrialKind::App => store
                .save(&trial.name, &Preset::new(crate::layout::LayoutId::Ansi))
                .unwrap(),
        }
        let record = rig.record(Class::Reload).with_trial(Some(&trial)).unwrap();
        rig.apply(&record);
        let text = fs::read_to_string(rig.state().join(RECORD_FILE)).unwrap();
        assert!(text.contains("[trial]"), "{text}");
        assert_eq!(
            read(&rig.state()).unwrap().unwrap().trial().unwrap(),
            Some(trial.clone())
        );

        // a session that knows nothing but the record: it keeps and saves the trial
        let kept = keep_saving(&rig.state(), &rig.fake, &store);
        assert_eq!(kept.unwrap(), Kept::Kept);
        assert!(!rig.pending());
        assert_eq!(outcome(&rig.state(), "apply-1"), Some(Outcome::Kept));
        match (trial.kind, store.load(&trial.name).unwrap()) {
            (TrialKind::Text, Loaded::Text(text)) => assert_eq!(text, trial.content),
            (TrialKind::App, Loaded::App(saved)) => assert_eq!(saved, preset),
            (_, other) => panic!("{other:?}"),
        }
        store.delete(&trial.name).unwrap();
    }
}

#[test]
fn a_record_without_a_trial_or_an_id_still_reverts_and_keeps_without_saving() {
    // the format of #21, before the trial and the id: neither key
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    let mut record = rig.record(Class::Reload);
    record.id = String::new();
    rig.apply(&record);
    let text = fs::read_to_string(rig.state().join(RECORD_FILE)).unwrap();
    assert!(!text.contains("trial"), "{text}");
    let old = read(&rig.state()).unwrap().unwrap();
    assert_eq!((old.trial().unwrap(), old.id.as_str()), (None, ""));
    assert_eq!(
        keep_saving(&rig.state(), &rig.fake, &store_of(&rig)).unwrap(),
        Kept::Kept
    );
    // no id, so no marker
    assert!(!rig.state().join(OUTCOME_FILE).exists());

    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    let mut record = rig.record(Class::Reload);
    record.id = String::new();
    rig.apply(&record);
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(rig.active().as_deref(), Some(OLD));
}

#[test]
fn a_trial_this_build_does_not_understand_is_refused_by_keep_and_ignored_by_revert() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    // a newer build's record: a kind of trial and a key this one does not know
    let path = rig.state().join(RECORD_FILE);
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("[trial]\nname = \"work\"\nkind = \"macro\"\ncontent = \"x\"\nextra = 1\n");
    fs::write(&path, text).unwrap();
    assert!(read(&rig.state()).unwrap().unwrap().trial().is_err());

    let kept = keep_saving(&rig.state(), &rig.fake, &store_of(&rig)).unwrap();
    assert!(matches!(kept, Kept::Refused(_)), "{kept:?}");
    // nothing was kept: the record and the timer stay, and the config is not lost
    assert!(rig.pending());
    assert!(rig.fake.timer(REVERT_TIMER).is_some());
    assert_eq!(rig.active().as_deref(), Some(NEW));

    // the revert does not read the trial at all
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(rig.active().as_deref(), Some(OLD));
}

#[test]
fn a_trial_the_store_would_refuse_is_refused_before_the_timer_is_touched() {
    // a schema from the future, and a name that the other kind has
    for (trial, seed_app) in [(future(), true), (Trial::text("main", "(defsrc a)"), true)] {
        let rig = Rig::new("reload_result_ok");
        rig.unit("active", "running");
        let store = store_of(&rig);
        if seed_app {
            store
                .save("main", &Preset::new(crate::layout::LayoutId::Ansi))
                .unwrap();
        }
        rig.apply(&rig.record(Class::Reload).with_trial(Some(&trial)).unwrap());
        rig.fake.clear_calls();

        let kept = keep_saving(&rig.state(), &rig.fake, &store).unwrap();
        assert!(matches!(kept, Kept::Refused(_)), "{kept:?}");
        assert_eq!(
            rig.fake.calls(),
            Vec::<String>::new(),
            "no timer was stopped"
        );
        assert!(rig.pending());
        assert!(rig.fake.timer(REVERT_TIMER).is_some());
        assert_eq!(rig.active().as_deref(), Some(NEW));
        assert_eq!(outcome(&rig.state(), "apply-1"), None);

        // Revert still works
        assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
        assert_eq!(rig.active().as_deref(), Some(OLD));
        assert_eq!(outcome(&rig.state(), "apply-1"), Some(Outcome::Reverted));
        assert!(matches!(store.load("main").unwrap(), Loaded::App(_)));
    }
}

#[test]
fn a_trial_that_is_too_large_is_refused() {
    let rig = Rig::new("reload_result_ok");
    let big = Trial::text("work", &"a".repeat(MAX_TRIAL_BYTES + 1));
    let record = rig.record(Class::Reload).with_trial(Some(&big)).unwrap();
    assert!(record.trial().is_err());
}

#[test]
fn a_record_over_the_cap_is_not_written_and_not_read() {
    let rig = Rig::new("reload_result_ok");
    let mut record = rig.record(Class::Reload);
    record.previous_text = Some("a".repeat(MAX_RECORD_BYTES));
    assert!(matches!(
        write(&rig.state(), &record),
        Err(Error::Record { .. })
    ));
    assert!(!rig.pending());
    fs::write(
        rig.state().join(RECORD_FILE),
        "a".repeat(MAX_RECORD_BYTES + 1),
    )
    .unwrap();
    assert!(read(&rig.state()).is_err());
}

#[test]
fn a_preset_renamed_or_deleted_meanwhile_is_not_saved_again() {
    let rig = Rig::new("reload_result_ok");
    let store = store_of(&rig);
    rig.apply(
        &rig.record(Class::Reload)
            .with_trial(Some(&draft()))
            .unwrap(),
    );
    let kept = keep_saving(&rig.state(), &rig.fake, &store).unwrap();
    assert!(matches!(kept, Kept::KeptUnsaved(_)), "{kept:?}");
    // the config stays, and the preset did not come back
    assert!(!rig.pending());
    assert_eq!(rig.fake.timer(REVERT_TIMER), None);
    assert_eq!(store.list().unwrap(), []);
}

#[test]
fn keep_and_revert_leave_the_marker_of_their_record() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    assert_eq!(outcome(&rig.state(), "apply-1"), None);
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(outcome(&rig.state(), "apply-1"), Some(Outcome::Reverted));
    assert_eq!(outcome(&rig.state(), "another"), None);
    assert_eq!(outcome(&rig.state(), ""), None);
    assert_eq!(
        fs::metadata(rig.state().join(OUTCOME_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );

    // the next apply, kept: the marker follows the newest record
    let mut next = rig.record(Class::Reload);
    next.id = "apply-2".to_owned();
    rig.apply(&next);
    assert_eq!(keep(&rig.state(), &rig.fake).unwrap(), Kept::Kept);
    assert_eq!(outcome(&rig.state(), "apply-2"), Some(Outcome::Kept));
    assert_eq!(outcome(&rig.state(), "apply-1"), None);
}

#[test]
fn a_record_of_a_newer_version_or_without_one_is_not_read() {
    let rig = Rig::new("reload_result_ok");
    let path = rig.state().join(RECORD_FILE);
    fs::write(&path, "version = 3\n").unwrap();
    assert!(
        matches!(read(&rig.state()), Err(Error::Record { reason, .. }) if reason.contains("newer"))
    );
    fs::write(&path, "port = 1\n").unwrap();
    assert!(matches!(read(&rig.state()), Err(Error::Record { .. })));
    assert_eq!(read(&rig.dir.path().join("missing")).unwrap(), None);
}

#[test]
fn the_timer_runs_ctl_after_the_countdown_and_a_restart_adds_kanatas_start() {
    let rig = Rig::new("reload_result_ok");
    rig.apply(&rig.record(Class::Reload));
    let t = rig.fake.timer(REVERT_TIMER).unwrap();
    assert_eq!(t.service, REVERT_SERVICE);
    assert_eq!(t.after, Duration::from_secs(15));
    assert_eq!(
        remaining(&rig.fake, rig.fake.monotonic()).unwrap(),
        Some(Duration::from_secs(15))
    );
    assert_eq!(
        remaining(&rig.fake, rig.fake.monotonic() + Duration::from_secs(4)).unwrap(),
        Some(Duration::from_secs(11))
    );
    assert_eq!(
        Class::Restart.timer_length(Duration::from_secs(15)),
        Duration::from_secs(18)
    );
    // a second timer while the first waits is refused, as systemd refuses a loaded name
    assert!(
        schedule(
            &rig.fake,
            Path::new(CTL),
            &rig.state(),
            Duration::from_secs(1)
        )
        .is_err()
    );
}

#[test]
fn a_reload_class_change_is_reverted_by_a_reload_when_the_timer_fires() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    rig.fake.clear_calls();
    assert_eq!(rig.fire().unwrap(), Reverted::Reverted);
    assert_eq!(rig.active().as_deref(), Some(OLD));
    assert_eq!(rig.preset().as_deref(), Some("old"));
    assert_eq!(rig.reloads_sent(), 1);
    assert_eq!(
        rig.fake.calls(),
        Vec::<String>::new(),
        "no restart, no reload of the manager"
    );
    assert!(!rig.pending());
    assert_eq!(remaining(&rig.fake, rig.fake.monotonic()).unwrap(), None);
}

#[test]
fn a_reload_that_fails_restarts_kanata() {
    let rig = Rig::new("reload_result_failed");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    rig.fake.clear_calls();
    rig.fire().unwrap();
    assert_eq!(rig.reloads_sent(), 1);
    assert_eq!(rig.fake.calls(), [RESTART]);
    assert_eq!(rig.active().as_deref(), Some(OLD));
}

#[test]
fn a_restart_class_change_restores_the_unit_file_and_restarts() {
    let rig = Rig::new("reload_result_ok");
    fs::write(rig.unit_file(), OLD_UNIT).unwrap();
    rig.fake.daemon_reload(Scope::User).unwrap();
    rig.unit("active", "running");
    // the apply changed the port: a new unit file, loaded
    fs::write(rig.unit_file(), NEW_UNIT).unwrap();
    rig.fake.daemon_reload(Scope::User).unwrap();
    let mut record = rig.record(Class::Restart);
    record.unit = Some(UnitBackup {
        path: rig.unit_file(),
        previous_text: Some(OLD_UNIT.to_owned()),
    });
    rig.apply(&record);
    rig.fake.clear_calls();
    rig.fire().unwrap();
    assert_eq!(fs::read_to_string(rig.unit_file()).unwrap(), OLD_UNIT);
    assert!(
        !rig.fake
            .properties(Scope::User, UNIT_NAME)
            .unwrap()
            .need_daemon_reload
    );
    assert_eq!(rig.fake.calls(), [RELOAD, RESTART]);
    assert_eq!(rig.reloads_sent(), 0, "a restart, not a reload");
    assert_eq!(rig.active().as_deref(), Some(OLD));
    assert!(!rig.pending());
}

#[test]
fn a_kanata_that_is_not_running_stays_stopped() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    // the emergency exit, during the countdown
    rig.fake.emergency_exit(UNIT_NAME);
    rig.fake.clear_calls();
    rig.fire().unwrap();
    assert_eq!(rig.fake.calls(), Vec::<String>::new());
    assert_eq!(rig.reloads_sent(), 0);
    assert_eq!(rig.active().as_deref(), Some(OLD));
    assert!(!rig.pending());
}

#[test]
fn a_unit_that_was_not_active_before_the_apply_is_stopped() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    let mut record = rig.record(Class::Restart);
    record.was_active = false;
    record.previous_text = None;
    record.previous_preset = None;
    rig.apply(&record);
    rig.fake.clear_calls();
    rig.fire().unwrap();
    assert_eq!(rig.fake.calls(), [STOP]);
    assert_eq!(rig.active(), None, "there was no active.kbd before");
    assert_eq!(rig.preset(), None);
}

#[test]
fn with_no_record_nothing_is_done_and_nothing_is_created() {
    let rig = Rig::new("reload_result_ok");
    rig.fake.set_unreachable(true);
    assert_eq!(rig.revert().unwrap(), Reverted::NothingPending);
    assert!(!rig.state().join(LOCK_FILE).exists());
    assert_eq!(rig.active().as_deref(), Some(NEW));
    let gone = rig.dir.path().join("never-made");
    assert_eq!(
        revert(
            &gone,
            &rig.fake,
            |_| -> TcpLink { unreachable!() },
            &waits()
        )
        .unwrap(),
        Reverted::NothingPending
    );
    assert!(!gone.exists());
}

#[test]
fn a_second_run_does_nothing() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    rig.fake.clear_calls();
    fs::write(rig.state().join("active.kbd"), NEW).unwrap();
    assert_eq!(rig.revert().unwrap(), Reverted::NothingPending);
    assert_eq!(rig.fake.calls(), Vec::<String>::new());
    assert_eq!(rig.active().as_deref(), Some(NEW));
    assert_eq!(rig.reloads_sent(), 1);
}

#[test]
fn revert_now_stops_the_waiting_timer() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    rig.fake.clear_calls();
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(rig.fake.calls(), [STOP_TIMER]);
    assert_eq!(rig.fake.timer(REVERT_TIMER), None);
    assert_eq!(rig.active().as_deref(), Some(OLD));
}

#[test]
fn keep_stops_the_timer_and_removes_the_record() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    rig.fake.clear_calls();
    assert_eq!(keep(&rig.state(), &rig.fake).unwrap(), Kept::Kept);
    assert_eq!(rig.fake.calls(), [STOP_TIMER]);
    assert_eq!(rig.fake.timer(REVERT_TIMER), None);
    assert_eq!(
        rig.fake
            .properties(Scope::User, REVERT_SERVICE)
            .unwrap()
            .load_state,
        "not-found",
        "stopping the timer unloads its service"
    );
    assert!(!rig.pending());
    assert_eq!(rig.active().as_deref(), Some(NEW));
    assert_eq!(keep(&rig.state(), &rig.fake).unwrap(), Kept::NothingPending);
    assert_eq!(rig.revert().unwrap(), Reverted::NothingPending);
}

#[test]
fn keep_during_a_revert_says_so_and_keeps_nothing() {
    let rig = Rig::new("reload_result_ok");
    rig.apply(&rig.record(Class::Reload));
    let _held = lock(&rig.state()).unwrap();
    assert_eq!(keep(&rig.state(), &rig.fake).unwrap(), Kept::Reverting);
    assert!(rig.pending());
    assert!(rig.fake.timer(REVERT_TIMER).is_some());
}

#[test]
fn a_record_without_a_timer_is_orphaned_and_reverted() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    assert!(!orphaned(&rig.state(), &rig.fake).unwrap(), "no record");
    rig.apply(&rig.record(Class::Reload));
    assert!(
        !orphaned(&rig.state(), &rig.fake).unwrap(),
        "the timer waits"
    );
    // the timer fired and its service runs the revert
    let t = rig.fake.fire(REVERT_TIMER).unwrap();
    rig.fake.add(
        Scope::User,
        &t.service,
        props("activating", "start", "success", 77, "transient", ""),
    );
    assert!(
        !orphaned(&rig.state(), &rig.fake).unwrap(),
        "the revert runs"
    );
    // a logout: the user manager stopped, and the timer with it
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    write(&rig.state(), &rig.record(Class::Reload)).unwrap();
    assert!(orphaned(&rig.state(), &rig.fake).unwrap());
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(rig.active().as_deref(), Some(OLD));
    assert!(!orphaned(&rig.state(), &rig.fake).unwrap());
}

#[test]
fn a_record_whose_apply_holds_the_lock_is_not_orphaned() {
    let rig = Rig::new("reload_result_ok");
    let held = lock(&rig.state()).unwrap();
    // the apply wrote the record and has not made the timer yet
    write(&rig.state(), &rig.record(Class::Reload)).unwrap();
    assert!(!orphaned(&rig.state(), &rig.fake).unwrap());
    drop(held);
    assert!(orphaned(&rig.state(), &rig.fake).unwrap());
}

#[test]
fn a_unit_that_failed_with_the_new_config_is_restarted_on_the_old_one() {
    let rig = Rig::new("reload_result_ok");
    let mut record = rig.record(Class::Restart);
    record.unit = None;
    rig.apply(&record);
    rig.fake.add(
        Scope::User,
        UNIT_NAME,
        props("failed", "failed", "start-limit-hit", 0, "enabled", ""),
    );
    rig.fake.clear_calls();
    rig.fire().unwrap();
    assert_eq!(
        rig.fake.calls(),
        [
            "user reset-failed kanata-gui-kanata@default.service",
            RESTART
        ]
    );
    assert_eq!(
        Status::from_properties(&rig.fake.properties(Scope::User, UNIT_NAME).unwrap()),
        Status::Running
    );
}

#[test]
fn a_failed_step_leaves_the_record_for_the_next_session() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.apply(&rig.record(Class::Reload));
    rig.fake.fire(REVERT_TIMER);
    rig.fake.set_unreachable(true);
    assert!(matches!(rig.revert(), Err(Error::Systemd(_))));
    assert!(rig.pending());
    rig.fake.set_unreachable(false);
    assert_eq!(rig.revert().unwrap(), Reverted::Reverted);
    assert_eq!(
        Status::from_properties(&rig.fake.properties(Scope::User, UNIT_NAME).unwrap()),
        Status::Running
    );
}

#[test]
fn the_monotonic_clock_moves_forward() {
    let a = monotonic_now();
    let b = monotonic_now();
    assert!(a > Duration::ZERO && b >= a);
}

/// ADR 0029: a version 1 record is the single unit's, and its revert restarts that unit and puts back `active_preset`.
#[test]
fn a_version_1_record_reverts_the_single_unit() {
    let rig = Rig::new("reload_result_ok");
    rig.fake.add(
        Scope::User,
        LEGACY_UNIT_NAME,
        props("active", "running", "success", 4242, "enabled", ""),
    );
    let mut record = rig.record(Class::Restart);
    record.instance = None;
    rig.apply(&record);
    let path = rig.state().join(RECORD_FILE);
    let text = fs::read_to_string(&path).unwrap();
    // a version 2 record with no instance is not taken for the single unit's
    assert!(matches!(read(&rig.state()), Err(Error::Record { .. })));
    fs::write(&path, text.replacen("version = 2", "version = 1", 1)).unwrap();
    assert_eq!(read(&rig.state()).unwrap().unwrap().instance, None);
    rig.fake.clear_calls();
    assert_eq!(rig.fire().unwrap(), Reverted::Reverted);
    assert!(
        rig.fake
            .calls()
            .contains(&"user restart kanata-gui-kanata.service".to_owned()),
        "{:?}",
        rig.fake.calls()
    );
    assert_eq!(rig.active().as_deref(), Some(OLD));
    assert_eq!(rig.preset().as_deref(), Some("old"));
}

/// A keyboard's record restores that instance's preset and brings that instance back, leaving the default one alone.
#[test]
fn a_keyboards_record_reverts_its_instance_only() {
    let rig = Rig::new("reload_result_ok");
    rig.unit("active", "running");
    rig.fake.add(
        Scope::User,
        "kanata-gui-kanata@1.service",
        props("active", "running", "success", 4243, "enabled", ""),
    );
    let mut record = rig.record(Class::Restart);
    record.instance = Some(InstanceId::Keyboard(1));
    rig.apply(&record);
    rig.fake.clear_calls();
    assert_eq!(rig.fire().unwrap(), Reverted::Reverted);
    let calls = rig.fake.calls();
    assert!(
        calls.contains(&"user restart kanata-gui-kanata@1.service".to_owned()),
        "{calls:?}"
    );
    assert!(!calls.iter().any(|c| c.ends_with(UNIT_NAME)), "{calls:?}");
    let state = Slot::<State>::open(&rig.state()).value().clone();
    assert_eq!(state.active(InstanceId::Keyboard(1)), Some("old"));
    assert_eq!(state.active_preset.as_deref(), Some("new"));
}
