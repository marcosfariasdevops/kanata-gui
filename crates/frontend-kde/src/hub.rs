//! The one session of the KDE frontend, and the bridges that hear it (ADR 0008).
//!
//! The first bridge QML creates starts the session ([`start`]) on the parts the app gave ([`prepare`]); its closures for
//! the UI thread go through that object's queue, and there each event goes to every bridge that listens ([`listen`]). A
//! page's bridge is created after the session's first events, so the hub keeps the last keyboard view, the last checks,
//! the last changes, the last preset list and the last settings of the preset and hands them to a listener that comes later. The hub
//! lives on the UI thread alone: no lock, and nothing shared between threads.

use std::cell::RefCell;

use cxx_qt::{CxxQtThread, Threading};
use kanata_gui_core::service::Systemd;
use kanata_gui_session::{Event, Instance, Job, Parts, Session};

/// A bridge that takes the session's events; false once its object is gone, which drops it. It queues the event on its
/// object and returns: it runs while the hub dispatches, so it calls nothing of the hub's.
type Listener = Box<dyn Fn(&Event) -> bool>;

/// Starts the session on the parts it holds; its argument runs a job on the UI thread.
type Starter = Box<dyn FnOnce(Box<dyn Fn(Job) + Send>) -> Session>;

#[derive(Default)]
struct Hub {
    session: Option<Session>,
    /// What starts the session, until it is started.
    starter: Option<Starter>,
    listeners: Vec<Listener>,
    /// The last keyboard view, the last checks, the last changes, the last preset list, the last settings of the preset
    /// and the last keyboards with a preset of their own, for a listener that comes later.
    keyboard: Option<Event>,
    checks: Option<Event>,
    changes: Option<Event>,
    presets: Option<Event>,
    preset_settings: Option<Event>,
    claims: Option<Event>,
    /// The name this launch owns, served once the session starts (ADR 0009).
    instance: Option<Instance>,
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

/// Keeps the single-instance name this launch claimed until the session starts and serves it.
pub fn keep(instance: Instance) {
    HUB.with(|hub| hub.borrow_mut().instance = Some(instance));
}

/// The parts the session starts on; called before the QML is loaded.
pub fn prepare<S>(parts: Parts<S>)
where
    S: Systemd + Send + Sync + 'static,
{
    let starter: Starter = Box::new(move |ui| Session::start(parts, ui, |event| dispatch(&event)));
    HUB.with(|hub| hub.borrow_mut().starter = Some(starter));
}

/// Starts the session, once; every closure it has for the UI thread is queued on `object`'s.
pub fn start<T: Threading + 'static>(object: CxxQtThread<T>) {
    let Some(starter) = HUB.with(|hub| hub.borrow_mut().starter.take()) else {
        debug_assert!(
            HUB.with(|hub| hub.borrow().session.is_some()),
            "a bridge was created before App::new prepared the session"
        );
        return;
    };
    let session = starter(Box::new(move |job| {
        // why: a failed queue means the object is gone, and with it the window
        object.queue(move |_| job()).ok();
    }));
    if let Some(instance) = HUB.with(|hub| hub.borrow_mut().instance.take()) {
        session.serve(instance);
    }
    HUB.with(|hub| hub.borrow_mut().session = Some(session));
}

/// Runs `command` on the session, once it is started. A command only sends to the session, and calls nothing of the
/// hub's.
pub fn with(command: impl FnOnce(&Session)) {
    HUB.with(|hub| {
        if let Some(session) = &hub.borrow().session {
            command(session);
        }
    });
}

/// Hands every event from now on to `listener`, on the UI thread, beginning with the last keyboard view, the last
/// checks, the last changes, the last preset list, the last settings of the preset and the last keyboards with a preset
/// of their own, until it returns false.
pub fn listen(listener: impl Fn(&Event) -> bool + 'static) {
    let kept = HUB.with(|hub| {
        let hub = hub.borrow();
        [
            hub.keyboard.clone(),
            hub.checks.clone(),
            hub.changes.clone(),
            hub.presets.clone(),
            hub.preset_settings.clone(),
            hub.claims.clone(),
        ]
    });
    if kept.iter().flatten().all(&listener) {
        HUB.with(|hub| hub.borrow_mut().listeners.push(Box::new(listener)));
    }
}

/// Runs on the UI thread: one event of the session's.
fn dispatch(event: &Event) {
    HUB.with(|hub| {
        match event {
            Event::Keyboard(_) => hub.borrow_mut().keyboard = Some(event.clone()),
            Event::Checks(_) => hub.borrow_mut().checks = Some(event.clone()),
            Event::Changes(_) => hub.borrow_mut().changes = Some(event.clone()),
            Event::Presets(_) => hub.borrow_mut().presets = Some(event.clone()),
            Event::PresetSettings(_) => hub.borrow_mut().preset_settings = Some(event.clone()),
            Event::Keyboards(_) => hub.borrow_mut().claims = Some(event.clone()),
            _ => {}
        }
        hub.borrow_mut()
            .listeners
            .retain(|listener| listener(event));
    });
}
