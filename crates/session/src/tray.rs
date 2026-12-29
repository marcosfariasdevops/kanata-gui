//! The tray seam ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md), #25): the status icon with its menu, as a
//! synchronous trait the session drives, a zbus implementation of `org.kde.StatusNotifierItem` and
//! `com.canonical.dbusmenu` ([`DbusTray`]), and what a click reports ([`TrayEvent`]).
//!
//! What the tray shows is core's ([`kanata_gui_core::tray::State`]); a click comes back as a [`TrayEvent`] on the channel
//! the seam was built with, and the session turns it into a command or an order. No seam calls into the session.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::tray::State;

use crate::notify::{DbusNotifier, NotifierSeam};
use crate::shortcuts::ShortcutsSeam;

mod dbus;
#[cfg(test)]
mod tests;

pub(crate) use dbus::Nudge;
pub use dbus::{BACKGROUND, DbusTray, background_owned};

/// What the user did with the item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// The item was clicked (the desktop's activation): the window shows.
    Activate,
    /// The run item: kanata starts, or stops when it runs.
    Toggle,
    /// The preset with this name was chosen for this instance (ADR 0029).
    Preset(InstanceId, String),
    /// The Open item.
    Open,
    /// The Quit item.
    Quit,
}

/// The status icon of the desktop, which only the owner of the background name shows
/// ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)).
pub trait Tray: Send + Sync {
    /// Whether the item can be seen: this app owns the background name, a `StatusNotifierWatcher` is on the bus and a host
    /// is registered with it. #26 reads it to decide what closing the window does.
    fn available(&self) -> bool;

    /// Shows `state`: registers the item on the first call, and updates it after.
    fn show(&self, state: &State);

    /// Takes the item off the panel.
    fn hide(&self);
}

/// A tray with the channel its events come on.
pub struct TraySeam {
    pub tray: Arc<dyn Tray>,
    pub events: Receiver<TrayEvent>,
}

/// The tray, the notifier and the global shortcuts of the desktop on the bus at `address`, which share one owner of the
/// background name: the notifier shares the tray's connection, and the shortcuts register once the tray has the name
/// ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)); `None` for all when the bus cannot be reached.
#[must_use]
pub fn system_seams(
    address: &BusAddress,
    app_id: &str,
) -> (
    Option<TraySeam>,
    Option<NotifierSeam>,
    Option<ShortcutsSeam>,
) {
    let (sender, events) = channel();
    let Some(tray) = DbusTray::start(address, sender) else {
        return (None, None, None);
    };
    let (notes, notifications) = channel();
    let notifier = DbusNotifier::start(&tray, notes, app_id);
    let (_, owned) = tray.desktop();
    let shortcuts = ShortcutsSeam::system(address, app_id, owned);
    (
        Some(TraySeam {
            tray: Arc::new(tray),
            events,
        }),
        Some(NotifierSeam {
            notifier: Arc::new(notifier),
            events: notifications,
        }),
        Some(shortcuts),
    )
}
