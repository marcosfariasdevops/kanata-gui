//! The shortcuts seam against a private bus whose fake `GlobalShortcuts` portal answers as a desktop would
//! ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). The bus needs `dbus-daemon`, which the CI image has.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kanata_gui_core::text::Message;
use zbus::message::Header;
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant, SerializeDict, Type, Variant, block_on, connection,
    fdo, interface,
};

use super::{
    PortalShortcuts, ShortcutAction, ShortcutEvent, Shortcuts, ShortcutsSeam, ShortcutsState,
};
use crate::fake::PrivateBus;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const APP: &str = "dev.marcosfarias.KanataGui.Kde";
const DELAY: Duration = Duration::from_millis(50);
const SLOW: Duration = Duration::from_secs(10);

/// What the fake portal does with a request.
#[derive(Clone, Copy, Debug)]
enum Answer {
    /// Answers with this response code.
    Respond(u32),
    /// Never answers.
    Silence,
}

#[derive(SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
struct Props {
    trigger_description: Option<String>,
}

#[derive(SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
struct Reply {
    session_handle: Option<String>,
    shortcuts: Option<Vec<(String, Props)>>,
}

/// What the fake portal saw and holds.
#[derive(Default)]
struct Record {
    /// The names of the methods called, in order.
    calls: Vec<String>,
    /// The id and description of each shortcut of the last `BindShortcuts`, and whether it asked for a trigger.
    bound: Vec<(String, String, bool)>,
    /// The session's path.
    session: String,
    /// What the user assigned, by shortcut id.
    triggers: HashMap<String, String>,
}

struct FakePortal {
    answer: Arc<Mutex<Answer>>,
    record: Arc<Mutex<Record>>,
}

fn token(options: &HashMap<String, OwnedVariant>, key: &str) -> fdo::Result<String> {
    match options.get(key).map(|v| &**v) {
        Some(Variant::Str(s)) => Ok(s.to_string()),
        _ => Err(fdo::Error::InvalidArgs(format!("no {key}"))),
    }
}

fn sender(header: &Header<'_>) -> fdo::Result<String> {
    Ok(header
        .sender()
        .ok_or_else(|| fdo::Error::Failed("no sender".to_owned()))?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_"))
}

impl FakePortal {
    fn note(&self, call: &str) {
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .calls
            .push(call.to_owned());
    }

    fn listed(&self) -> Vec<(String, Props)> {
        let record = self.record.lock().unwrap_or_else(PoisonError::into_inner);
        record
            .bound
            .iter()
            .map(|(id, _, _)| {
                (
                    id.clone(),
                    Props {
                        trigger_description: record.triggers.get(id).cloned(),
                    },
                )
            })
            .collect()
    }

    /// Answers on the request's object after a moment, as the portal does, and returns the request's path.
    fn respond(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        options: &HashMap<String, OwnedVariant>,
        reply: Reply,
    ) -> fdo::Result<OwnedObjectPath> {
        let path = format!(
            "{PATH}/request/{}/{}",
            sender(header)?,
            token(options, "handle_token")?
        );
        let answer = *self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Answer::Respond(code) = answer {
            let (connection, emit_at) = (connection.clone(), path.clone());
            std::thread::spawn(move || {
                std::thread::sleep(DELAY);
                // why: a failed emit is the test's own failure, which its wait then reports
                block_on(connection.emit_signal(
                    None::<&str>,
                    emit_at.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(code, reply),
                ))
                .ok();
            });
        }
        OwnedObjectPath::try_from(path).map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the arguments of an interface's methods are owned by the bus's signature"
)]
#[interface(name = "org.freedesktop.portal.GlobalShortcuts")]
impl FakePortal {
    fn create_session(
        &self,
        options: HashMap<String, OwnedVariant>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        self.note("CreateSession");
        let session = format!(
            "{PATH}/session/{}/{}",
            sender(&header)?,
            token(&options, "session_handle_token")?
        );
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session
            .clone_from(&session);
        self.respond(
            connection,
            &header,
            &options,
            Reply {
                session_handle: Some(session),
                shortcuts: None,
            },
        )
    }

    fn bind_shortcuts(
        &self,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, HashMap<String, OwnedVariant>)>,
        parent_window: String,
        options: HashMap<String, OwnedVariant>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(parent_window, "");
        self.note("BindShortcuts");
        let session = self
            .record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session
            .clone();
        assert_eq!(session_handle.as_str(), session);
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .bound = shortcuts
            .iter()
            .map(|(id, properties)| {
                let description = match properties.get("description").map(|v| &**v) {
                    Some(Variant::Str(s)) => s.to_string(),
                    _ => String::new(),
                };
                (
                    id.clone(),
                    description,
                    properties.contains_key("preferred_trigger"),
                )
            })
            .collect();
        let listed = self.listed();
        self.respond(
            connection,
            &header,
            &options,
            Reply {
                session_handle: None,
                shortcuts: Some(listed),
            },
        )
    }

    fn list_shortcuts(
        &self,
        session_handle: OwnedObjectPath,
        options: HashMap<String, OwnedVariant>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        self.note("ListShortcuts");
        let session = self
            .record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session
            .clone();
        assert_eq!(session_handle.as_str(), session);
        let listed = self.listed();
        self.respond(
            connection,
            &header,
            &options,
            Reply {
                session_handle: None,
                shortcuts: Some(listed),
            },
        )
    }
}

