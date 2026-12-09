//! The notifier over D-Bus: our own proxy of `org.freedesktop.Notifications` on the tray's connection
//! ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)).
//!
//! `Notify` is called on the session's thread with a bound on the wait, so a desktop with no server costs a failure, not a
//! hang. A helper thread follows the server's `ActionInvoked` and `NotificationClosed`: the proxy's streams drop what is
//! not from the current owner of the server's name, and the helper drops what is not about a notification of ours.

use std::collections::{HashMap, HashSet};
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::thread::JoinHandle;
use std::time::Duration;

use kanata_gui_core::log;
use zbus::export::futures_core::Stream;
use zbus::proxy::CacheProperties;
use zbus::{Connection, OwnedVariant, Str, block_on, proxy};

use super::{Notification, NotificationId, Notifier, NotifyEvent};
use crate::layout::follow;
use crate::tray::{DbusTray, Nudge};

const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// The name the server shows.
const APP_NAME: &str = "Kanata";

/// The key of the one button, which comes back in `ActionInvoked`, and the key a click on the body sends.
const OPEN: &str = "open";
const DEFAULT: &str = "default";

/// The reason `NotificationClosed` gives for the user's dismissal.
const DISMISSED: u32 = 2;

/// The urgency of a failure: critical, which a server may keep on the screen.
const CRITICAL: u8 = 2;

/// How long a call to the server may take.
const CALL: Duration = Duration::from_secs(2);

/// How often the helper looks at whether it is to end when nothing woke it.
const LOOK: Duration = Duration::from_secs(2);

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn activation_token(&self, id: u32, activation_token: String) -> zbus::Result<()>;
}

/// What the helper heard.
enum Heard {
    Action(u32, String),
    Closed(u32, u32),
    Token(u32, String),
    /// A wake-up, or a signal that could not be read.
    Nothing,
}

/// The ids of the notifications we showed that are still on the screen.
type Ours = Arc<Mutex<HashSet<u32>>>;

/// The notifications of the desktop's server, shown as the owner of the background name.
pub struct DbusNotifier {
    connection: Connection,
    /// This app owns the background name: only then does it speak.
    owner: Arc<AtomicBool>,
    ours: Ours,
    /// The app's id: its desktop entry and its icon's name.
    app_id: String,
    /// Whether the server has actions, known after its first answer.
    actions: Mutex<Option<bool>>,
    stop: Arc<AtomicBool>,
    nudge: Nudge,
    /// The helper, joined when the seam is dropped.
    helper: Mutex<Option<JoinHandle<()>>>,
}

impl DbusNotifier {
    /// Serves on the connection of `tray`, which owns (or queues for) the background name, and starts the helper that
    /// reads the server's signals.
    #[must_use]
    pub fn start(tray: &DbusTray, events: Sender<NotifyEvent>, app_id: &str) -> Self {
        let (connection, owner) = tray.desktop();
        let ours = Ours::default();
        let stop = Arc::new(AtomicBool::new(false));
        let nudge = Nudge::default();
        let (c, o, s, n) = (
            connection.clone(),
            ours.clone(),
            stop.clone(),
            nudge.clone(),
        );
        let helper = std::thread::spawn(move || {
            block_on(async {
                if let Err(e) = listen(&c, &events, &o, &s, n).await {
                    log::warn(&format!("the notifier stopped following the server: {e}"));
                }
            });
        });
        Self {
            connection,
            owner,
            ours,
            app_id: app_id.to_owned(),
            actions: Mutex::new(None),
            stop,
            nudge,
            helper: Mutex::new(Some(helper)),
        }
    }

    fn ours(&self) -> std::sync::MutexGuard<'_, HashSet<u32>> {
        self.ours.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the server has actions: asked once, and kept when it answered.
    async fn has_actions(&self, proxy: &NotificationsProxy<'_>) -> bool {
        let known = *self.actions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known {
            return known;
        }
        let Ok(all) = proxy.get_capabilities().await else {
            return false;
        };
        let has = all.iter().any(|one| one == "actions");
        *self.actions.lock().unwrap_or_else(PoisonError::into_inner) = Some(has);
        has
    }

