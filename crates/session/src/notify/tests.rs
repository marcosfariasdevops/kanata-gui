//! The notifier against a private bus: a fake `org.freedesktop.Notifications` records the calls and sends the signals, and
//! the tests read what the notifier shows and forwards ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)).
//! Needs `dbus-daemon`, which the CI image has.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use zbus::{Connection, OwnedVariant, block_on, connection, interface};

use super::{DbusNotifier, Notification, NotificationId, Notifier, NotifyEvent};
use crate::fake::PrivateBus;
use crate::tray::{BACKGROUND, DbusTray};

const APP_ID: &str = "dev.marcosfarias.KanataGui.Kde";
const SLOW: Duration = Duration::from_secs(10);
const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// What `Notify` was called with.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    icon: String,
    desktop_entry: Option<String>,
    urgency: Option<u8>,
    replaces: u32,
    summary: String,
    body: String,
    actions: Vec<String>,
}

/// The fake server: records the calls and gives out ids, the replaced one again.
struct Server {
    calls: Arc<Mutex<Vec<Call>>>,
    closed: Arc<Mutex<Vec<u32>>>,
    asked: Arc<AtomicU32>,
    next: AtomicU32,
    capabilities: Vec<String>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[expect(
        clippy::too_many_arguments,
        reason = "the signature the specification gives `Notify`"
    )]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        drop((app_name, expire_timeout));
        let mut hints = hints;
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Call {
                icon: app_icon,
                desktop_entry: hints
                    .remove("desktop-entry")
                    .and_then(|hint| String::try_from(hint).ok()),
                urgency: hints
                    .remove("urgency")
                    .and_then(|hint| u8::try_from(hint).ok()),
                replaces: replaces_id,
                summary,
                body,
                actions,
            });
        if replaces_id == 0 {
            self.next.fetch_add(1, Ordering::SeqCst)
        } else {
            replaces_id
        }
    }

    fn get_capabilities(&self) -> Vec<String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.capabilities.clone()
    }

    fn close_notification(&self, id: u32) {
        self.closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(id);
    }
}

/// A desktop with a notification server on the private bus.
struct Desktop {
    calls: Arc<Mutex<Vec<Call>>>,
    closed: Arc<Mutex<Vec<u32>>>,
    asked: Arc<AtomicU32>,
    connection: Connection,
}

impl Desktop {
    fn start(bus: &PrivateBus, capabilities: &[&str]) -> Self {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(AtomicU32::new(0));
        let server = Server {
            calls: calls.clone(),
            closed: closed.clone(),
            asked: asked.clone(),
            next: AtomicU32::new(7),
            capabilities: capabilities.iter().map(|c| (*c).to_owned()).collect(),
        };
        let connection = block_on(async {
            let connection = connection::Builder::address(bus.address.as_str())
                .serve_at(PATH, server)
                .build()
                .await
                .expect("a connection to the private bus");
            connection
                .request_name(SERVER)
                .await
                .expect("the server's name is free");
            connection
        });
        Self {
            calls,
            closed,
            asked,
            connection,
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The server sends a signal.
    fn signal<B>(&self, name: &str, body: &B)
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
    {
        emit(&self.connection, name, body);
    }
}

fn emit<B>(connection: &Connection, name: &str, body: &B)
where
    B: zbus::export::serde::Serialize + zbus::DynamicType,
{
    block_on(connection.emit_signal(None::<&str>, PATH, SERVER, name, body))
        .expect("the signal is sent");
}

fn notification(replaces: Option<NotificationId>) -> Notification {
    Notification {
        title: "kanata failed".to_owned(),
        body: "kanata exited with an error".to_owned(),
        action: Some("Show".to_owned()),
        replaces,
    }
}

/// A notifier on its own connection, whose app owns the background name once the tray's helper got it.
fn notifier(bus: &PrivateBus) -> (DbusTray, DbusNotifier, Receiver<NotifyEvent>) {
    let (tray_events, _clicks) = channel();
    let tray = DbusTray::start(&bus.bus(), tray_events).expect("the bus answers");
    let (sender, events) = channel();
    let notifier = DbusNotifier::start(&tray, sender, APP_ID);
    (tray, notifier, events)
}

/// Notifies until the notifier owns the name and the server answers.
fn notify_when_ready(notifier: &DbusNotifier, replaces: Option<NotificationId>) -> NotificationId {
    let end = Instant::now() + SLOW;
    loop {
        if let Some(id) = notifier.notify(&notification(replaces)) {
            return id;
        }
        assert!(Instant::now() < end, "no notification within {SLOW:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn next(events: &Receiver<NotifyEvent>) -> Option<NotifyEvent> {
    events.recv_timeout(Duration::from_millis(500)).ok()
}

fn first(events: &Receiver<NotifyEvent>) -> NotifyEvent {
    let end = Instant::now() + SLOW;
    loop {
        if let Some(event) = next(events) {
            return event;
        }
        assert!(Instant::now() < end, "no event within {SLOW:?}");
    }
}

#[test]
fn a_notification_is_shown_and_the_next_of_the_burst_replaces_it() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["actions", "body"]);
    let (_tray, notifier, _events) = notifier(&bus);

    let id = notify_when_ready(&notifier, None);
    assert_eq!(id, NotificationId(7));
    let calls = desktop.calls();
    assert_eq!(
        calls.last(),
        Some(&Call {
            icon: APP_ID.to_owned(),
            desktop_entry: Some(APP_ID.to_owned()),
            urgency: Some(2),
            replaces: 0,
            summary: "kanata failed".to_owned(),
            body: "kanata exited with an error".to_owned(),
            actions: ["default", "Show", "open", "Show"]
                .map(str::to_owned)
                .to_vec(),
        })
    );

    let again = notifier.notify(&notification(Some(id)));
    assert_eq!(again, Some(id));
    // the capabilities are asked once
    assert_eq!(desktop.asked.load(Ordering::SeqCst), 1);
    assert_eq!(desktop.calls().last().map(|call| call.replaces), Some(7));

    notifier.close(id);
    assert_eq!(
        *desktop
            .closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        vec![7]
    );
}

#[test]
fn a_server_without_actions_gets_no_button() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["body"]);
    let (_tray, notifier, _events) = notifier(&bus);
    notify_when_ready(&notifier, None);
    assert_eq!(
        desktop.calls().last().map(|call| call.actions.clone()),
        Some(Vec::new())
    );
}