/// A desktop with the `GlobalShortcuts` portal on the private bus.
struct Desktop {
    answer: Arc<Mutex<Answer>>,
    record: Arc<Mutex<Record>>,
    portal: Connection,
}

impl Desktop {
    fn start(bus: &PrivateBus, answer: Answer) -> Self {
        let answer = Arc::new(Mutex::new(answer));
        let record = Arc::new(Mutex::new(Record::default()));
        let fake = FakePortal {
            answer: answer.clone(),
            record: record.clone(),
        };
        let portal = block_on(async {
            let connection = connection::Builder::address(bus.address.as_str())
                .serve_at(PATH, fake)
                .build()
                .await
                .expect("a connection to the private bus");
            connection
                .request_name(PORTAL)
                .await
                .expect("the portal's name is free");
            connection
        });
        Self {
            answer,
            record,
            portal,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .calls
            .clone()
    }

    fn session(&self) -> OwnedObjectPath {
        let session = self
            .record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session
            .clone();
        OwnedObjectPath::try_from(session).expect("a session path")
    }

    /// The portal's name changes hands: it goes away and is back, with no session.
    fn restart(&self) {
        block_on(async {
            self.portal
                .release_name(PORTAL)
                .await
                .expect("the name is released");
            self.portal
                .request_name(PORTAL)
                .await
                .expect("the name is taken again");
        });
    }

    /// The user assigned `trigger` to the shortcut `id`.
    fn assign(&self, id: &str, trigger: &str) {
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .triggers
            .insert(id.to_owned(), trigger.to_owned());
    }
}

/// Emits `signal` of the `GlobalShortcuts` interface from `from`.
fn emit<B>(from: &Connection, signal: &str, body: &B)
where
    B: zbus::export::serde::Serialize + zbus::DynamicType,
{
    block_on(from.emit_signal(None::<&str>, PATH, INTERFACE, signal, body))
        .expect("the signal is sent");
}

/// `from` emits the press of the shortcut `id` for `session`.
fn press(from: &Connection, session: &OwnedObjectPath, id: &str) {
    emit(
        from,
        "Activated",
        &(
            session.clone(),
            id,
            1_u64,
            HashMap::<String, OwnedVariant>::new(),
        ),
    );
}

fn connect(bus: &PrivateBus) -> Connection {
    block_on(async {
        connection::Builder::address(bus.address.as_str())
            .build()
            .await
            .expect("a connection to the private bus")
    })
}

/// The tray's flag, set while this app owns the background name.
fn owner(owned: bool) -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(owned))
}

fn seam(
    bus: &PrivateBus,
    owner: &Arc<AtomicBool>,
    timeout: Duration,
) -> (PortalShortcuts, Receiver<ShortcutEvent>) {
    let (sender, events) = channel();
    (
        PortalShortcuts::new(&bus.bus(), APP, owner.clone(), timeout, sender),
        events,
    )
}

/// The next event the seam reports.
fn next(events: &Receiver<ShortcutEvent>) -> ShortcutEvent {
    events
        .recv_timeout(Duration::from_secs(10))
        .expect("the seam reports an event")
}

fn bound(toggle: &str, next: &str, previous: &str) -> ShortcutsState {
    ShortcutsState::Bound(vec![
        (ShortcutAction::Toggle, toggle.to_owned()),
        (ShortcutAction::NextPreset, next.to_owned()),
        (ShortcutAction::PreviousPreset, previous.to_owned()),
    ])
}

#[test]
fn the_three_actions_are_bound_unassigned_with_their_words_and_the_assignment_is_the_state() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Respond(0));
    desktop.assign("toggle", "Ctrl+Alt+K");
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, SLOW);
    assert_eq!(seam.state(), ShortcutsState::Pending);

    seam.bind(&ShortcutAction::ALL);
    // the call returned at once, and the desktop may take its time
    assert_eq!(seam.state(), ShortcutsState::Pending);
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(bound("Ctrl+Alt+K", "", ""))
    );
    assert_eq!(seam.state(), bound("Ctrl+Alt+K", "", ""));
    assert_eq!(
        desktop.calls(),
        ["CreateSession", "BindShortcuts", "ListShortcuts"]
    );
    let sent = desktop
        .record
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .bound
        .clone();
    assert_eq!(
        sent,
        [
            (
                "toggle".to_owned(),
                "Turn kanata on or off".to_owned(),
                false
            ),
            (
                "next-preset".to_owned(),
                "Apply the next preset".to_owned(),
                false
            ),
            (
                "previous-preset".to_owned(),
                "Apply the previous preset".to_owned(),
                false
            ),
        ]
    );

    // a second call while the seam runs does nothing
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(desktop.calls().len(), 3);
}

