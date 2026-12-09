//! The autostart seams: the file against a directory, the portal against a private bus whose fake Background portal answers
//! as a desktop would ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). The bus needs `dbus-daemon`, which
//! the CI image has.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kanata_gui_core::autostart::{self, Launch};
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::Message;
use zbus::message::Header;
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant, Variant, block_on, connection, fdo, interface,
};

use super::{Autostart, AutostartSeam, AutostartState, FileAutostart, PortalAutostart};
use crate::fake::{PrivateBus, TempDir};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const APP: &str = "dev.marcosfarias.KanataGui.Kde";

fn launch() -> Launch {
    Launch {
        program: "kanata-gui-kde".to_owned(),
    }
}

#[test]
fn the_file_seam_writes_and_removes_the_file_and_reads_it_back() {
    let dir = TempDir::new();
    let autostart_dir = dir.0.join("autostart");
    let seam = AutostartSeam::system(
        &Sandbox::None,
        &BusAddress::Address("unix:path=/nonexistent".to_owned()),
        &autostart_dir,
        APP,
        false,
    );
    let file = autostart::file_path(&autostart_dir, APP);
    assert_eq!(seam.autostart.state(), AutostartState::Disabled);

    seam.autostart.set(true, &launch());
    assert_eq!(seam.autostart.state(), AutostartState::Enabled);
    assert!(autostart::read(&file));

    // the user switched the entry off by hand
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{text}Hidden=true\n")).unwrap();
    assert_eq!(seam.autostart.state(), AutostartState::Disabled);

    seam.autostart.set(true, &launch());
    assert_eq!(seam.autostart.state(), AutostartState::Enabled);
    seam.autostart.set(false, &launch());
    assert_eq!(seam.autostart.state(), AutostartState::Disabled);
    assert!(!file.exists());
}

#[test]
fn a_file_that_cannot_be_written_is_a_failure_with_its_reason() {
    let dir = TempDir::new();
    // a file where the directory should be
    let blocker = dir.0.join("autostart");
    std::fs::write(&blocker, "").unwrap();
    let seam = FileAutostart::new(autostart::file_path(&blocker, APP));
    seam.set(true, &launch());
    assert!(
        matches!(
            seam.state(),
            AutostartState::Failed {
                was: false,
                why: Message::AutostartFailed { .. }
            }
        ),
        "{:?}",
        seam.state()
    );
    // the failure is told once: after it the state is what the disk holds
    assert_eq!(seam.state(), AutostartState::Disabled);
}

/// What the fake portal does with a request.
#[derive(Clone, Copy, Debug)]
enum Answer {
    /// Answers with this code and `autostart` value after `DELAY`.
    Respond { code: u32, autostart: bool },
    /// Never answers.
    Silence,
}

const DELAY: Duration = Duration::from_millis(300);

/// The Background portal of a desktop: records the requests and answers each on its `Request` object, as the portal does.
struct FakeBackground {
    answer: Arc<Mutex<Answer>>,
    /// What each request asked: `autostart`, and whether it carried a `commandline` and a `reason`.
    requests: Arc<Mutex<Vec<(bool, bool, bool)>>>,
    /// A process of the user's that emits its own `Response` on the same path before the portal does.
    intruder: Option<Connection>,
}

fn results(autostart: bool) -> HashMap<String, OwnedVariant> {
    HashMap::from([("autostart".to_owned(), OwnedVariant::from(autostart))])
}

