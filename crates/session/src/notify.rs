//! The notifier seam ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md), #28): a notification as a value, a
//! synchronous trait the session drives, a zbus proxy of `org.freedesktop.Notifications` ([`DbusNotifier`]) and what the
//! user did with a notification ([`NotifyEvent`]).
//!
//! The words are the session's, from core's messages ([ADR 0011](../../../docs/adr/0011-user-facing-text-in-core.md)); a
//! seam carries them as they are. What the user did comes back as a [`NotifyEvent`] on the channel the seam was built with.
//! No seam calls into the session.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

mod dbus;
#[cfg(test)]
mod tests;

pub use dbus::DbusNotifier;

/// The id the notification server gave a notification, which a later one replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotificationId(pub u32);

/// A notification, with its words in the user's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// The label of the one button, which shows the window; none for no button.
    pub action: Option<String>,
    /// The notification this one takes the place of, so a burst of failures shows one.
    pub replaces: Option<NotificationId>,
}

/// What the user did with a notification of ours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyEvent {
    /// The button, or the body, was pressed; `token` is the activation token the server gave for the focus, when it did.
    Action {
        id: NotificationId,
        token: Option<String>,
    },
    /// The user dismissed it (not an expiry, and not our own close).
    Dismissed(NotificationId),
}

/// The notification server of the desktop. Only the owner of the background name speaks
/// ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)); for any other app a call does nothing.
pub trait Notifier: Send + Sync {
    /// Shows `notification`, or replaces the one it names; `None` when nothing was shown (not the owner, no server, or
    /// the server did not answer in time).
    fn notify(&self, notification: &Notification) -> Option<NotificationId>;

    /// Takes a notification off the screen.
    fn close(&self, id: NotificationId);
}

/// A notifier with the channel its events come on.
pub struct NotifierSeam {
    pub notifier: Arc<dyn Notifier>,
    pub events: Receiver<NotifyEvent>,
}
