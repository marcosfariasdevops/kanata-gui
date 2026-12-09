//! The autostart seam ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md), #26): whether the app starts when the user
//! logs in, as a synchronous trait the session drives.
//!
//! Natively the seam is the XDG autostart file ([`FileAutostart`], `kanata_gui_core::autostart`); in a Flatpak, where
//! that directory is not reachable, it is the Background portal ([`PortalAutostart`]), which can open a dialog and answers
//! only when the user does. A call that waits for the desktop runs on a thread of its own, with a timeout, and the call
//! returns at once with the state [`AutostartState::Pending`]; the answer comes on the channel the seam was built with, and
//! the session turns it into an event. No seam calls into the session.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use kanata_gui_core::autostart::{self, Launch};
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::Message;

mod portal;
#[cfg(test)]
mod tests;

pub use portal::PortalAutostart;

/// How long the portal may take to answer: the user may take a minute over its dialog.
const PORTAL_TIMEOUT: Duration = Duration::from_secs(60);

/// Whether the app starts at login, as the desktop has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutostartState {
    /// The app starts at login.
    Enabled,
    /// It does not.
    Disabled,
    /// The desktop was asked and has not answered; the setting shows as unchanged and busy.
    Pending,
    /// The last change did not happen, with the reason; `was` is whether the app starts at login still, and the setting can
    /// be tried again.
    Failed { was: bool, why: Message },
    /// The desktop has no way to start the app at login, with the reason; the setting cannot be changed.
    Unavailable(Message),
}

/// Starting the app at login.
pub trait Autostart: Send + Sync {
    /// What the desktop has now: [`AutostartState::Pending`] while a call of [`Autostart::set`] waits for an answer.
    fn state(&self) -> AutostartState;

    /// Turns the start at login on or off, for a run that is `launch`. It returns at once: when the desktop must answer,
    /// [`Autostart::state`] is `Pending` and the seam's channel gets the state when the answer comes.
    fn set(&self, enabled: bool, launch: &Launch);
}

/// An autostart with the channel the answers of a call that waited come on.
pub struct AutostartSeam {
    pub autostart: Arc<dyn Autostart>,
    pub events: Receiver<AutostartState>,
}

impl AutostartSeam {
    /// The autostart of this run: the portal on the bus at `address` in a Flatpak, which starts from what its last answer said
    /// (`remembered`, from `state.toml`), else the file for `app_id` in `dir` (`$XDG_CONFIG_HOME/autostart`).
    #[must_use]
    pub fn system(
        sandbox: &Sandbox,
        address: &BusAddress,
        dir: &Path,
        app_id: &str,
        remembered: bool,
    ) -> Self {
        let (sender, events) = channel();
        let autostart: Arc<dyn Autostart> = if sandbox.is_flatpak() {
            Arc::new(PortalAutostart::new(
                address,
                PORTAL_TIMEOUT,
                remembered,
                sender,
            ))
        } else {
            Arc::new(FileAutostart::new(autostart::file_path(dir, app_id)))
        };
        Self { autostart, events }
    }
}

/// The XDG autostart file the app owns.
pub struct FileAutostart {
    path: PathBuf,
    /// Why the last change failed, with the state the file has: told by the next [`Autostart::state`] once, since the file
    /// is what holds the truth and a failure must not stick to it.
    failure: Mutex<Option<String>>,
}

impl FileAutostart {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            failure: Mutex::new(None),
        }
    }
}

impl Autostart for FileAutostart {
    fn state(&self) -> AutostartState {
        let was = autostart::read(&self.path);
        let failure = self
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match (failure, was) {
            (Some(detail), was) => AutostartState::Failed {
                was,
                why: Message::AutostartFailed { detail },
            },
            (None, true) => AutostartState::Enabled,
            (None, false) => AutostartState::Disabled,
        }
    }

    fn set(&self, enabled: bool, launch: &Launch) {
        let done = if enabled {
            autostart::enable(&self.path, launch)
        } else {
            autostart::disable(&self.path)
        };
        *self.failure.lock().unwrap_or_else(PoisonError::into_inner) =
            done.err().map(|e| e.to_string());
    }
}

/// What the portal's answers do to the seam's state; shared by the call's thread and `state`.
type Shared = Arc<Mutex<AutostartState>>;

/// Records `next` as the state and tells the channel.
fn settle(state: &Shared, events: &Sender<AutostartState>, next: AutostartState) {
    *state.lock().unwrap_or_else(PoisonError::into_inner) = next.clone();
    // why: the receiver is gone once the session is, and then no one is left to tell
    events.send(next).ok();
}
