//! The app's logic, with no Qt: everything here is tested with plain `cargo test`.

pub mod activate;
pub mod apply;
pub mod autostart;
pub mod check;
pub mod chords;
pub mod conflict;
pub mod defcfg_options;
pub mod devices;
pub mod diagnostics;
pub mod edits;
pub mod first_run;
pub mod fsutil;
pub mod geometry;
pub mod instance;
pub mod kanata;
pub mod kbd;
pub mod key_edit;
pub mod key_picker;
pub mod keyboard;
pub mod keys;
pub mod layers;
pub mod layout;
pub mod log;
pub mod preset;
pub mod preset_settings;
pub mod presets;
pub mod revert;
pub mod sandbox;
pub mod service;
pub mod settings;
pub mod setup;
pub mod shortcuts;
pub mod store;
pub mod templates;
pub mod text;
pub mod text_preset;
pub mod transfer;
pub mod tray;
pub mod xkb;

/// The app's identity, the same in every frontend; each frontend adds its own app id (ADR 0009).
pub mod about {
    pub const NAME: &str = "kanata-gui";
    /// The release's version: `KANATA_GUI_VERSION` when the build sets it (`scripts/package/stage.sh` does, from `APP_VERSION`), else the crate's.
    pub const VERSION: &str = match option_env!("KANATA_GUI_VERSION") {
        Some(version) => version,
        None => env!("CARGO_PKG_VERSION"),
    };
    /// An SPDX expression; the text is `LICENSE` at the root of the repo.
    pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");
    /// The licence's name, which is not translated.
    pub const LICENSE_NAME: &str = "GNU General Public License v3.0 or later";
    /// The licence's text, as the About page shows it.
    pub const LICENSE_TEXT: &str = include_str!("../../../LICENSE");
    /// The prefix of every frontend's app id, and alone the name of what they share on the bus and in polkit.
    pub const ID_PREFIX: &str = "dev.marcosfarias.KanataGui";
    /// Names are not translated; the year is the first release's.
    pub const COPYRIGHT: &str = "© 2026 Marcos Farias";

    use crate::text::Message;

    /// Someone the About page names: who they are and what they did.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Person {
        pub name: &'static str,
        /// What they did, in the user's language.
        pub task: Message,
        /// Where to read more of their work; empty for none.
        pub web: &'static str,
    }

    /// Who wrote the app.
    #[must_use]
    pub fn authors() -> Vec<Person> {
        vec![Person {
            name: "Marcos Farias",
            task: Message::AboutAuthor,
            web: "",
        }]
    }

    /// Whose work the app is built on: kanata, which it drives and bundles.
    #[must_use]
    pub fn credits() -> Vec<Person> {
        vec![Person {
            name: "jtroo",
            task: Message::AboutKanataCredit,
            web: "https://github.com/jtroo/kanata",
        }]
    }
}