#[test]
fn a_press_is_reported_and_a_foreign_or_unknown_one_is_not() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Respond(0));
    let owner = owner(true);
    let intruder = connect(&bus);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert!(matches!(next(&events), ShortcutEvent::Changed(_)));
    let session = desktop.session();

    // a process of the user's emits the signal for the same session: only the portal's owner is heard
    press(&intruder, &session, "toggle");
    // the portal's own press for a session that is not ours, and for an id of another version
    let other = OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/x/y").unwrap();
    press(&desktop.portal, &other, "toggle");
    press(&desktop.portal, &session, "from-the-future");
    press(&desktop.portal, &session, "next-preset");
    assert_eq!(
        next(&events),
        ShortcutEvent::Activated(ShortcutAction::NextPreset)
    );
    press(&desktop.portal, &session, "previous-preset");
    assert_eq!(
        next(&events),
        ShortcutEvent::Activated(ShortcutAction::PreviousPreset)
    );
    press(&desktop.portal, &session, "toggle");
    assert_eq!(
        next(&events),
        ShortcutEvent::Activated(ShortcutAction::Toggle)
    );
}

#[test]
fn an_assignment_the_user_changes_is_reported() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Respond(0));
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(next(&events), ShortcutEvent::Changed(bound("", "", "")));
    let session = desktop.session();

    emit(
        &desktop.portal,
        "ShortcutsChanged",
        &(
            session,
            vec![(
                "next-preset".to_owned(),
                Props {
                    trigger_description: Some("Meta+N".to_owned()),
                },
            )],
        ),
    );
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(bound("", "Meta+N", ""))
    );
    assert_eq!(seam.state(), bound("", "Meta+N", ""));
}

#[test]
fn nothing_is_registered_until_this_app_owns_the_background_name() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Respond(0));
    // another instance owns the name: the tray's flag is not set
    let owner = owner(false);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert!(events.recv_timeout(Duration::from_millis(700)).is_err());
    assert_eq!(desktop.calls(), Vec::<String>::new());
    assert_eq!(seam.state(), ShortcutsState::Pending);

    // the other owner quit and the name was handed over
    owner.store(true, Ordering::Relaxed);
    assert_eq!(next(&events), ShortcutEvent::Changed(bound("", "", "")));
    assert_eq!(desktop.calls().len(), 3);
}

#[test]
fn a_portal_that_never_answers_times_out_and_the_seam_can_be_asked_again() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Silence);
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, Duration::from_millis(500));
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(seam.state(), ShortcutsState::Pending);
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(ShortcutsState::Failed(Message::ShortcutsTimedOut))
    );
    assert_eq!(desktop.calls(), ["CreateSession"]);

    *desktop
        .answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Answer::Respond(0);
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(next(&events), ShortcutEvent::Changed(bound("", "", "")));
}

#[test]
fn a_no_from_the_user_or_the_desktop_is_a_refusal() {
    let bus = PrivateBus::start();
    let _desktop = Desktop::start(&bus, Answer::Respond(1));
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(ShortcutsState::Failed(Message::ShortcutsRefused))
    );
}

#[test]
fn a_bus_without_the_portal_has_no_global_shortcuts() {
    let bus = PrivateBus::start();
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(ShortcutsState::Unavailable(Message::ShortcutsNoPortal))
    );
}

#[test]
fn dropping_the_seam_does_not_wait_for_a_dialog() {
    let bus = PrivateBus::start();
    let _desktop = Desktop::start(&bus, Answer::Silence);
    let owner = owner(true);
    let (seam, _events) = seam(&bus, &owner, Duration::from_secs(60));
    seam.bind(&ShortcutAction::ALL);
    std::thread::sleep(Duration::from_millis(500));
    let started = Instant::now();
    drop(seam);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_system_seam_hands_out_its_events_on_the_channel_it_made() {
    let bus = PrivateBus::start();
    let _desktop = Desktop::start(&bus, Answer::Respond(0));
    let owner = owner(true);
    let made = ShortcutsSeam::system(&bus.bus(), APP, owner);
    made.shortcuts.bind(&ShortcutAction::ALL);
    assert_eq!(
        next(&made.events),
        ShortcutEvent::Changed(bound("", "", ""))
    );
}

#[test]
fn a_portal_that_restarts_is_registered_again() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, Answer::Respond(0));
    let owner = owner(true);
    let (seam, events) = seam(&bus, &owner, SLOW);
    seam.bind(&ShortcutAction::ALL);
    assert_eq!(next(&events), ShortcutEvent::Changed(bound("", "", "")));
    assert_eq!(desktop.calls().len(), 3);

    // the portal goes away, and comes back with its sessions gone
    desktop.restart();
    assert_eq!(
        next(&events),
        ShortcutEvent::Changed(ShortcutsState::Pending)
    );
    assert_eq!(next(&events), ShortcutEvent::Changed(bound("", "", "")));
}
