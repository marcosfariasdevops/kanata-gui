//! The tray seam ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md), #25): the status icon with its menu, as a
//! synchronous trait the session drives, a zbus implementation of `org.kde.StatusNotifierItem` and
//! `com.canonical.dbusmenu` ([`DbusTray`]), and what a click reports ([`TrayEvent`]).
//!
//! What the tray shows is core's ([`kanata_gui_core::tray::State`]); a click comes back as a [`TrayEvent`] on the channel
//! the seam was built with, and the session turns it into a command or an order. No seam calls into the session.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::tray::State;

mod dbus;
#[cfg(test)]
mod tests;

pub use dbus::{BACKGROUND, DbusTray, background_owned};

/// What the user did with the item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// The item was clicked (the desktop's activation): the window shows.
    Activate,
    /// The run item: kanata starts, or stops when it runs.
    Toggle,
    /// The preset with this name was chosen.
    Preset(String),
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

impl TraySeam {
    /// The tray of the desktop on the bus at `address`; `None` when the bus cannot be reached.
    #[must_use]
    pub fn system(address: &BusAddress) -> Option<Self> {
        Self::named(address).map(|(seam, _)| seam)
    }

    /// The tray as [`TraySeam::system`] makes it, with the unique name of its connection on the bus: the connection that
    /// owns the background name once the tray has it, which the shortcuts wait for ([`crate::ShortcutsSeam::system`]).
    #[must_use]
    pub fn named(address: &BusAddress) -> Option<(Self, String)> {
        let (sender, events) = channel();
        let tray = DbusTray::start(address, sender)?;
        let name = tray.unique_name()?;
        Some((
            Self {
                tray: Arc::new(tray),
                events,
            },
            name,
        ))
    }
}
