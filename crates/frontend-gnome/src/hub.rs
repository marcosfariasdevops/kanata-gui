//! The one session of the GNOME frontend, and the window that hears it (ADR 0008, ADR 0031).
//!
//! The session runs every closure it has for the UI thread through `GLib`'s default main context
//! (`glib::MainContext::invoke`), so each event reaches [`dispatch`] on the main thread, in the order the session made them,
//! and goes to the window, then to the listeners a test added. The hub lives on that thread alone: no lock, and nothing
//! shared between threads.

use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use kanata_gui_core::service::Systemd;
use kanata_gui_session::{Event, Instance, Parts, Session};

use crate::window::Window;

/// What hears the session's events besides the window (a test); false once it wants no more.
type Listener = Box<dyn Fn(&Event) -> bool>;

#[derive(Default)]
struct Hub {
    session: Option<Session>,
    window: Option<glib::WeakRef<Window>>,
    listeners: Vec<Listener>,
    /// The name this launch owns, served once the session starts (ADR 0009).
    instance: Option<Instance>,
    /// The code the session said to quit with.
    exit: Option<i32>,
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

/// Keeps the single-instance name this launch claimed until the session starts and serves it.
pub fn keep(instance: Instance) {
    HUB.with(|hub| hub.borrow_mut().instance = Some(instance));
}

/// Starts the session on `parts`, its events going to `window`; serves the instance kept, if any.
pub fn start<S>(parts: Parts<S>, window: &Window)
where
    S: Systemd + Send + Sync + 'static,
{
    HUB.with(|hub| hub.borrow_mut().window = Some(window.downgrade()));
    // why: `invoke` runs its job at once on any thread that finds the main context without an owner, and the session calls
    // it from its own threads; owned by this thread for good, the context takes every job as an idle source and runs it here
    // (GLib's acquire is per thread and counted, so the main loop's own acquire still works)
    match glib::MainContext::default().acquire() {
        Ok(guard) => std::mem::forget(guard),
        Err(e) => kanata_gui_core::log::error(&format!("the main context: {e}")),
    }
    let session = Session::start(
        parts,
        |job| glib::MainContext::default().invoke(job),
        |event| dispatch(&event),
    );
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

/// Hands every event from now on to `listener`, on the UI thread, after the window has it, until it returns false.
pub fn listen(listener: impl Fn(&Event) -> bool + 'static) {
    HUB.with(|hub| hub.borrow_mut().listeners.push(Box::new(listener)));
}

/// Keeps the code the session said to quit with.
pub fn quit_with(code: i32) {
    HUB.with(|hub| hub.borrow_mut().exit = Some(code));
}

/// The code the session said to quit with, if it did.
pub fn exit_code() -> Option<i32> {
    HUB.with(|hub| hub.borrow().exit)
}

/// Ends the session, as the app ends: its threads stop; kanata keeps running, as a systemd user unit.
pub fn stop() {
    let session = HUB.with(|hub| hub.borrow_mut().session.take());
    drop(session);
}

/// Runs on the UI thread: one event of the session's. No borrow of the hub is held while the window or a listener runs,
/// since either may send a command.
fn dispatch(event: &Event) {
    let window = HUB.with(|hub| {
        hub.borrow()
            .window
            .as_ref()
            .and_then(glib::WeakRef::upgrade)
    });
    if let Some(window) = window {
        window.handle(event);
    }
    let mut listeners = HUB.with(|hub| std::mem::take(&mut hub.borrow_mut().listeners));
    listeners.retain(|listener| listener(event));
    HUB.with(|hub| {
        let mut hub = hub.borrow_mut();
        // a listener added while these ran goes after them
        listeners.append(&mut hub.listeners);
        hub.listeners = listeners;
    });
}