#[interface(name = "org.freedesktop.portal.Background")]
impl FakeBackground {
    async fn request_background(
        &self,
        parent_window: String,
        options: HashMap<String, OwnedVariant>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(parent_window, "");
        let wanted = options
            .get("autostart")
            .is_some_and(|v| matches!(&**v, Variant::Bool(true)));
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((
                wanted,
                options.contains_key("commandline"),
                options.contains_key("reason"),
            ));
        let token = options
            .get("handle_token")
            .and_then(|v| match &**v {
                Variant::Str(s) => Some(s.to_string()),
                _ => None,
            })
            .ok_or_else(|| fdo::Error::InvalidArgs("no handle_token".to_owned()))?;
        let sender = header
            .sender()
            .ok_or_else(|| fdo::Error::Failed("no sender".to_owned()))?
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        if let Some(intruder) = &self.intruder {
            // why: a foreign process answers first, with the opposite of what the portal will say
            intruder
                .emit_signal(
                    None::<&str>,
                    path.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(0_u32, results(true)),
                )
                .await
                .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        }
        let answer = *self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Answer::Respond { code, autostart } = answer {
            let (connection, emit_at) = (connection.clone(), path.clone());
            std::thread::spawn(move || {
                std::thread::sleep(DELAY);
                // why: a failed emit is the test's own failure, which its wait then reports
                block_on(connection.emit_signal(
                    None::<&str>,
                    emit_at.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(code, results(autostart)),
                ))
                .ok();
            });
        }
        OwnedObjectPath::try_from(path).map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

/// A desktop with the Background portal on the private bus.
struct Desktop {
    answer: Arc<Mutex<Answer>>,
    requests: Arc<Mutex<Vec<(bool, bool, bool)>>>,
    _connections: Vec<Connection>,
}

impl Desktop {
    fn start(bus: &PrivateBus, answer: Answer, with_intruder: bool) -> Self {
        let answer = Arc::new(Mutex::new(answer));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let intruder = with_intruder.then(|| connect(bus));
        let fake = FakeBackground {
            answer: answer.clone(),
            requests: requests.clone(),
            intruder: intruder.clone(),
        };
        let portal = block_on(async {
            let connection = connection::Builder::address(bus.address.as_str())
                .serve_at("/org/freedesktop/portal/desktop", fake)
                .build()
                .await
                .expect("a connection to the private bus");
            connection
                .request_name(PORTAL)
                .await
                .expect("the portal's name is free");
            connection
        });
        let mut connections = vec![portal];
        connections.extend(intruder);
        Self {
            answer,
            requests,
            _connections: connections,
        }
    }

    fn requests(&self) -> Vec<(bool, bool, bool)> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn connect(bus: &PrivateBus) -> Connection {
    block_on(async {
        connection::Builder::address(bus.address.as_str())
            .build()
            .await
            .expect("a connection to the private bus")
    })
}

fn portal(bus: &PrivateBus, timeout: Duration) -> (PortalAutostart, Receiver<AutostartState>) {
    let (sender, events) = channel();
    (
        PortalAutostart::new(&bus.bus(), timeout, false, sender),
        events,
    )
}

/// The next state the seam reports.
fn answered(events: &Receiver<AutostartState>) -> AutostartState {
    events
        .recv_timeout(Duration::from_secs(10))
        .expect("the seam reports the portal's answer")
}

const SLOW: Duration = Duration::from_secs(10);

#[test]
fn the_portal_is_asked_with_the_command_and_its_answer_is_the_state() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(
        &bus,
        Answer::Respond {
            code: 0,
            autostart: true,
        },
        false,
    );
    let (seam, events) = portal(&bus, SLOW);
    assert_eq!(seam.state(), AutostartState::Disabled);

    seam.set(true, &launch());
    // the call returned at once, and the dialog may take its time
    assert_eq!(seam.state(), AutostartState::Pending);
    assert_eq!(answered(&events), AutostartState::Enabled);
    assert_eq!(seam.state(), AutostartState::Enabled);
    // asked for autostart, with a commandline and the reason the dialog shows
    assert_eq!(desktop.requests(), [(true, true, true)]);

    *desktop
        .answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Answer::Respond {
        code: 0,
        autostart: false,
    };
    seam.set(false, &launch());
    assert_eq!(answered(&events), AutostartState::Disabled);
    assert_eq!(desktop.requests().len(), 2);
    assert!(!desktop.requests()[1].0);
}

#[test]
fn a_second_request_while_one_waits_is_not_sent() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(
        &bus,
        Answer::Respond {
            code: 0,
            autostart: true,
        },
        false,
    );
    let (seam, events) = portal(&bus, SLOW);
    seam.set(true, &launch());
    seam.set(false, &launch());
    assert_eq!(answered(&events), AutostartState::Enabled);
    assert_eq!(desktop.requests().len(), 1);
}

#[test]
fn a_no_from_the_user_or_the_desktop_is_a_refusal() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(
        &bus,
        Answer::Respond {
            code: 1,
            autostart: false,
        },
        false,
    );
    let (seam, events) = portal(&bus, SLOW);
    seam.set(true, &launch());
    assert_eq!(
        answered(&events),
        AutostartState::Failed {
            was: false,
            why: Message::AutostartRefused
        }
    );

    // the portal said yes and set nothing: also a refusal
    *desktop
        .answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Answer::Respond {
        code: 0,
        autostart: false,
    };
    seam.set(true, &launch());
    assert_eq!(
        answered(&events),
        AutostartState::Failed {
            was: false,
            why: Message::AutostartRefused
        }
    );
}

#[test]
fn a_failure_keeps_what_the_seam_remembered_and_a_disable_that_stays_on_is_a_refusal() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(
        &bus,
        Answer::Respond {
            code: 1,
            autostart: false,
        },
        false,
    );
    let (sender, events) = channel();
    let seam = PortalAutostart::new(&bus.bus(), SLOW, true, sender);
    assert_eq!(seam.state(), AutostartState::Enabled);
    // a no to a disable leaves the app starting at login
    seam.set(false, &launch());
    assert_eq!(
        answered(&events),
        AutostartState::Failed {
            was: true,
            why: Message::AutostartRefused
        }
    );
    // an answer that says it is on, to a request to turn it off, is a refusal too
    *desktop
        .answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Answer::Respond {
        code: 0,
        autostart: true,
    };
    seam.set(false, &launch());
    assert_eq!(
        answered(&events),
        AutostartState::Failed {
            was: true,
            why: Message::AutostartRefused
        }
    );
}

#[test]
fn a_portal_that_never_answers_times_out() {
    let bus = PrivateBus::start();
    let _desktop = Desktop::start(&bus, Answer::Silence, false);
    let (seam, events) = portal(&bus, Duration::from_millis(400));
    seam.set(true, &launch());
    assert_eq!(seam.state(), AutostartState::Pending);
    assert_eq!(
        answered(&events),
        AutostartState::Failed {
            was: false,
            why: Message::AutostartTimedOut
        }
    );
    // and the seam can be asked again
    assert_ne!(seam.state(), AutostartState::Pending);
}

#[test]
fn a_bus_without_the_portal_has_no_autostart() {
    let bus = PrivateBus::start();
    let (seam, events) = portal(&bus, SLOW);
    seam.set(true, &launch());
    assert_eq!(
        answered(&events),
        AutostartState::Unavailable(Message::AutostartNoPortal)
    );
}

#[test]
fn a_response_from_a_foreign_sender_is_ignored() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(
        &bus,
        Answer::Respond {
            code: 0,
            autostart: false,
        },
        true,
    );
    let (seam, events) = portal(&bus, SLOW);
    seam.set(false, &launch());
    // the intruder said it was enabled; only the portal's word counts
    assert_eq!(answered(&events), AutostartState::Disabled);
    assert_eq!(desktop.requests().len(), 1);
}
