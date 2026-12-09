use std::path::PathBuf;

use kanata_gui_kde::App;
use kanata_gui_session::Parts;

#[cfg(test)]
mod words_bridge;

/// The variable that points a dev run at another directory of catalogs.
const LOCALE_DIR_VAR: &str = "KANATA_GUI_LOCALEDIR";
/// The package installs `<lang>/LC_MESSAGES/kanata-gui.mo` under it (#101).
const INSTALLED_LOCALE_DIR: &str = "/usr/share/kanata-gui/locale";

/// Where the catalogs are: `$KANATA_GUI_LOCALEDIR` in a dev run (scripts/i18n/pseudo.sh), else the package's data directory.
fn locale_dir() -> PathBuf {
    std::env::var_os(LOCALE_DIR_VAR)
        .map_or_else(|| PathBuf::from(INSTALLED_LOCALE_DIR), PathBuf::from)
}

fn main() {
    // why: before the first message is shown; the language is the process's and does not change while it runs
    kanata_gui_core::text::init(&locale_dir());
    let mut app = App::new(Parts::system(env!("CARGO_PKG_NAME")));
    std::process::exit(app.exec());
}
