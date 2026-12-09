use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::kanata::tcp::fake::{Conn, Fake};
use crate::kanata::tcp::{TcpLink, Timing};
use crate::layout::LayoutId;
use crate::preset::Action;
use crate::revert::{Kept, TrialKind};
use crate::service::REVERT_TIMER;
use crate::service::fake::FakeSystemd;

const KEY_A: u16 = 30;

/// The default instance's active file.
const ACTIVE: &str = "active@default.kbd";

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
    port: u16,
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
        Self {
            dir,
            systemd,
            tcp,
            port: Fake::unused_addr().port(),
        }
    }

    fn state_dir(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    fn active(&self) -> String {
        fs::read_to_string(self.state_dir().join(ACTIVE)).unwrap_or_default()
    }

    fn service(&self) -> Service<&FakeSystemd> {
        Service::new(&self.systemd, self.dir.path().join("units"))
    }

    fn apply(&self, preset: &Preset, wait: Duration) -> Result<Activated, Error> {
        self.apply_after(preset, wait, None)
    }

    /// An apply after kanata was last reloaded from `last_reload`.
    fn apply_after(
        &self,
        preset: &Preset,
        wait: Duration,
        last_reload: Option<&str>,
    ) -> Result<Activated, Error> {
        let setup = Setup {
            kanata: self.dir.path().join("kanata"),
            state_dir: self.state_dir(),
            instance: crate::instance::InstanceId::Default,
            devices: kbd::Devices::Alone,
            port: self.port,
            layout: LayoutId::Ansi,
            wait,
        };
        let countdown = Countdown {
            ctl: PathBuf::from("/usr/libexec/kanata-gui/kanata-gui-ctl"),
            length: COUNTDOWN,
            waits: Waits {
                connect: Duration::from_secs(2),
                reload: Duration::from_secs(1),
                answer: Duration::from_secs(1),
            },
            last_reload: last_reload.map(str::to_owned),
            previous_generated: true,
            save_trial: true,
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
    fs::write(w.state_dir().join(ACTIVE), "old").unwrap();

    let got = w.apply(&edited(), WAIT).unwrap();

    assert_eq!((got.preset.as_str(), got.layer.as_str()), ("main", "base"));
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.previous_text.as_deref(), Some("old"));
    assert_eq!(record.previous_preset.as_deref(), Some("before"));
    assert_eq!(record.class, Class::Restart);
    assert!(!record.was_active);
    let trial = record.trial().unwrap().unwrap();
    assert_eq!((trial.name.as_str(), trial.kind), ("main", TrialKind::App));
    let timer = w.systemd.timer(REVERT_TIMER).unwrap();
    assert_eq!(timer.after, COUNTDOWN + revert::RESTART_DELAY);
    assert_eq!(w.service().status().unwrap(), Status::Running);
    // a second apply waits for the answer to the first
    assert!(matches!(w.apply(&edited(), WAIT), Err(Error::Pending)));

    // Keep saves what the record holds: any session could do this, not only the one that applied
    let store = crate::store::Store::open(&w.dir.path().join("config")).unwrap();
    store.save("main", &Preset::new(LayoutId::Ansi)).unwrap();
    assert_eq!(
        revert::keep_saving(&w.state_dir(), &w.systemd, &store).unwrap(),
        Kept::Kept
    );
    assert!(matches!(
        store.load("main").unwrap(),
        crate::store::Loaded::App(saved) if saved == edited()
    ));
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
}

#[test]
fn an_unanswered_apply_is_reverted_when_the_timer_fires() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    fs::write(w.state_dir().join(ACTIVE), "old").unwrap();
    w.apply(&edited(), WAIT).unwrap();

    assert!(w.systemd.fire(REVERT_TIMER).is_some());
    assert_eq!(w.revert(), revert::Reverted::Reverted);

    assert_eq!(w.active(), "old");
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    // kanata had no instance before the apply, so the revert takes its drop-in away and kanata does not run; the template,
    // which a change on trial never touches (ADR 0029), stays
    assert_eq!(w.service().status().unwrap(), Status::Stopped);
    assert!(!w.service().dropin_path().exists());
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

/// A kanata that answers a reload with the fixture `result` and a layer request with `nav`; with `dies` it hangs up
/// right after the reload.
fn kanata(result: &'static str, dies: bool) -> Fake {
    Fake::start(move |conn: &mut Conn| {
        conn.handshake();
        while let Some(line) = conn.recv() {
            if line.contains("Reload") {
                conn.send("status_ok");
                conn.send(result);
                if dies {
                    return;
                }
            } else if line.contains("RequestCurrentLayerName") {
                conn.send("current_layer_name");
            }
        }
    })
}

fn other() -> Preset {
    let mut preset = edited();
    preset.layers[0].keys.insert(KEY_A + 1, Action::NoOp);
    preset
}

fn reloads(w: &World) -> usize {
    w.tcp
        .received()
        .iter()
        .filter(|l| l.contains("Reload"))
        .count()
}

/// A world whose unit runs the app's own config from an apply the user kept, with a kanata that behaves as asked.
fn running(result: &'static str, dies: bool) -> World {
    let w = World::new();
    w.apply(&edited(), WAIT).unwrap();
    revert::keep(&w.state_dir(), &w.systemd).unwrap();
    w.systemd.clear_calls();
    World {
        tcp: kanata(result, dies),
        ..w
    }
}

#[test]
fn a_change_to_a_running_unit_is_reloaded_not_restarted() {
    let w = running("reload_result_ok", false);

    let got = w.apply(&other(), WAIT).unwrap();

    assert_eq!(got.layer, "nav");
    assert_eq!(w.active(), kbd::generate(&other()).unwrap());
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Reload);
    assert!(record.unit.is_none());
    assert_eq!(record.instance, Some(crate::instance::InstanceId::Default));
    assert_eq!(w.systemd.timer(REVERT_TIMER).unwrap().after, COUNTDOWN);
    assert_eq!(reloads(&w), 1);
    assert!(
        !w.systemd.calls().iter().any(|c| c.contains("restart")),
        "{:?}",
        w.systemd.calls()
    );
    assert_eq!(
        revert::keep(&w.state_dir(), &w.systemd).unwrap(),
        Kept::Kept
    );
}