    /// `Notify`, with the button only when the server says it has actions.
    async fn call(&self, notification: &Notification) -> zbus::Result<u32> {
        let proxy = NotificationsProxy::builder(&self.connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let actions_work = self.has_actions(&proxy).await;
        let actions: Vec<&str> = match &notification.action {
            Some(label) if actions_work => vec![DEFAULT, label, OPEN, label],
            _ => Vec::new(),
        };
        let mut hints = HashMap::<String, OwnedVariant>::new();
        hints.insert(
            "desktop-entry".to_owned(),
            OwnedVariant::from(Str::from(self.app_id.clone())),
        );
        hints.insert("urgency".to_owned(), OwnedVariant::from(CRITICAL));
        let reply = self
            .connection
            .call_method(
                Some(SERVER),
                PATH,
                Some(SERVER),
                "Notify",
                &(
                    APP_NAME,
                    notification.replaces.map_or(0, |id| id.0),
                    self.app_id.as_str(),
                    notification.title.as_str(),
                    notification.body.as_str(),
                    actions,
                    hints,
                    -1_i32,
                ),
            )
            .await?;
        reply.body().deserialize::<u32>()
    }
}

impl Notifier for DbusNotifier {
    fn notify(&self, notification: &Notification) -> Option<NotificationId> {
        if !self.owner.load(Ordering::Relaxed) {
            return None;
        }
        let answer = block_on(async { follow::within(CALL, self.call(notification)).await });
        match answer {
            Some(Ok(id)) => {
                self.ours().insert(id);
                Some(NotificationId(id))
            }
            Some(Err(e)) => {
                log::warn(&format!("the notification was not shown: {e}"));
                None
            }
            None => {
                log::warn("the notification server did not answer in time");
                None
            }
        }
    }

    fn close(&self, id: NotificationId) {
        if !self.owner.load(Ordering::Relaxed) {
            return;
        }
        let closed = block_on(async {
            follow::within(CALL, async {
                NotificationsProxy::builder(&self.connection)
                    .cache_properties(CacheProperties::No)
                    .build()
                    .await?
                    .close_notification(id.0)
                    .await
            })
            .await
        });
        if !matches!(closed, Some(Ok(()))) {
            log::warn("the notification was not closed");
        }
    }
}

impl Drop for DbusNotifier {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.nudge.notify();
        let helper = self
            .helper
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(helper) = helper {
            // why: an Err is the helper's panic, which the panic hook has already reported
            helper.join().ok();
        }
    }
}

/// Forwards the server's signals about our notifications until the seam is dropped or the bus goes away.
async fn listen(
    connection: &Connection,
    events: &Sender<NotifyEvent>,
    ours: &Ours,
    stop: &AtomicBool,
    mut nudge: Nudge,
) -> zbus::Result<()> {
    let proxy = NotificationsProxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut actions = proxy.receive_action_invoked().await?;
    let mut closed = proxy.receive_notification_closed().await?;
    let mut tokens = proxy.receive_activation_token().await?;
    // the activation token of a notification comes before the action that uses it
    let mut waiting: HashMap<u32, String> = HashMap::new();
    while !stop.load(Ordering::Relaxed) {
        let next = poll_fn(|cx| {
            if let Poll::Ready(signal) = Pin::new(&mut tokens).poll_next(cx) {
                return Poll::Ready(signal.map(|signal| heard_token(&signal)));
            }
            if let Poll::Ready(signal) = Pin::new(&mut actions).poll_next(cx) {
                return Poll::Ready(signal.map(|signal| heard_action(&signal)));
            }
            if let Poll::Ready(signal) = Pin::new(&mut closed).poll_next(cx) {
                return Poll::Ready(signal.map(|signal| heard_closed(&signal)));
            }
            Pin::new(&mut nudge)
                .poll_next(cx)
                .map(|woken| woken.map(|()| Heard::Nothing))
        });
        let heard = match follow::within(LOOK, next).await {
            // the stream ended: the bus went away
            Some(None) => return Ok(()),
            Some(Some(heard)) => heard,
            None => continue,
        };
        let Some(event) = event_for(heard, ours, &mut waiting) else {
            continue;
        };
        if events.send(event).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

/// What the user did, from what the server said; `None` for what is not about a notification of ours. A token is kept for
/// the action that follows it.
fn event_for(heard: Heard, ours: &Ours, waiting: &mut HashMap<u32, String>) -> Option<NotifyEvent> {
    match heard {
        Heard::Token(id, token) if has(ours, id) => {
            waiting.insert(id, token);
            None
        }
        Heard::Action(id, key) if (key == OPEN || key == DEFAULT) && has(ours, id) => {
            Some(NotifyEvent::Action {
                id: NotificationId(id),
                token: waiting.remove(&id),
            })
        }
        Heard::Closed(id, reason) if forget(ours, id) => {
            waiting.remove(&id);
            (reason == DISMISSED).then_some(NotifyEvent::Dismissed(NotificationId(id)))
        }
        _ => None,
    }
}

fn heard_action(signal: &ActionInvoked) -> Heard {
    signal.args().map_or(Heard::Nothing, |args| {
        let (id, key) = (args.id, args.action_key);
        Heard::Action(id, key)
    })
}

fn heard_closed(signal: &NotificationClosed) -> Heard {
    signal
        .args()
        .map_or(Heard::Nothing, |args| Heard::Closed(args.id, args.reason))
}

fn heard_token(signal: &ActivationToken) -> Heard {
    signal.args().map_or(Heard::Nothing, |args| {
        let (id, token) = (args.id, args.activation_token);
        Heard::Token(id, token)
    })
}

fn has(ours: &Ours, id: u32) -> bool {
    ours.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&id)
}

/// Takes `id` out of the notifications on the screen; whether it was one of ours.
fn forget(ours: &Ours, id: u32) -> bool {
    ours.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id)
}
