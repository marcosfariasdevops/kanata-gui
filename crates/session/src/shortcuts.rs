//! The shortcuts seam ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md), #27): the global shortcuts that turn
//! kanata on or off and switch to the next or previous preset, as a synchronous trait the session drives and the
//! `GlobalShortcuts` portal behind it ([`PortalShortcuts`]).
//!
//! Registering can open a dialog of the desktop and answers only when the user does, so [`Shortcuts::bind`] returns at once,
//! the state is [`ShortcutsState::Pending`] until the answer, and the answer comes on the channel the seam was built with.
//! A press comes on the same channel as [`ShortcutEvent::Activated`], and the session turns it into a command. No seam
//! calls into the session.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::Message;

mod portal;
#[cfg(test)]
mod tests;

pub use kanata_gui_core::shortcuts::Action as ShortcutAction;
pub use portal::PortalShortcuts;

/// How long the portal may take to answer a call: the user may take a minute over a dialog.
const PORTAL_TIMEOUT: Duration = Duration::from_secs(60);

/// What the desktop has of the shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutsState {
    /// The shortcuts are not registered yet: this app does not own the background name yet, or the desktop was asked and
    /// has not answered. No action is assigned.
    Pending,
    /// The shortcuts are registered. Each action comes with the text the desktop shows for what the user assigned to it,
    /// which is empty while it is unassigned.
    Bound(Vec<(ShortcutAction, String)>),
    /// They could not be registered, with the reason; a later call of [`Shortcuts::bind`] tries again.
    Failed(Message),
    /// The desktop has no global shortcuts, with the reason.
    Unavailable(Message),
}

/// What the desktop reports of the shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutEvent {
    /// The user pressed the shortcut of this action.
    Activated(ShortcutAction),
    /// The state changed: the answer to a call that waited, or an assignment the user changed in the desktop's settings.
    Changed(ShortcutsState),
}

/// The desktop's global shortcuts.
pub trait Shortcuts: Send + Sync {
    /// What the desktop has now: [`ShortcutsState::Pending`] while a call of [`Shortcuts::bind`] waits.
    fn state(&self) -> ShortcutsState;

    /// Registers `actions` with the desktop, unassigned. It returns at once: the seam's channel gets the state when the
    /// desktop answers. A call while an earlier one still runs does nothing.
    fn bind(&self, actions: &[ShortcutAction]);
}

/// The shortcuts with the channel their events come on.
pub struct ShortcutsSeam {
    pub shortcuts: Arc<dyn Shortcuts>,
    pub events: Receiver<ShortcutEvent>,
}

impl ShortcutsSeam {
    /// The shortcuts of the desktop on the bus at `address`, for the app `app_id` (the name the desktop lists them under).
    /// They are registered only once `owner` is set, which the tray does when this app owns the background name
    /// ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)).
    #[must_use]
    pub fn system(address: &BusAddress, app_id: &str, owner: Arc<AtomicBool>) -> Self {
        let (sender, events) = channel();
        Self {
            shortcuts: Arc::new(PortalShortcuts::new(
                address,
                app_id,
                owner,
                PORTAL_TIMEOUT,
                sender,
            )),
            events,
        }
    }
}