#[test]
fn the_timer_firing_after_a_reload_puts_the_previous_config_back_by_a_reload() {
    let w = running("reload_result_ok", false);
    w.apply(&other(), WAIT).unwrap();

    assert!(w.systemd.fire(REVERT_TIMER).is_some());
    assert_eq!(w.revert(), revert::Reverted::Reverted);

    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    assert_eq!(reloads(&w), 2);
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert!(!w.systemd.calls().iter().any(|c| c.contains("restart")));
}

#[test]
fn a_reload_kanata_refuses_is_reverted_at_once() {
    let w = running("reload_result_failed", false);

    let e = w.apply(&other(), WAIT).unwrap_err();

    assert!(
        matches!(e, Error::Reverted(activate::Error::ReloadRefused { .. })),
        "{e:?}"
    );
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
}

#[test]
fn a_reload_that_times_out_counts_as_a_failure() {
    let w = running("reload_result_timeout", false);

    let e = w.apply(&other(), WAIT).unwrap_err();

    assert!(
        matches!(e, Error::Reverted(activate::Error::ReloadRefused { .. })),
        "{e:?}"
    );
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
}

#[test]
fn a_kanata_that_dies_after_the_reload_is_reverted_at_once() {
    let w = running("reload_result_ok", true);

    let e = w.apply(&other(), Duration::from_millis(500)).unwrap_err();

    assert!(
        matches!(e, Error::Reverted(activate::Error::NoAnswer { .. })),
        "{e:?}"
    );
    assert_eq!(w.active(), kbd::generate(&edited()).unwrap());
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
}

#[test]
fn a_changed_port_is_a_restart_that_rewrites_the_unit() {
    let w = running("reload_result_ok", false);
    let w = World {
        port: Fake::unused_addr().port(),
        ..w
    };

    w.apply(&other(), WAIT).unwrap();

    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    // the backup is the instance's port drop-in
    assert_eq!(record.unit.map(|u| u.path), Some(w.service().dropin_path()));
    assert_eq!(reloads(&w), 0);
}

