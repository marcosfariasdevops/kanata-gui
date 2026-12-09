//! The `GlobalShortcuts` portal: `CreateSession`, `BindShortcuts` and `ListShortcuts`, and the signals `Activated` and
//! `ShortcutsChanged` ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). The handshake is the portals' own
//! ([`crate::portal`]).
//!
//! One helper thread does it all. It waits until this app owns the background name ([ADR 0009](../../../../docs/adr/0009-frontend-identity.md);
//! the tray's flag says so), connects, registers the shortcuts and then forwards
//! what the portal emits for the session it made, until the seam is dropped. The calls that can prompt (the requests and
//! the wait for their answers) have a limit of time each, and the seam's state is `Pending` while they run. The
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
use zbus::proxy::SignalStream;
use zbus::{
    Connection, DeserializeDict, OwnedObjectPath, OwnedVariant, Type, Variant, block_on, proxy,
};

use super::{ShortcutAction, ShortcutEvent, Shortcuts, ShortcutsState};
use crate::layout::follow::{self, Changes, within};
use crate::portal::{self, Failure, PORTAL, PORTAL_PATH, classify, other};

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
        session_handle: &zbus::ObjectPath<'_>,
        shortcuts: &[(&str, HashMap<&str, Variant<'_>>)],
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn list_shortcuts(
        &self,
        session_handle: &zbus::ObjectPath<'_>,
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

/// Why a step ended with no result.
enum Halt {
    Failed(Failure),
    /// The seam was dropped.
    Dropped,
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// Fails when the thread has no runtime to time a wait on: without one every wait would end at once and the helper would
/// loop without rest.
fn runtime() -> Result<(), Failure> {
    zruntime::SharedRuntime::current()
        .map(drop)
        .map_err(|_| Failure::Other("no runtime to time a wait".to_owned()))
}

/// Waits for `future`, one call of the portal, for at most `timeout`, looking every [`LOOK`] whether the seam was dropped,
/// so a dialog that waits does not hold the end of the app back. Each call of the portal has a limit of its own.
async fn step<T>(
    timeout: Duration,
    stop: &AtomicBool,
    future: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Halt> {
    runtime()?;
    let mut future = pin!(future);
    let until = Instant::now() + timeout;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Halt::Dropped);
        }
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            return Err(Failure::TimedOut.into());
        };
        if let Some(done) = within(left.min(LOOK), poll_fn(|cx| future.as_mut().poll(cx))).await {
            return done.map_err(Halt::Failed);
        }
    }
}

/// What the helper needs of the seam.
struct Context {
    address: BusAddress,
    app_id: String,
    owner: Arc<AtomicBool>,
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

/// What the helper makes before the session: the proxy and the streams of what the portal emits.
struct Prepared {
    proxy: GlobalShortcutsProxy<'static>,
    activated: Pin<Box<SignalStream<'static>>>,
    changed: Pin<Box<SignalStream<'static>>>,
    /// The portal's name changed hands: it restarted, and its sessions are gone.
    portal_changes: Changes,
}

/// The session the portal made, and what is heard of it.
struct Session {
    // why: the streams end with the connection
    _connection: Connection,
    handle: String,
    activated: Pin<Box<SignalStream<'static>>>,
    changed: Pin<Box<SignalStream<'static>>>,
    portal_changes: Changes,
    assigned: ShortcutsState,
}

/// Waits until this app owns the background name, which the tray's flag says; `false` when the seam was dropped first.
async fn owned(owner: &AtomicBool, stop: &AtomicBool) -> Result<bool, Failure> {
    runtime()?;
    while !owner.load(Ordering::Relaxed) {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        // why: a timer, to look again
        within(LOOK, std::future::pending::<()>()).await;
    }
    Ok(!stop.load(Ordering::Relaxed))
}

/// Tells the portal the app's id, and makes the streams of what it emits, before any session exists.
async fn prepare(connection: &Connection, app_id: &str) -> Result<Prepared, Failure> {
    // why: the portal learns an app that is not in a Flatpak by this call, before any other
    if let Ok(registry) = RegistryProxy::new(connection).await
        && let Err(e) = registry.register(app_id, HashMap::new()).await
    {
        log::debug(&format!("the portal did not take the app id: {e}"));
    }
    let shortcuts = zbus::Proxy::new(connection, PORTAL, PORTAL_PATH, INTERFACE)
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
    let portal_changes = follow::owner_changes(connection, PORTAL)
        .await
        .map_err(|e| classify(&e))?;
    let proxy = GlobalShortcutsProxy::new(connection)
        .await
        .map_err(|e| classify(&e))?;
    Ok(Prepared {
        proxy,
        activated,
        changed,
        portal_changes,
    })
}

/// `CreateSession`: the session's handle, as the portal says it and as a path.
async fn create_session(
    connection: &Connection,
    proxy: &GlobalShortcutsProxy<'_>,
) -> Result<(String, OwnedObjectPath), Failure> {
    let answer = portal::handshake(connection, |token| {
        let options = HashMap::from([
            (
                "session_handle_token",
                Variant::new(format!("{token}_session")),
            ),
            ("handle_token", Variant::new(token)),
        ]);
        async move { proxy.create_session(options).await }
    })
    .await?;
    let (code, results): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)?;
    let handle = results
        .session_handle
        .ok_or_else(|| Failure::Other("the portal made no session".to_owned()))?;
    let session = OwnedObjectPath::try_from(handle.clone()).map_err(other)?;
    Ok((handle, session))
}

/// `BindShortcuts` for `actions`, with no preferred trigger, so every action starts unassigned.
async fn bind_shortcuts(
    connection: &Connection,
    proxy: &GlobalShortcutsProxy<'_>,
    session: &OwnedObjectPath,
    actions: &[ShortcutAction],
) -> Result<(), Failure> {
    let described: Vec<(&str, String)> = actions
        .iter()
        .map(|action| (action.id(), text::show(&action.description()).text))
        .collect();
    let answer = portal::handshake(connection, |token| {
        let shortcuts: Vec<(&str, HashMap<&str, Variant<'_>>)> = described
            .iter()
            .map(|(id, description)| {
                (
                    *id,
                    HashMap::from([("description", Variant::new(description.clone()))]),
                )
            })
            .collect();
        let options = HashMap::from([("handle_token", Variant::new(token))]);
        async move { proxy.bind_shortcuts(session, &shortcuts, "", options).await }
    })
    .await?;
    let (code, _): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)
}

/// `ListShortcuts`: what the desktop assigned.
async fn list_shortcuts(
    connection: &Connection,
    proxy: &GlobalShortcutsProxy<'_>,
    session: &OwnedObjectPath,
) -> Result<ShortcutsState, Failure> {
    let answer = portal::handshake(connection, |token| {
        let options = HashMap::from([("handle_token", Variant::new(token))]);
        async move { proxy.list_shortcuts(session, options).await }
    })
    .await?;
    let (code, listed): (u32, Results) = answer.body().deserialize().map_err(other)?;
    portal::code(code)?;
    Ok(assigned(&listed.shortcuts.unwrap_or_default()))
}

/// Makes the portal's session and binds the actions. Each call of the portal has its own limit of time.
async fn register(connection: Connection, context: &Context) -> Result<Session, Halt> {
    let (timeout, stop) = (context.timeout, &*context.stop);
    let prepared = step(timeout, stop, prepare(&connection, &context.app_id)).await?;
    let (handle, session) =
        step(timeout, stop, create_session(&connection, &prepared.proxy)).await?;
    step(
        timeout,
        stop,
        bind_shortcuts(&connection, &prepared.proxy, &session, &context.actions),
    )
    .await?;
    let assigned = step(
        timeout,
        stop,
        list_shortcuts(&connection, &prepared.proxy, &session),
    )
    .await?;
    Ok(Session {
        _connection: connection,
        handle,
        activated: prepared.activated,
        changed: prepared.changed,
        portal_changes: prepared.portal_changes,
        assigned,
    })
}

/// What the next signal of the session is.
enum Signal {
    Activated(zbus::Message),
    Changed(zbus::Message),
    PortalChanged,
}

/// The next signal of the streams; `None` when one of them ended: the bus went away.
async fn next_signal(session: &mut Session) -> Option<Signal> {
    poll_fn(|cx| {
        if let Poll::Ready(message) = session.activated.as_mut().poll_next(cx) {
            return Poll::Ready(message.map(Signal::Activated));
        }
        if let Poll::Ready(message) = session.changed.as_mut().poll_next(cx) {
            return Poll::Ready(message.map(Signal::Changed));
        }
        if let Poll::Ready(change) = session.portal_changes.as_mut().poll_next(cx) {
            return Poll::Ready(change.map(|()| Signal::PortalChanged));
        }
        Poll::Pending
    })
    .await
}

/// Why the listening ended.
enum Ended {
    Dropped,
    /// The portal restarted, or went away.
    PortalChanged,
    BusGone,
}

/// Forwards what the portal emits for the session until the seam is dropped, the portal changes hands or the bus goes away.
async fn listen(mut session: Session, context: &Context) -> Ended {
    if runtime().is_err() {
        return Ended::BusGone;
    }
    while !context.stopped() {
        match within(LOOK, next_signal(&mut session)).await {
            None => {}
            Some(None) => return Ended::BusGone,
            Some(Some(Signal::PortalChanged)) => return Ended::PortalChanged,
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
    Ended::Dropped
}

/// Connects, registers and listens, once.
async fn serve(context: &Context) -> Result<Ended, Halt> {
    let connection = step(
        context.timeout,
        &context.stop,
        portal::connect(&context.address),
    )
    .await?;
    let session = register(connection, context).await?;
    context.settle(session.assigned.clone());
    Ok(listen(session, context).await)
}

/// Waits until the portal's name has an owner.
async fn owner_appears(connection: &Connection) -> Result<(), Failure> {
    while !follow::has_owner(connection, PORTAL)
        .await
        .map_err(|e| classify(&e))?
    {
        // why: a timer, to look again
        within(LOOK, std::future::pending::<()>()).await;
    }
    Ok(())
}

/// After the portal changed hands: waits, for the limit of a call, for it to be back. A portal that does not come back is
/// no portal.
async fn portal_back(context: &Context) -> Result<(), Halt> {
    let connection = step(
        context.timeout,
        &context.stop,
        portal::connect(&context.address),
    )
    .await?;
    step(context.timeout, &context.stop, owner_appears(&connection))
        .await
        .map_err(|halt| match halt {
            Halt::Failed(Failure::TimedOut) => Halt::Failed(Failure::NoPortal),
            other => other,
        })
}

/// The whole of the helper: wait for the background name, then register and listen, and register again when the portal
/// restarts.
async fn run(context: Context) {
    match owned(&context.owner, &context.stop).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(failure) => return context.settle(outcome(failure)),
    }
    loop {
        let failure = match serve(&context).await {
            Ok(Ended::Dropped) | Err(Halt::Dropped) => return,
            Ok(Ended::BusGone) => Failure::Other("the bus went away".to_owned()),
            Ok(Ended::PortalChanged) => {
                context.settle(ShortcutsState::Pending);
                match portal_back(&context).await {
                    Ok(()) => continue,
                    Err(Halt::Dropped) => return,
                    Err(Halt::Failed(failure)) => failure,
                }
            }
            Err(Halt::Failed(failure)) => failure,
        };
        if let Failure::Other(detail) = &failure {
            log::warn(&format!("the GlobalShortcuts portal: {detail}"));
        }
        return context.settle(outcome(failure));
    }
}

/// The global shortcuts through the `GlobalShortcuts` portal, on the bus at the address it was made with.
pub struct PortalShortcuts {
    address: BusAddress,
    app_id: String,
    owner: Arc<AtomicBool>,
    timeout: Duration,
    state: Arc<Mutex<ShortcutsState>>,
    events: Sender<ShortcutEvent>,
    stop: Arc<AtomicBool>,
    /// The helper, joined when the seam is dropped.
    helper: Mutex<Option<JoinHandle<()>>>,
}

impl PortalShortcuts {
    /// A seam on the bus at `address` for the app `app_id`, which registers once `owner` says this app owns the background
    /// name (the tray's flag); each call of the portal waits at most `timeout`.
    #[must_use]
    pub fn new(
        address: &BusAddress,
        app_id: &str,
        owner: Arc<AtomicBool>,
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
        // why: a helper that settled on a failure ends at once, so asking again does not wait for it to be seen finished
        let over = matches!(
            self.state(),
            ShortcutsState::Failed(_) | ShortcutsState::Unavailable(_)
        );
        if !over
            && helper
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
