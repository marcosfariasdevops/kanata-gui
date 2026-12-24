//! The inputs about the settings and what they change: the settings as a whole, the one-field changes (port, layout,
//! kanata program, layer following), the keyboard list and the diagnostic report.

use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;

use super::{Input, Runner};
use crate::state::Event;

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes an input about the settings.
    pub(super) fn handle_settings(&mut self, input: Input) {
        match input {
            Input::ChangeSettings(settings) => self.change_settings(settings),
            Input::UseBundledKanata
            | Input::PickLayout(_)
            | Input::PickCustomLayout(_)
            | Input::SetPort(_)
            | Input::SetFollowLayer(_)
            | Input::ChooseKanata(_) => self.change_one(input),
            Input::RefreshKeyboards => self.read_keyboards(),
            Input::Diagnostics => (self.emit)(Event::Diagnostics(self.diagnostics())),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the settings' handler, which does not take it"),
        }
    }
}