#[test]
fn a_text_preset_in_place_is_restarted_over() {
    let w = running("reload_result_ok", false);
    // the user activated a text preset: the app does not know its defcfg
    fs::write(
        w.state_dir().join(ACTIVE),
        "(defcfg linux-dev (/dev/input/x))\n(defsrc a)\n(deflayer x a)\n",
    )
    .unwrap();

    w.apply(&other(), WAIT).unwrap();

    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    assert!(w.systemd.calls().iter().any(|c| c.contains("restart")));
    assert_eq!(reloads(&w), 0);
}

#[test]
fn a_reload_from_elsewhere_makes_the_next_apply_a_restart() {
    let w = running("reload_result_ok", false);
    let ours = w.state_dir().join(ACTIVE);

    w.apply_after(&other(), WAIT, Some("/home/user/other.kbd"))
        .unwrap();
    assert_eq!(
        revert::read(&w.state_dir()).unwrap().unwrap().class,
        Class::Restart
    );
    revert::keep(&w.state_dir(), &w.systemd).unwrap();

    // a reload of our own file is the one the app expects
    w.apply_after(&edited(), WAIT, ours.to_str()).unwrap();
    assert_eq!(
        revert::read(&w.state_dir()).unwrap().unwrap().class,
        Class::Reload
    );
}

/// The text of a text preset, whose `defcfg` the app does not read.
const TEXT: &str = "(defcfg process-unmapped-keys no)\n(defsrc a)\n(deflayer base a)\n";

impl World {
    /// An apply of the stored preset `loaded` over what runs.
    fn switch(&self, loaded: &Loaded) -> Result<Activated, Error> {
        let setup = Setup {
            kanata: self.dir.path().join("kanata"),
            state_dir: self.state_dir(),
            instance: crate::instance::InstanceId::Default,
            devices: kbd::Devices::Alone,
            port: self.port,
            layout: LayoutId::Ansi,
            wait: WAIT,
        };
        let countdown = Countdown {
            ctl: PathBuf::from("/usr/libexec/kanata-gui/kanata-gui-ctl"),
            length: COUNTDOWN,
            waits: Waits {
                connect: Duration::from_secs(2),
                reload: Duration::from_secs(1),
                answer: Duration::from_secs(1),
            },
            last_reload: None,
            previous_generated: true,
            save_trial: false,
        };
        let addr = self.tcp.addr;
        apply_loaded(
            "work",
            loaded,
            Some("main"),
            &self.service(),
            &self.systemd,
            |_port| TcpLink::connect(addr, fast()),
            &setup,
            &countdown,
            &UinputAccess::Ready,
        )
        .map(|(activated, _link)| activated)
    }
}

#[test]
fn switching_to_an_app_preset_with_the_same_device_options_reloads() {
    let w = running("reload_result_ok", false);

    let got = w.switch(&Loaded::App(other())).unwrap();

    assert_eq!(got.preset, "work");
    assert_eq!(w.active(), kbd::generate(&other()).unwrap());
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Reload);
    assert_eq!(record.previous_preset.as_deref(), Some("main"));
    assert_eq!(reloads(&w), 1);
}

#[test]
fn switching_to_a_text_preset_restarts_the_unit_with_its_text() {
    let w = running("reload_result_ok", false);

    w.switch(&Loaded::Text(TEXT.to_owned())).unwrap();

    assert_eq!(w.active(), TEXT);
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    assert!(w.systemd.calls().iter().any(|c| c.contains("restart")));
    assert_eq!(reloads(&w), 0);
}

#[test]
fn a_text_preset_kanata_refuses_changes_nothing() {
    let w = running("reload_result_ok", false);
    let before = w.active();
    fs::write(w.dir.path().join("check-exit"), "1").unwrap();

    let e = w.switch(&Loaded::Text(TEXT.to_owned())).unwrap_err();

    assert!(
        matches!(e, Error::Activate(activate::Error::Check { .. })),
        "{e:?}"
    );
    assert_eq!(w.active(), before);
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
}

#[test]
fn switching_while_the_unit_is_stopped_starts_it() {
    let w = World::new();

    w.switch(&Loaded::App(other())).unwrap();

    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert!(!record.was_active);
    assert_eq!(record.class, Class::Restart);
    assert_eq!(w.active(), kbd::generate(&other()).unwrap());
}

