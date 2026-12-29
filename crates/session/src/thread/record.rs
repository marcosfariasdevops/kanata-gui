//! Recording a macro by typing it (#69, [ADR 0039](../../../../docs/adr/0039-record-macros-with-kanata-paused.md)):
//! kanata grabs the keyboard and sends its own output, so while the window reads the keys for a macro kanata is stopped,
//! and it starts again when the recording ends if it ran before.

use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;

use super::Runner;
use crate::state::{Event, Recording};

pub(super) struct Capture {
    pub(super) phase: Recording,
    pub(super) resume: bool,
}

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Starts a recording: stops kanata first when it is up, else reads the keys at once.
    pub(super) fn start_recording(&mut self) {
        if self.recording.phase != Recording::Off || self.state.busy {
            return;
        }
        if self.state.unit.is_up() {
            log::info("pausing kanata to record a macro");
            self.recording.resume = true;
            self.set_recording(Recording::Pausing);
            self.stop();
        } else {
            self.recording.resume = false;
            self.set_recording(Recording::On);
        }
    }

    /// Ends a recording, and starts kanata again when the recording stopped it. A stop still under way ends first:
    /// [`Self::recording_stopped`] starts kanata then.
    pub(super) fn stop_recording(&mut self) {
        let was = self.recording.phase;
        if was == Recording::Off {
            return;
        }
        self.set_recording(Recording::Off);
        if was == Recording::On && self.recording.resume {
            self.recording.resume = false;
            log::info("starting kanata again after the recording");
            self.start();
        }
    }

    /// The stop a recording asked for ended, `stopped` when kanata did stop: the keys are read now, or, when the
    /// recording ended while kanata stopped, kanata starts again. A failed stop ends the recording.
    pub(super) fn recording_stopped(&mut self, stopped: bool) {
        match self.recording.phase {
            Recording::Pausing if stopped => self.set_recording(Recording::On),
            Recording::Pausing => {
                self.recording.resume = false;
                self.set_recording(Recording::Off);
            }
            Recording::Off if self.recording.resume => {
                self.recording.resume = false;
                self.start();
            }
            Recording::Off | Recording::On => {}
        }
    }

    /// Sets where the recording stands and tells the frontend.
    fn set_recording(&mut self, recording: Recording) {
        self.recording.phase = recording;
        (self.emit)(Event::Recording(recording));
    }
}
