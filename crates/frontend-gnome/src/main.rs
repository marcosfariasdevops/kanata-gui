use std::path::PathBuf;

use kanata_gui_core::about;
use kanata_gui_gnome::{APP_ID, App, keep_instance};
use kanata_gui_session::{Claim, Parts, claim_session, init_logging};

/// The variable that points a dev run at another directory of catalogs.
const LOCALE_DIR_VAR: &str = "KANATA_GUI_LOCALEDIR";
/// The package installs `<lang>/LC_MESSAGES/kanata-gui.mo` under it (#101).
const INSTALLED_LOCALE_DIR: &str = "/usr/share/kanata-gui/locale";

/// Where the catalogs are: `$KANATA_GUI_LOCALEDIR` in a dev run (scripts/i18n/pseudo.sh) and the Flatpak, else the package's
/// data directory.
fn locale_dir() -> PathBuf {
    std::env::var_os(LOCALE_DIR_VAR)
        .map_or_else(|| PathBuf::from(INSTALLED_LOCALE_DIR), PathBuf::from)
}

fn main() -> std::process::ExitCode {
    // why: the version and the kanata a start would run, for a terminal and the package's try (scripts/package/try.sh);
    // GApplication is given no arguments (ADR 0031), so the flag is read here
    if std::env::args().nth(1).as_deref() == Some("--version") {
        print!("{}", kanata_gui_session::version(env!("CARGO_PKG_NAME")));
        return std::process::ExitCode::SUCCESS;
    }
    init_logging();
    // why: before anything else starts, so a second launch exits at once; the session serves the name for the first (ADR 0009).
    // An autostarted run that finds a live first instance exits with 0 as any second launch does; one that finds none, or an
    // owner that does not answer, carries on and queues for the Background name
    match claim_session(APP_ID) {
        Claim::First(instance) => keep_instance(instance),
        Claim::Second => return std::process::ExitCode::SUCCESS,
        Claim::Alone(why) => eprintln!("{} {why}", about::NAME),
    }
    // why: before the first message is shown; the language is the process's and does not change while it runs
    kanata_gui_core::text::init(&locale_dir());
    let app = match App::new(Parts::system(env!("CARGO_PKG_NAME"), APP_ID)) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("{}: GTK did not start: {e}", about::NAME);
            return std::process::ExitCode::FAILURE;
        }
    };
    std::process::ExitCode::from(u8::try_from(app.exec()).unwrap_or(1))
}