#[test]
fn a_changed_device_option_is_a_restart() {
    let generated = kbd::generate(&edited()).unwrap();
    let active = Path::new("/state/active.kbd");
    let with_option = generated.replace("(defcfg", "(defcfg\n  linux-dev (/dev/input/x)");
    let reload = |new: &str| reload_is_enough(Some(&generated), true, new, None, active);
    assert!(reload(&generated));
    assert!(!reload(&with_option));
    // an option reload does apply is not one
    assert!(reload(
        &generated.replace("(defcfg", "(defcfg\n  log-layer-changes no")
    ));
    assert!(!reload_is_enough(None, true, &generated, None, active));
    // generated, but the text it holds has no defcfg block of the app's
    assert!(!reload_is_enough(
        Some("(defsrc a)\n(deflayer x a)\n"),
        true,
        &generated,
        None,
        active
    ));
    // text that merely holds the app's defcfg block is not the app's own
    assert!(!reload_is_enough(
        Some(&generated),
        false,
        &generated,
        None,
        active
    ));
}

/// The settings of the preset's page (#31): the keyboards to leave alone are a device option, which a running kanata
/// reads only at start, so a change restarts it; `process-unmapped-keys` is read by a reload.
#[test]
fn excluding_a_keyboard_restarts_and_the_unmapped_keys_setting_reloads() {
    let generated = kbd::generate(&edited()).unwrap();
    let active = Path::new("/state/active.kbd");
    let reload = |new: &Preset| {
        reload_is_enough(
            Some(&generated),
            true,
            &kbd::generate(new).unwrap(),
            None,
            active,
        )
    };
    assert!(reload(&edited()));

    let mut unmapped = edited();
    unmapped.process_unmapped_keys = true;
    assert!(reload(&unmapped));

    let mut excluded = edited();
    excluded.excluded_devices = ["Keychron K2".to_owned()].into();
    assert!(!reload(&excluded));
    // another keyboard, or one name split in two, is a change as well
    let before = kbd::generate(&excluded).unwrap();
    let again = |names: &[&str]| {
        let mut p = edited();
        p.excluded_devices = names.iter().map(|n| (*n).to_owned()).collect();
        reload_is_enough(
            Some(&before),
            true,
            &kbd::generate(&p).unwrap(),
            None,
            active,
        )
    };
    assert!(again(&["Keychron K2"]));
    assert!(!again(&["Keychron K3"]));
    assert!(!again(&["Keychron", "K2"]));
    assert!(!again(&["Keychron K2", "Other"]));
    assert!(!again(&[]));
}

/// The options of #48: the ones kanata reads only at start (`linux-continue-if-no-devs-found`,
/// `linux-device-detect-mode`, `allow-hardware-repeat`, and a raw `linux-use-trackpoint-property`) restart it; the ones
/// a reload applies (`block-unmapped-keys`, `rapid-event-delay`, `linux-x11-repeat-delay-rate`, another raw option) do not
/// (ADR 0003).
#[test]
fn the_startup_only_defcfg_options_restart_and_the_others_reload() {
    use crate::defcfg_options::{DefcfgOptions, DetectMode, RawOption, RepeatRate};
    let generated = kbd::generate(&edited()).unwrap();
    let active = Path::new("/state/active.kbd");
    let reload = |options: DefcfgOptions| {
        let mut p = edited();
        p.defcfg = options;
        reload_is_enough(
            Some(&generated),
            true,
            &kbd::generate(&p).unwrap(),
            None,
            active,
        )
    };
    let raw = |name: &str, value: &str| {
        vec![RawOption {
            name: name.to_owned(),
            value: value.to_owned(),
        }]
    };
    assert!(reload(DefcfgOptions::default()));
    assert!(!reload(DefcfgOptions {
        continue_if_no_devs_found: true,
        ..DefcfgOptions::default()
    }));
    assert!(!reload(DefcfgOptions {
        device_detect_mode: Some(DetectMode::Any),
        ..DefcfgOptions::default()
    }));
    assert!(!reload(DefcfgOptions {
        drop_hardware_repeat: true,
        ..DefcfgOptions::default()
    }));
    assert!(!reload(DefcfgOptions {
        raw: raw("linux-use-trackpoint-property", "yes"),
        ..DefcfgOptions::default()
    }));
    assert!(reload(DefcfgOptions {
        block_unmapped_keys: true,
        ..DefcfgOptions::default()
    }));
    assert!(reload(DefcfgOptions {
        rapid_event_delay: 20,
        ..DefcfgOptions::default()
    }));
    assert!(reload(DefcfgOptions {
        x11_repeat: Some(RepeatRate {
            delay: 400,
            rate: 50
        }),
        ..DefcfgOptions::default()
    }));
    assert!(reload(DefcfgOptions {
        raw: raw("log-layer-changes", "no"),
        ..DefcfgOptions::default()
    }));
}

