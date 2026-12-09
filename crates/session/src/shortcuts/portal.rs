//! The GlobalShortcuts portal: `CreateSession`, `BindShortcuts` and `ListShortcuts`, and the signals `Activated` and
//! `ShortcutsChanged` ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). The handshake is the portals' own
//! ([`crate::portal`]).
//!
//! One helper thread does it all. It connects, waits until the connection with the unique name it was given owns the
//! background name ([ADR 0009](../../../../docs/adr/0009-frontend-identity.md)), registers the shortcuts and then forwards
//! what the portal emits for the session it made, until the seam is dropped. The calls that can prompt (the requests and
//! the wait for their answers) have one limit of time together, and the seam's state is `Pending` while they run. The
//! signal streams are made with the portal's name as sender, so only its owner is heard.

use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kanata_gui_core::log;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::{self, Message};
use zbus::export::futures_core::Stream;
use zbus::names::BusName;
use zbus::proxy::SignalStream;
use zbus::{
    Connection, DeserializeDict, OwnedObjectPath, OwnedVariant, Type, Variant, block_on, fdo, proxy,
};

use super::{ShortcutAction, ShortcutEvent, Shortcuts, ShortcutsState};
use crate::layout::follow::{self, within};
use crate::portal::{self, Failure, PORTAL, PORTAL_PATH, classify, other};
use crate::tray::BACKGROUND;

const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

/// How often the helper looks whether the seam was dropped, while it waits for something.
const LOOK: Duration = Duration::from_millis(100);

