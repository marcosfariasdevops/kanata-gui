//! The inputs about the window and the desktop around it: the window's state and closing, quitting, the tray, the global
//! shortcuts, the notifications and the start at login.

use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;

use super::{Input, Runner};
use crate::state::{Event, Order};

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes an input about the window or the desktop.
    pub(super) fn handle_window(&mut self, input: Input) {
        match input {
            Input::WindowState(state) => self.remember_window(state),
            Input::Quit => self.quit(),
            Input::QuitConfirmed => {
                // a recording stopped kanata, which runs again before the app goes
                self.stop_recording();
                (self.emit)(Event::Window(Order::Quit { code: 0 }));
            }
            Input::WindowClosed => self.window_closed(),
            Input::Raise(token) => self.raise_window(token),
            Input::SetAutostart(on) => self.set_autostart(on),
            Input::Autostart(state) => self.heard_autostart(state),
            Input::Tray(event) => self.tray_event(event),
            Input::Shortcut(event) => self.shortcut_event(event),
            Input::Notify(event) => self.notify_event(event),
            Input::Notified(reason, id) => self.notified(reason, id),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the window's handler, which does not take it"),
        }
    }
}
