//! The inputs about the keyboard access and the checks: the privileged setup and its undo, and the look at the kanata
//! programs and the units that may be in the way.

use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;

use super::{Input, Runner};
use crate::state::Event;

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes an input about the setup or the checks.
    pub(super) fn handle_setup(&mut self, input: Input) {
        match input {
            Input::Setup(verb) => self.set_up(verb),
            Input::SetupEnded(verb, outcome) => {
                self.access.busy = false;
                self.read_access();
                (self.emit)(Event::SetupEnded { verb, outcome });
            }
            Input::Undo { delete_data } => self.undo(delete_data),
            Input::UndoEnded(undone) => self.undone(undone),
            Input::CheckAgain => {
                self.looking.stop_failed = None;
                self.look_again();
            }
            Input::StopOther(unit) => self.stop_other(unit),
            Input::Looked(generation, found) => self.looked(generation, found),
            Input::OtherStopped(unit, result) => self.other_stopped(unit, result),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the setup's handler, which does not take it"),
        }
    }
}