#[proxy(
    interface = "org.freedesktop.portal.GlobalShortcuts",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait GlobalShortcuts {
    fn create_session(&self, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;

    fn bind_shortcuts(
        &self,
        session_handle: &zbus::zvariant::ObjectPath<'_>,
        shortcuts: &[(&str, HashMap<&str, Variant<'_>>)],
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn list_shortcuts(
        &self,
        session_handle: &zbus::zvariant::ObjectPath<'_>,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

/// How a desktop's portal learns the app's id when the app is not in a Flatpak: with it the shortcuts are listed under the
/// app's name in the desktop's settings. A desktop that has no such call, or an app that has an id already, answers an
/// error, which is of no consequence.
#[proxy(
    interface = "org.freedesktop.host.portal.Registry",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Registry {
    fn register(&self, app_id: &str, options: HashMap<&str, Variant<'_>>) -> zbus::Result<()>;
}

/// What a shortcut says of itself in the portal's answers.
#[derive(Debug, DeserializeDict, Type)]
#[zvariant(signature = "a{sv}")]
struct Properties {
    trigger_description: Option<String>,
}

/// The results of a request's `Response`.
#[derive(Debug, DeserializeDict, Type)]
#[zvariant(signature = "a{sv}")]
struct Results {
    session_handle: Option<String>,
    shortcuts: Option<Vec<(String, Properties)>>,
}

/// What the desktop assigned, for each action in the order the actions are listed.
fn assigned(shortcuts: &[(String, Properties)]) -> ShortcutsState {
    ShortcutsState::Bound(
        ShortcutAction::ALL
            .into_iter()
            .map(|action| {
                let trigger = shortcuts
                    .iter()
                    .find(|(id, _)| id == action.id())
                    .and_then(|(_, properties)| properties.trigger_description.clone())
                    .unwrap_or_default();
                (action, trigger)
            })
            .collect(),
    )
}

/// What a request that ended with no answer to use makes of the seam's state.
fn outcome(failure: Failure) -> ShortcutsState {
    match failure {
        Failure::NoPortal => ShortcutsState::Unavailable(Message::ShortcutsNoPortal),
        Failure::Refused => ShortcutsState::Failed(Message::ShortcutsRefused),
        Failure::TimedOut => ShortcutsState::Failed(Message::ShortcutsTimedOut),
        Failure::Other(detail) => ShortcutsState::Failed(Message::ShortcutsFailed { detail }),
    }
}

/// Why a wait ended with no result.
enum Cut {
    TimedOut,
    Stopped,
}

/// Runs `future` for at most `timeout`, looking every [`LOOK`] whether the seam was dropped, so a dialog that waits does not
/// hold the end of the app back.
async fn limited<T>(
    timeout: Duration,
    stop: &AtomicBool,
    future: impl Future<Output = T>,
) -> Result<T, Cut> {
    let mut future = pin!(future);
    let until = Instant::now() + timeout;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Cut::Stopped);
        }
        let left = until
            .checked_duration_since(Instant::now())
            .ok_or(Cut::TimedOut)?;
        if let Some(done) = within(left.min(LOOK), poll_fn(|cx| future.as_mut().poll(cx))).await {
            return Ok(done);
        }
    }
}

/// What the helper needs of the seam.
struct Context {
    address: BusAddress,
    app_id: String,
    owner: String,
    timeout: Duration,
    actions: Vec<ShortcutAction>,
    state: Arc<Mutex<ShortcutsState>>,
    events: Sender<ShortcutEvent>,
    stop: Arc<AtomicBool>,
}

impl Context {
    /// Records `next` as the state and tells the channel.
    fn settle(&self, next: ShortcutsState) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = next.clone();
        // why: the receiver is gone once the session is, and then no one is left to tell
        self.events.send(ShortcutEvent::Changed(next)).ok();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// The session the portal made, and the signals it emits.
struct Session {
    // why: the streams end with the connection
    _connection: Connection,
    handle: String,
    activated: Pin<Box<SignalStream<'static>>>,
    changed: Pin<Box<SignalStream<'static>>>,
    assigned: ShortcutsState,
}

/// Waits until the connection named `owner` owns the background name; `false` when the seam was dropped first.
async fn owned(connection: &Connection, owner: &str, stop: &AtomicBool) -> Result<bool, Failure> {
    let bus = fdo::DBusProxy::new(connection)
        .await
        .map_err(|e| classify(&e))?;
    // why: made before the first look, so no change falls between
    let mut changes = follow::owner_changes(connection, BACKGROUND)
        .await
        .map_err(|e| classify(&e))?;
    let name = BusName::try_from(BACKGROUND).map_err(other)?;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        if bus
            .get_name_owner(name.clone())
            .await
            .is_ok_and(|current| current.as_str() == owner)
        {
            return Ok(true);
        }
        let heard = within(LOOK, poll_fn(|cx| changes.as_mut().poll_next(cx))).await;
        if matches!(heard, Some(None)) {
            return Err(Failure::Other("the bus went away".to_owned()));
        }
    }
}

/// Makes the portal's session and binds the actions: the calls that can prompt.
async fn register(
    connection: Connection,
    app_id: &str,
    actions: &[ShortcutAction],
) -> Result<Session, Failure> {
    // why: the portal learns an app that is not in a Flatpak by this call, before any other
    if let Ok(registry) = RegistryProxy::new(&connection).await
        && let Err(e) = registry.register(app_id, HashMap::new()).await
    {
        log::debug(&format!("the portal did not take the app id: {e}"));
    }
    let shortcuts = zbus::Proxy::new(&connection, PORTAL, PORTAL_PATH, INTERFACE)
        .await
        .map_err(|e| classify(&e))?;
    // why: before the session is made, so no press is missed
    let activated = Box::pin(
        shortcuts
            .receive_signal("Activated")
            .await
            .map_err(|e| classify(&e))?,
    );
    let changed = Box::pin(
        shortcuts
            .receive_signal("ShortcutsChanged")
            .await
            .map_err(|e| classify(&e))?,
    );
    let proxy = GlobalShortcutsProxy::new(&connection)
        .await
        .map_err(|e| classify(&e))?;

    let answer = portal::handshake(&connection, |token| {
        let options = HashMap::from([
            (
                "session_handle_token",
                Variant::new(format!("{token}_session")),
            ),
            ("handle_token", Variant::new(token)),
        ]);
        let proxy = &proxy;
        async move { proxy.create_session(options).await }
    })
    .await?;
    let (code, results): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)?;
    let handle = results
        .session_handle
        .ok_or_else(|| Failure::Other("the portal made no session".to_owned()))?;
    let session = OwnedObjectPath::try_from(handle.clone()).map_err(other)?;

    let described: Vec<(&str, String)> = actions
        .iter()
        .map(|action| (action.id(), text::show(&action.description()).text))
        .collect();
    let answer = portal::handshake(&connection, |token| {
        let shortcuts: Vec<(&str, HashMap<&str, Variant<'_>>)> = described
            .iter()
            .map(|(id, description)| {
                // why: no preferred trigger, so every action starts unassigned
                (
                    *id,
                    HashMap::from([("description", Variant::new(description.clone()))]),
                )
            })
            .collect();
        let options = HashMap::from([("handle_token", Variant::new(token))]);
        let (proxy, session) = (&proxy, &session);
        async move { proxy.bind_shortcuts(session, &shortcuts, "", options).await }
    })
    .await?;
    let (code, _): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)?;

    let answer = portal::handshake(&connection, |token| {
        let options = HashMap::from([("handle_token", Variant::new(token))]);
        let (proxy, session) = (&proxy, &session);
        async move { proxy.list_shortcuts(session, options).await }
    })
    .await?;
    let (code, listed): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)?;
    Ok(Session {
        _connection: connection,
        handle,
        activated,
        changed,
        assigned: assigned(&listed.shortcuts.unwrap_or_default()),
    })
}

/// What the next signal of the session is.
enum Signal {
    Activated(zbus::Message),
    Changed(zbus::Message),
}

/// The next signal of either stream; `None` when one of them ended: the bus went away.
async fn next_signal(
    activated: &mut Pin<Box<SignalStream<'static>>>,
    changed: &mut Pin<Box<SignalStream<'static>>>,
) -> Option<Signal> {
    poll_fn(|cx| {
        if let Poll::Ready(message) = activated.as_mut().poll_next(cx) {
            return Poll::Ready(message.map(Signal::Activated));
        }
        if let Poll::Ready(message) = changed.as_mut().poll_next(cx) {
            return Poll::Ready(message.map(Signal::Changed));
        }
        Poll::Pending
    })
    .await
}

/// Forwards what the portal emits for `session` until the seam is dropped or the bus goes away.
async fn listen(mut session: Session, context: &Context) {
    while !context.stopped() {
        let heard = within(
            LOOK,
            next_signal(&mut session.activated, &mut session.changed),
        )
        .await;
        match heard {
            None => {}
            Some(None) => {
                context.settle(outcome(Failure::Other("the bus went away".to_owned())));
                return;
            }
            Some(Some(Signal::Activated(message))) => {
                let Ok((handle, id, _time, _options)) = message.body().deserialize::<(
                    OwnedObjectPath,
                    String,
                    u64,
                    HashMap<String, OwnedVariant>,
                )>() else {
                    continue;
                };
                // a press for another session of the same connection is not ours
                if handle.as_str() != session.handle {
                    continue;
                }
                if let Some(action) = ShortcutAction::from_id(&id) {
                    // why: the receiver is gone once the session is
                    context.events.send(ShortcutEvent::Activated(action)).ok();
                }
            }
            Some(Some(Signal::Changed(message))) => {
                let Ok((handle, shortcuts)) = message
                    .body()
                    .deserialize::<(OwnedObjectPath, Vec<(String, Properties)>)>()
                else {
                    continue;
                };
                if handle.as_str() == session.handle {
                    context.settle(assigned(&shortcuts));
                }
            }
        }
    }
}

/// The whole of the helper: connect, wait for the background name, register, listen.
async fn run(context: Context) {
    let connection = match limited(
        context.timeout,
        &context.stop,
        portal::connect(&context.address),
    )
    .await
    {
        Ok(Ok(connection)) => connection,
        Ok(Err(failure)) => return context.settle(outcome(failure)),
        Err(Cut::TimedOut) => return context.settle(outcome(Failure::TimedOut)),
        Err(Cut::Stopped) => return,
    };
    match owned(&connection, &context.owner, &context.stop).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(failure) => return context.settle(outcome(failure)),
    }
    let registered = limited(
        context.timeout,
        &context.stop,
        register(connection, &context.app_id, &context.actions),
    )
    .await;
    match registered {
        Ok(Ok(session)) => {
            context.settle(session.assigned.clone());
            listen(session, &context).await;
        }
        Ok(Err(failure)) => {
            if let Failure::Other(detail) = &failure {
                log::warn(&format!("the GlobalShortcuts portal: {detail}"));
            }
            context.settle(outcome(failure));
        }
        Err(Cut::TimedOut) => context.settle(outcome(Failure::TimedOut)),
        Err(Cut::Stopped) => {}
    }
}

/// The global shortcuts through the GlobalShortcuts portal, on the bus at the address it was made with.
pub struct PortalShortcuts {
    address: BusAddress,
    app_id: String,
    owner: String,
    timeout: Duration,
    state: Arc<Mutex<ShortcutsState>>,
    events: Sender<ShortcutEvent>,
    stop: Arc<AtomicBool>,
    /// The helper, joined when the seam is dropped.
    helper: Mutex<Option<JoinHandle<()>>>,
}

impl PortalShortcuts {
    /// A seam on the bus at `address` for the app `app_id`, which registers once the connection named `owner` owns the
    /// background name; each call of the portal waits at most `timeout`.
    #[must_use]
    pub fn new(
        address: &BusAddress,
        app_id: &str,
        owner: String,
        timeout: Duration,
        events: Sender<ShortcutEvent>,
    ) -> Self {
        Self {
            address: address.clone(),
            app_id: app_id.to_owned(),
            owner,
            timeout,
            state: Arc::new(Mutex::new(ShortcutsState::Pending)),
            events,
            stop: Arc::new(AtomicBool::new(false)),
            helper: Mutex::new(None),
        }
    }
}

impl Shortcuts for PortalShortcuts {
    fn state(&self) -> ShortcutsState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn bind(&self, actions: &[ShortcutAction]) {
        let mut helper = self.helper.lock().unwrap_or_else(PoisonError::into_inner);
        if helper
            .as_ref()
            .is_some_and(|running| !running.is_finished())
        {
            return;
        }
        if let Some(done) = helper.take() {
            // why: an Err is the helper's panic, which the panic hook has already reported
            done.join().ok();
        }
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = ShortcutsState::Pending;
        let context = Context {
            address: self.address.clone(),
            app_id: self.app_id.clone(),
            owner: self.owner.clone(),
            timeout: self.timeout,
            actions: actions.to_vec(),
            state: self.state.clone(),
            events: self.events.clone(),
            stop: self.stop.clone(),
        };
        *helper = Some(std::thread::spawn(move || block_on(run(context))));
    }
}

impl Drop for PortalShortcuts {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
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
