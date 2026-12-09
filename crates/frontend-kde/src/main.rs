use std::path::PathBuf;

use kanata_gui_core::about;
use kanata_gui_kde::{APP_ID, App, keep_instance};
use kanata_gui_session::{Claim, Parts, Start, background_taken, claim_session, init_logging};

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
    // why: before Qt, which would take the flag for its own: the version and the kanata a start would run, for a terminal and the
    // package's try (scripts/package/try.sh)
    if std::env::args().nth(1).as_deref() == Some("--version") {
        print!("{}", kanata_gui_session::version(env!("CARGO_PKG_NAME")));
        return;
    }
    init_logging();
    // why: the desktop started this run at login, and the app already runs in the background: nothing is left to do, and a
    // second launch's raise of the window is not wanted at login either (ADR 0009)
    if Start::from_args(std::env::args().skip(1)).autostart && background_taken() {
        return;
    }
    // why: before anything else starts, so a second launch exits at once; the session serves the name for the first (ADR 0009)
    match claim_session(APP_ID) {
        Claim::First(instance) => keep_instance(instance),
        Claim::Second => return,
        Claim::Alone(why) => eprintln!("{} {why}", about::NAME),
    }
    // why: before the first message is shown; the language is the process's and does not change while it runs
    kanata_gui_core::text::init(&locale_dir());
    let app = App::new(Parts::system(env!("CARGO_PKG_NAME"), APP_ID));
    std::process::exit(app.exec());
}