#[test]
fn a_changed_exclusion_restarts_the_unit_and_a_changed_setting_reloads_it() {
    let w = running("reload_result_ok", false);
    let mut unmapped = edited();
    unmapped.process_unmapped_keys = true;
    w.apply(&unmapped, WAIT).unwrap();
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Reload);
    assert_eq!(reloads(&w), 1);
    revert::keep(&w.state_dir(), &w.systemd).unwrap();
    w.systemd.clear_calls();

    let mut excluded = unmapped.clone();
    excluded.excluded_devices = ["Keychron K2".to_owned()].into();
    w.apply(&excluded, WAIT).unwrap();
    let record = revert::read(&w.state_dir()).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    assert!(w.systemd.calls().iter().any(|c| c.contains("restart")));
    assert_eq!(reloads(&w), 1);
    assert!(
        w.active()
            .contains("linux-dev-names-exclude (\"Keychron K2\")")
    );
}

#[test]
fn a_unit_that_does_not_start_is_reverted_at_once() {
    let w = World::new();
    fs::create_dir_all(w.state_dir()).unwrap();
    fs::write(w.state_dir().join(ACTIVE), "old").unwrap();
    w.systemd.set_crashing(true);

    let e = w.apply(&edited(), WAIT).unwrap_err();

    assert!(matches!(e, Error::Reverted(_)), "{e:?}");
    assert_eq!(w.active(), "old");
    assert_eq!(revert::read(&w.state_dir()).unwrap(), None);
    assert_eq!(w.systemd.timer(REVERT_TIMER), None);
}

#[test]
fn the_config_a_kanata_was_started_with_is_read_from_its_command_line() {
    let of = |args: &[&str]| config_of_cmdline(args.join("\0").as_bytes());
    let mine = RunningConfig::File(PathBuf::from("/state/active.kbd"));
    assert_eq!(
        of(&[
            "/usr/bin/kanata",
            "--cfg",
            "/state/active.kbd",
            "--port",
            "127.0.0.1:5"
        ]),
        mine
    );
    assert_eq!(of(&["kanata", "-c", "/state/active.kbd"]), mine);
    assert_eq!(of(&["kanata", "-c/state/active.kbd"]), mine);
    assert_eq!(of(&["kanata", "-c=/state/active.kbd"]), mine);
    assert_eq!(of(&["kanata", "--cfg=/state/active.kbd"]), mine);
    // the first config is the one kanata starts on
    assert_eq!(
        of(&["kanata", "-c", "/a.kbd", "/b.kbd"]),
        RunningConfig::File("/a.kbd".into())
    );
    // no config named: kanata runs its default one, which is not ours
    assert_eq!(of(&["kanata", "--port", "5"]), RunningConfig::Default);
    assert_eq!(of(&["kanata", "--cfg"]), RunningConfig::Default);
    assert_eq!(config_of_cmdline(b""), RunningConfig::Default);
    // the program name is not an argument
    assert_eq!(of(&["--cfg", "/x.kbd"]), RunningConfig::Default);
}

#[test]
fn the_running_config_is_read_from_the_process_table() {
    let dir = TempDir::new();
    let proc = dir.path().join("proc");
    fs::create_dir_all(proc.join("42")).unwrap();
    fs::write(
        proc.join("42/cmdline"),
        b"kanata\0--cfg\0/home/u/mine.kbd\0",
    )
    .unwrap();
    assert_eq!(
        running_config(&proc, 42),
        RunningConfig::File(PathBuf::from("/home/u/mine.kbd"))
    );
    fs::create_dir_all(proc.join("44")).unwrap();
    fs::write(proc.join("44/cmdline"), b"kanata\0--port\0\x35\0").unwrap();
    assert_eq!(running_config(&proc, 44), RunningConfig::Default);
    // a process that cannot be read says nothing
    assert_eq!(running_config(&proc, 43), RunningConfig::Unknown);
}
