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
pub mod sandbox;
pub mod service;
pub mod settings;
pub mod store;
pub mod text;
pub mod xkb;

/// The app's identity, the same in every frontend; each frontend adds its own app id (ADR 0009).
pub mod about {
    pub const NAME: &str = "kanata-gui";
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");
    /// An SPDX expression; the text is `LICENSE` at the root of the repo.
    pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");
    /// The prefix of every frontend's app id, and alone the name of what they share on the bus and in polkit.
    pub const ID_PREFIX: &str = "dev.marcosfarias.KanataGui";
}