#[test]
fn the_button_and_the_end_of_our_notification_come_back_as_events() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["actions"]);
    let (_tray, notifier, events) = notifier(&bus);
    let id = notify_when_ready(&notifier, None);

    // a notification of another app is not ours
    desktop.signal("ActionInvoked", &(99_u32, "open"));
    desktop.signal("NotificationClosed", &(99_u32, 2_u32));
    // nor is another action of ours
    desktop.signal("ActionInvoked", &(id.0, "other"));
    // the token comes before the action that uses it
    desktop.signal("ActivationToken", &(id.0, "tok"));
    desktop.signal("ActionInvoked", &(id.0, "open"));
    assert_eq!(
        first(&events),
        NotifyEvent::Action {
            id,
            token: Some("tok".to_owned())
        }
    );
    // a click on the body is the default action, with no token this time
    desktop.signal("ActionInvoked", &(id.0, "default"));
    assert_eq!(first(&events), NotifyEvent::Action { id, token: None });
    // an expiry and our own close are not the user's dismissal
    desktop.signal("NotificationClosed", &(id.0, 1_u32));
    assert_eq!(next(&events), None);
}

#[test]
fn only_the_users_dismissal_is_an_event() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["actions"]);
    let (_tray, notifier, events) = notifier(&bus);
    let id = notify_when_ready(&notifier, None);
    desktop.signal("NotificationClosed", &(id.0, 3_u32));
    assert_eq!(next(&events), None);
    let id = notify_when_ready(&notifier, None);
    desktop.signal("NotificationClosed", &(id.0, 2_u32));
    assert_eq!(first(&events), NotifyEvent::Dismissed(id));
}

#[test]
fn a_signal_from_a_process_that_is_not_the_server_is_ignored() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["actions"]);
    let (_tray, notifier, events) = notifier(&bus);
    let id = notify_when_ready(&notifier, None);

    let stranger = block_on(async {
        connection::Builder::address(bus.address.as_str())
            .build()
            .await
            .expect("a connection to the private bus")
    });
    emit(&stranger, "ActionInvoked", &(id.0, "open"));
    emit(&stranger, "NotificationClosed", &(id.0, 2_u32));
    assert_eq!(next(&events), None);

    // the server's own still comes through
    desktop.signal("ActionInvoked", &(id.0, "open"));
    assert_eq!(first(&events), NotifyEvent::Action { id, token: None });
}

#[test]
fn an_app_that_does_not_own_the_background_name_shows_nothing() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, &["actions"]);
    // another process has the name first, so the tray's request queues
    let other = block_on(async {
        let connection = connection::Builder::address(bus.address.as_str())
            .build()
            .await
            .expect("a connection to the private bus");
        connection
            .request_name(BACKGROUND)
            .await
            .expect("the name is free");
        connection
    });
    let (_tray, notifier, _events) = notifier(&bus);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(notifier.notify(&notification(None)), None);
    assert_eq!(desktop.calls(), Vec::new());
    drop(other);
}

#[test]
fn a_desktop_with_no_server_shows_nothing() {
    let bus = PrivateBus::start();
    let (_tray, notifier, _events) = notifier(&bus);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(notifier.notify(&notification(None)), None);
}
