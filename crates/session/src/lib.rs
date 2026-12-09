//! The session ([ADR 0008](../../../docs/adr/0008-session-and-frontends.md)): what any frontend needs between
//! `kanata-gui-core` and its widgets.
//!
//! A frontend starts one [`Session`] and then only talks to it: it sends commands (the methods of [`Session`]) and
//! is handed typed [`Event`]s on its UI thread. The session owns its threads:
//! - the session thread, which holds the state, polls the unit every [`Parts::tick`] and decides what the window does;
//! - one thread per start or stop of kanata, since both block on systemd and the start also on kanata's answer;
//! - one thread per TCP link, which hands the link's events to the session thread. A link is made while the unit is
//!   running or starting, and dropped when it is not.
//!
//! None of them needs a call from the UI to keep going. Every event reaches the frontend's handler through the `ui`
//! closure of [`Session::start`], in the order the session made them.

mod parts;
mod state;
#[cfg(test)]
mod tests;
mod thread;

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

/// What a start that worked reports: the preset, kanata's version and its layer.
pub use kanata_gui_core::activate::Activated;
pub use parts::{Connect, Dirs, Parts};
pub use state::{Event, KanataState, Link, Order, QuitNote, StartError, Unit};
use thread::Input;

/// A closure for the frontend's UI thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// The frontend's handle on the session. Dropping it stops the session's threads; kanata keeps running, since it is a
/// systemd user unit.
pub struct Session {
    input: Sender<Input>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// Starts the session on `parts`. `ui` runs a job on the frontend's UI thread; `handler` is called there with
    /// each event. The first events are the state of kanata and [`Order::Show`].
    pub fn start<S>(
        parts: Parts<S>,
        ui: impl Fn(Job) + Send + 'static,
        handler: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self
    where
        S: kanata_gui_core::service::Systemd + Send + Sync + 'static,
    {
        let (input, inputs) = channel();
        let handler = Arc::new(handler);
        let emit = move |event: Event| {
            let handler = handler.clone();
            ui(Box::new(move || handler(event)));
        };
        let thread = thread::spawn(parts, input.clone(), inputs, emit);
        Self {
            input,
            thread: Some(thread),
        }
    }

    /// Start kanata on the active preset, or restart it when it runs.
    pub fn start_kanata(&self) {
        self.send(Input::Start);
    }

    /// Stop kanata.
    pub fn stop_kanata(&self) {
        self.send(Input::Stop);
    }

    /// The user closed the window.
    pub fn window_closed(&self) {
        self.send(Input::Quit);
    }

    /// The user chose Quit.
    pub fn quit_chosen(&self) {
        self.send(Input::Quit);
    }

    /// The user confirmed the Quit question.
    pub fn quit_confirmed(&self) {
        self.send(Input::QuitConfirmed);
    }

    fn send(&self, input: Input) {
        // why: the session thread only ends when the session is dropped, which cannot happen during this call
        self.input.send(input).ok();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.send(Input::Halt);
        if let Some(thread) = self.thread.take() {
            // why: a panic on the session thread was already reported by the panic hook; there is nothing to add
            thread.join().ok();
        }
    }
}
