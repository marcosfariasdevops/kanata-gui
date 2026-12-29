//! The inputs about kanata's unit and its link: a start or a stop and how it ended, what the link says, and what the
//! watch on the unit reports.

use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;

use super::{Input, Runner};
use crate::state::Event;

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes an input about the unit or the link.
    pub(super) fn handle_unit(&mut self, input: Input) {
        match input {
            Input::Start => self.start(),
            Input::Stop => self.stop(),
            Input::Started(result) => self.started(result),
            Input::Stopped(result) => {
                match &result {
                    Ok(()) => log::info("stopped kanata"),
                    Err(e) => log::error(&format!("stop failed: {e}")),
                }
                self.state.busy = false;
                self.poll();
                self.publish();
                let stopped = result.is_ok();
                (self.emit)(Event::Stopped(result));
                self.restart_pending_change();
                self.recording_stopped(stopped);
            }
            Input::Link(generation, event) => {
                if self.is_current(generation) {
                    self.hear(event);
                }
            }
            Input::LinkEnded(generation) => {
                // the next poll makes a new one if kanata is up
                if self.is_current(generation) {
                    self.drop_link();
                }
            }
            Input::UnitChanged(generation) => {
                if self.watches(generation) {
                    self.poll();
                }
            }
            Input::UnitWatchEnded(generation) => {
                if self.watches(generation) {
                    self.watch = None;
                }
            }
            Input::SetUnitAtLogin(on) => self.set_unit_at_login(on),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the unit's handler, which does not take it"),
        }
    }

    /// Whether the watch on the unit is the one of `generation`.
    fn watches(&self, generation: u64) -> bool {
        self.watch
            .as_ref()
            .is_some_and(|w| w.generation == generation)
    }
}
