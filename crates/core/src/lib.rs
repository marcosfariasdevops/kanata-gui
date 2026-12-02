//! The app's logic, with no Qt: everything here is tested with plain `cargo test`.

pub mod activate;
pub mod check;
pub mod conflict;
pub mod fsutil;
pub mod kanata;
pub mod kbd;
pub mod keys;
pub mod layout;
pub mod preset;
pub mod service;
pub mod store;

/// The app's identity, shared by the window, the desktop file and the settings.
pub mod about {
    pub const NAME: &str = "kanata-gui";
    pub const TITLE: &str = "Kanata";
    pub const APP_ID: &str = "dev.marcosfarias.KanataGui";
}
